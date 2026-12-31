//! DEYE relay control via Shelly Pro 2PM (MQTT RPC).
//!
//! The decision is **pure Rust** (`rules::decide`, like every other module), and it is
//! **stateless**: there is NO latching state machine (no "Lockout"/"Pending*" that can get
//! stuck). This controller carries only the relay state and two debounce timers, pre-computes
//! the boolean flags, and `rules::decide` maps them to the desired relay state, re-evaluated
//! every second. The relay simply tracks the inputs — as long as the 1 Hz loop ticks it always
//! converges, so it can never be stranded.
//!
//! The 4 things the decision depends on:
//!   1. AC-Out frequency   → cut at/above `freq_high_hz`, restore below. Read from the device
//!      forming the DEYE's AC network (`freq_source`): Inverter RS by default (AC-2), or the
//!      MultiPlus (`vebus`, AC-1).
//!   2. MPPT charge stage  → cut while any charger is full (Float/Absorption/Storage).
//!   3. the current relay state.
//!   4. time (two debounce timers: `cut_delay_secs`, `reenable_delay_secs`).
//!
//! Relay state (On/Off) is persisted to `santuario/persist/deye_state` (retained MQTT) so a
//! restart doesn't toggle the relay spuriously.
//!
//! Réglages de la coupure (`freq_high_hz`, `freq_hard_hz`, `cut_delay_secs`, `reenable_delay_secs`,
//! `mppt_cut_enabled`) : ceux du fichier, ou ceux publiés par home-rules si
//! `deye.reglages_pilote` = `automatismes` (phase 9.4, voir [`reglages`]), relus à chaque
//! évaluation ; état de la règle publié pour home-rules sur [`reglages::ETAT_TOPIC`].

pub mod reglages;
mod rules;

use chrono::{DateTime, Utc};
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tokio::time::{interval, sleep, Duration};
use tracing::{info, warn};

use crate::bus::AppBus;
use crate::config::{DeyeConfig, DeyeFreqSource, VictronConfig};
use crate::mqtt::topics::publish;
use crate::types::{EnergyState, MqttOutgoing};

/// Nominal AC frequency used when the real one is stale (well below any cut threshold)
/// → restore allowed, no frequency cut. The DEYE 51.5 Hz hardware auto-trip is the net.
const NOMINAL_FREQ_HZ: f64 = 50.0;

// ---------------------------------------------------------------------------
// Controller — carries the relay state + debounce timers, pre-computes the flags
// fed to the (stateless) `rules::decide`. Nothing here can latch and get stuck.
// ---------------------------------------------------------------------------

struct DeyeController {
    relay_on: bool,
    /// Continuously in the "should cut" condition since this instant (None otherwise).
    cut_since: Option<DateTime<Utc>>,
    /// Continuously in the "should restore" condition since this instant (None otherwise).
    restore_since: Option<DateTime<Utc>>,
}

/// Pre-computed boolean flags handed to `rules::decide`.
struct DeyeFlags {
    hard_cut: bool,
    cut_debounced: bool,
    restore_debounced: bool,
}

impl DeyeController {
    fn new(relay_on: bool) -> Self {
        Self { relay_on, cut_since: None, restore_since: None }
    }

    /// Updates the debounce anchors from the current inputs and returns the flags for the rules.
    /// - cut condition  = `freq >= freq_high_hz` OR `mppt_full`
    /// - clear condition = the negation
    fn flags(&mut self, freq_hz: f64, mppt_full: bool, now: DateTime<Utc>, cfg: &DeyeConfig) -> DeyeFlags {
        let should_cut = freq_hz >= cfg.freq_high_hz || mppt_full;
        let hard_cut   = freq_hz >= cfg.freq_hard_hz;

        if should_cut {
            self.cut_since.get_or_insert(now);
            self.restore_since = None;
        } else {
            self.restore_since.get_or_insert(now);
            self.cut_since = None;
        }

        let held = |since: Option<DateTime<Utc>>, secs: u64| {
            since.map(|t| (now - t).num_seconds().max(0) as u64 >= secs).unwrap_or(false)
        };

        DeyeFlags {
            hard_cut,
            cut_debounced: held(self.cut_since, cfg.cut_delay_secs),
            restore_debounced: held(self.restore_since, cfg.reenable_delay_secs),
        }
    }

    /// Applies the decision. Returns `Some(new_on)` iff the relay changed.
    fn set(&mut self, desired_on: bool) -> Option<bool> {
        if desired_on != self.relay_on {
            self.relay_on = desired_on;
            Some(desired_on)
        } else {
            None
        }
    }
}

/// Inputs read from shared state for one evaluation, with their freshness.
struct Inputs {
    /// Frequency fed to the decision (nominal when stale).
    freq_hz: f64,
    /// Last value actually received from the source (observability), even if stale.
    freq_raw: Option<f64>,
    freq_stale: bool,
    mppt_full: bool,
    mppt_stale: bool,
}

/// Frequency part of the DEYE inputs, from the configured source's last value + timestamp.
/// Returns `(freq_for_decision, stale)`: a value older than `max_age_secs` (or never
/// received) is stale and replaced by the nominal 50 Hz.
fn freq_input(
    hz: Option<f64>,
    last_ts: Option<DateTime<Utc>>,
    max_age_secs: i64,
    now: DateTime<Utc>,
) -> (f64, bool) {
    let stale = last_ts.map(|t| (now - t).num_seconds() > max_age_secs).unwrap_or(true);
    let freq = if stale { NOMINAL_FREQ_HZ } else { hz.unwrap_or(NOMINAL_FREQ_HZ) };
    (freq, stale)
}

/// MPPT part of the DEYE inputs, over every followed charger:
/// - `stale` = no charger reported its `/State` within `max_age_secs`;
/// - `any_full` = at least one **fresh** charger is in a "battery full" stage. A silent
///   charger's last State is ignored, so a frozen Float can never hold the relay off.
fn mppt_inputs<'a>(
    mppts: impl IntoIterator<Item = &'a crate::types::MpptState>,
    full_states: &[i64],
    max_age_secs: i64,
    now: DateTime<Utc>,
) -> (bool, bool) {
    let mut any_fresh = false;
    let mut any_full = false;
    for m in mppts {
        let fresh = m.state_last_ts.is_some_and(|t| (now - t).num_seconds() <= max_age_secs);
        if fresh {
            any_fresh = true;
            any_full |= m.state.is_some_and(|st| full_states.contains(&st));
        }
    }
    (!any_fresh, any_full)
}

/// Reads freq (from `cfg.freq_source`) + MPPT from shared state, applying freshness guards
/// so a frozen telemetry value can never strand the relay:
/// - stale frequency → treated as nominal (50 Hz) → restore allowed, no frequency cut;
/// - stale MPPT state → treated as NOT full → does not hold the relay off.
async fn read_inputs(state: &Arc<RwLock<EnergyState>>, cfg: &DeyeConfig, now: DateTime<Utc>) -> Inputs {
    let s = state.read().await;
    let max = cfg.input_max_age_secs as i64;

    let (freq_raw, freq_ts) = match cfg.freq_source {
        DeyeFreqSource::InverterRs => (s.rs_ac_frequency_hz, s.rs_ac_frequency_last_ts),
        DeyeFreqSource::Vebus      => (s.ac_frequency_hz, s.ac_frequency_last_ts),
    };
    let (freq_hz, freq_stale) = freq_input(freq_raw, freq_ts, max, now);

    let (mppt_stale, any_full) = mppt_inputs(s.mppts.values(), &cfg.mppt_full_states, max, now);
    let mppt_full = cfg.mppt_cut_enabled && !mppt_stale && any_full;

    Inputs { freq_hz, freq_raw, freq_stale, mppt_full, mppt_stale }
}

// ---------------------------------------------------------------------------
// Task
// ---------------------------------------------------------------------------

/// `etat_reglages` : réglages en service (fichier ou home-rules), tenus par [`reglages::task`]
/// lancée par `main` avant le client MQTT, et rechargeables à chaud.
pub async fn spawn(
    vic: Arc<VictronConfig>,
    cfg: DeyeConfig,
    bus: AppBus,
    state: Arc<RwLock<EnergyState>>,
    etat_reglages: reglages::Partage,
) {
    crate::supervise::spawn_critical(run(vic, cfg, bus, state, etat_reglages));
}

async fn run(
    vic: Arc<VictronConfig>,
    cfg: DeyeConfig,
    bus: AppBus,
    state: Arc<RwLock<EnergyState>>,
    etat_reglages: reglages::Partage,
) {
    let pid = &vic.portal_id;
    let vb  = vic.vebus_instance;
    let t_connected = format!("N/{pid}/vebus/{vb}/Ac/ActiveIn/Connected");

    let shelly_id = &vic.shelly_deye_id;
    // One channel per DEYE. Prefer the multi-channel list; fall back to the legacy single field.
    let channels: Vec<u8> = if vic.shelly_deye_channels.is_empty() {
        vec![vic.shelly_deye_channel]
    } else {
        vic.shelly_deye_channels.clone()
    };

    if shelly_id.is_empty() {
        info!("DEYE control disabled — shelly_deye_id not configured");
        return;
    }
    info!(
        "DEYE control: shelly={shelly_id} channels={channels:?} freq_source={}",
        cfg.freq_source.label()
    );

    // Restore persisted relay state — wait up to 3s for the retained MQTT message,
    // so restarting while DEYE is cut doesn't spuriously power it back on.
    let initial_on = {
        sleep(Duration::from_secs(3)).await;
        let s = state.read().await;
        match s.deye_persisted_state.as_deref() {
            Some("Off") => { info!("DEYE: restoring relay=Off from retained MQTT"); false }
            Some(other) => { info!("DEYE: starting relay=On (persisted={other:?})"); true }
            None        => { info!("DEYE: no persisted state — starting relay=On"); true }
        }
    };

    let mut controller = DeyeController::new(initial_on);
    let mut rx        = bus.subscribe_mqtt();
    // 1 Hz authoritative driver: re-derives the relay state every second from the inputs,
    // so the relay always converges regardless of MQTT traffic. The first tick fires now.
    let mut ticker = interval(Duration::from_secs(1));
    // Periodic idempotent re-assert so the physical Shelly reconverges after a missed command.
    let mut resync = interval(Duration::from_secs(cfg.relay_resync_secs.max(1)));
    // Réglages en service et état publié au tick précédent : changement journalisé / republié.
    let mut derniers_reglages: Option<(reglages::Reglages, &'static str)> = None;
    let mut dernier_etat: Option<String> = None;
    let mut derniers_arrets = etat_reglages.read().await.arrets_de(shelly_id);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let now = Utc::now();
                let (cfg_eff, en_service, arrets) = {
                    let e = etat_reglages.read().await;
                    (e.effective(), e.en_service(), e.arrets_de(shelly_id))
                };
                if derniers_reglages != Some(en_service) {
                    info!("DEYE: réglages en service ({}) : {}", en_service.1, en_service.0.texte());
                    derniers_reglages = Some(en_service);
                }
                let inputs = read_inputs(&state, &cfg_eff, now).await;
                apply(&mut controller, &inputs, now, &cfg_eff, &bus, shelly_id, &channels, &arrets, &state).await;
                if derniers_arrets != arrets {
                    send_shelly(&bus, shelly_id, &channels, controller.relay_on, &arrets).await;
                    derniers_arrets.clone_from(&arrets);
                }
                let etat = reglages::etat_json(
                    controller.relay_on,
                    inputs.freq_hz >= cfg_eff.freq_high_hz,
                    inputs.freq_hz >= cfg_eff.freq_hard_hz,
                    inputs.mppt_full,
                    inputs.freq_stale,
                    inputs.mppt_stale,
                    cfg_eff.freq_source.label(),
                    &arrets,
                    en_service,
                );
                if dernier_etat.as_deref() != Some(etat.as_str()) {
                    bus.publish(MqttOutgoing::raw(reglages::ETAT_TOPIC, etat.clone(), true)).await;
                    dernier_etat = Some(etat);
                }
            }

            result = rx.recv() => {
                let msg = match result {
                    Ok(m) => m,
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        warn!("deye_command MQTT subscriber lagged, dropped {n} message(s)");
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                // Grid status is informational only (not part of the decision); track it for the widget.
                if msg.topic == t_connected {
                    if let Some(v) = msg.victron_value::<i64>() {
                        state.write().await.ac_connected = Some(v);
                    }
                }
            }

            _ = resync.tick() => {
                let arrets = etat_reglages.read().await.arrets_de(shelly_id);
                send_shelly(&bus, shelly_id, &channels, controller.relay_on, &arrets).await;
            }
        }
    }
}

/// Pre-computes the flags, derives the desired relay state (`rules::decide`), applies any
/// change (relay command + persistence), then refreshes the `/api/rules-status` fields.
#[allow(clippy::too_many_arguments)]
async fn apply(
    controller: &mut DeyeController,
    inputs: &Inputs,
    now: DateTime<Utc>,
    cfg: &DeyeConfig,
    bus: &AppBus,
    shelly_id: &str,
    channels: &[u8],
    arrets: &BTreeSet<u8>,
    state: &Arc<RwLock<EnergyState>>,
) {
    let flags = controller.flags(inputs.freq_hz, inputs.mppt_full, now, cfg);
    let desired_on = rules::decide(
        controller.relay_on, flags.hard_cut, flags.cut_debounced, flags.restore_debounced,
    );
    let changed = controller.set(desired_on);

    if let Some(on) = changed {
        send_shelly(bus, shelly_id, channels, on, arrets).await;
        persist_relay(bus, on).await;
        info!(
            "DEYE: relais → {} (freq={:.2} Hz [{}{}], mppt_full={})",
            if on { "ON" } else { "OFF" }, inputs.freq_hz, cfg.freq_source.label(),
            if inputs.freq_stale { ", périmée → nominale" } else { "" }, inputs.mppt_full
        );
    }

    let mut s = state.write().await;
    s.deye_on              = controller.relay_on;
    s.deye_state           = Some(if controller.relay_on { "On" } else { "Off" }.to_string());
    // Restore is "held off" only when the relay is OFF because the battery is full per MPPT.
    s.deye_restore_blocked = !controller.relay_on && inputs.mppt_full;
    s.deye_mppt_full       = inputs.mppt_full;
    s.deye_freq_stale      = inputs.freq_stale;
    s.deye_freq_hz         = inputs.freq_raw;
    s.deye_freq_source     = cfg.freq_source.label();
    s.deye_mppt_stale      = inputs.mppt_stale;
    s.deye_lockout_until   = None; // no latching lockout state anymore
    if changed.is_some() {
        s.deye_last_change = Some(now);
    }
}

/// Publishes the relay state as retained MQTT for persistence across restarts.
async fn persist_relay(bus: &AppBus, on: bool) {
    bus.publish(MqttOutgoing::raw(
        publish::DEYE_STATE, if on { "On" } else { "Off" }, true,
    )).await;
}

/// État d'une voie : celui de la règle, sauf arrêt demandé, qui l'emporte toujours. Une demande de
/// marche ne peut donc pas passer outre une coupure de la règle.
fn voie_en_marche(regle_on: bool, voie: u8, arrets: &BTreeSet<u8>) -> bool {
    regle_on && !arrets.contains(&voie)
}

/// Sends a `Switch.Set` to every DEYE channel (idempotent on the Shelly side).
async fn send_shelly(bus: &AppBus, shelly_id: &str, channels: &[u8], regle_on: bool, arrets: &BTreeSet<u8>) {
    let topic = publish::shelly_rpc(shelly_id);
    for &channel in channels {
        let on = voie_en_marche(regle_on, channel, arrets);
        let payload = serde_json::json!({
            "id":     1,
            "src":    "energy-manager",
            "method": "Switch.Set",
            "params": { "id": channel, "on": on }
        });
        bus.publish(MqttOutgoing::transient(topic.clone(), &payload)).await;
    }
    tracing::debug!("DEYE Shelly: channels {channels:?} = {}, arrêts demandés {arrets:?}", if regle_on { "ON" } else { "OFF" });
}

/// Whether the Victron is grid-tied (NOT islanded). **Informational only** — no longer part
/// of the DEYE decision (Fréquence + MPPT only); kept for the dashboard "Réseau" row.
pub(crate) fn is_grid_connected(ac_ignore: Option<i64>, ac_connected: Option<i64>) -> bool {
    ac_ignore != Some(1) && ac_connected != Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> DeyeConfig {
        // freq cut 51.0 / hard 51.3, cut debounce 3s, restore debounce 45s, full = 4/5/6.
        DeyeConfig::default()
    }

    fn t(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_700_000_000 + secs, 0).unwrap()
    }

    /// Drives the controller for one tick and returns the relay change, if any.
    fn step(c: &mut DeyeController, freq: f64, mppt_full: bool, now: DateTime<Utc>, cfg: &DeyeConfig) -> Option<bool> {
        let f = c.flags(freq, mppt_full, now, cfg);
        let desired = rules::decide(c.relay_on, f.hard_cut, f.cut_debounced, f.restore_debounced);
        c.set(desired)
    }

    #[test]
    fn un_arret_demande_tient_et_la_coupure_aussi() {
        let arrets = BTreeSet::from([1u8]);
        assert!(voie_en_marche(true, 0, &arrets) && !voie_en_marche(true, 1, &arrets), "voie 1 arrêtée, voie 0 à la règle");
        assert!(!voie_en_marche(false, 0, &BTreeSet::new()), "marche demandée : la coupure de la règle reste");
    }

    #[test]
    fn grid_tied_helper() {
        assert!(is_grid_connected(Some(0), Some(1)));
        assert!(!is_grid_connected(Some(1), Some(1))); // deliberate islanding
        assert!(!is_grid_connected(Some(0), Some(0))); // grid outage
    }

    #[test]
    fn hard_freq_cuts_immediately() {
        let mut c = DeyeController::new(true);
        assert_eq!(step(&mut c, 51.5, false, t(0), &cfg()), Some(false));
        assert!(!c.relay_on);
    }

    #[test]
    fn soft_high_freq_cuts_after_debounce() {
        let mut c = DeyeController::new(true);
        let cfg = cfg();
        assert_eq!(step(&mut c, 51.1, false, t(0), &cfg), None);   // debouncing
        assert_eq!(step(&mut c, 51.1, false, t(2), &cfg), None);   // < cut_delay
        assert_eq!(step(&mut c, 51.1, false, t(3), &cfg), Some(false)); // 3s → cut
    }

    #[test]
    fn mppt_full_cuts_even_at_low_freq() {
        let mut c = DeyeController::new(true);
        let cfg = cfg();
        assert_eq!(step(&mut c, 50.0, true, t(0), &cfg), None);
        assert_eq!(step(&mut c, 50.0, true, t(3), &cfg), Some(false));
    }

    #[test]
    fn restores_after_sustained_clear() {
        let mut c = DeyeController::new(false);
        let cfg = cfg();
        assert_eq!(step(&mut c, 50.0, false, t(0), &cfg), None);
        assert_eq!(step(&mut c, 50.0, false, t(44), &cfg), None);  // < reenable_delay
        assert_eq!(step(&mut c, 50.0, false, t(45), &cfg), Some(true)); // 45s → restore
    }

    #[test]
    fn restore_wait_resets_if_condition_breaks() {
        let mut c = DeyeController::new(false);
        let cfg = cfg();
        assert_eq!(step(&mut c, 50.0, false, t(0), &cfg), None);
        assert_eq!(step(&mut c, 51.2, false, t(10), &cfg), None); // freq climbs → reset
        assert_eq!(step(&mut c, 50.0, false, t(20), &cfg), None);
        assert_eq!(step(&mut c, 50.0, false, t(64), &cfg), None); // only 44s from t=20
        assert_eq!(step(&mut c, 50.0, false, t(65), &cfg), Some(true));
    }

    /// THE regression this guards: once conditions are clearly restorable (freq low, MPPT not
    /// full), the relay ALWAYS restores — it can never stay stranded OFF the way the old
    /// latching "Lockout" state could.
    #[test]
    fn never_stuck_off_when_conditions_allow_restore() {
        let mut c = DeyeController::new(false);
        let cfg = cfg();
        let mut restored = false;
        for s in 0..300 {
            if let Some(true) = step(&mut c, 50.08, false, t(s), &cfg) {
                restored = true;
                break;
            }
        }
        assert!(restored, "relay must restore once conditions are clear — never stranded");
    }

    #[test]
    fn full_cycle_cut_then_restore() {
        let mut c = DeyeController::new(true);
        let cfg = cfg();
        assert_eq!(step(&mut c, 51.5, false, t(0), &cfg), Some(false)); // spike → cut
        assert_eq!(step(&mut c, 50.0, false, t(10), &cfg), None);
        assert_eq!(step(&mut c, 50.0, false, t(55), &cfg), Some(true)); // restore
    }

    #[test]
    fn freq_source_defaults_to_inverter_rs() {
        assert_eq!(cfg().freq_source, DeyeFreqSource::InverterRs);
        let parsed: DeyeConfig = toml::from_str("freq_high_hz = 51.0").unwrap();
        assert_eq!(parsed.freq_source, DeyeFreqSource::InverterRs);
        let parsed: DeyeConfig = toml::from_str(r#"freq_source = "vebus""#).unwrap();
        assert_eq!(parsed.freq_source, DeyeFreqSource::Vebus);
        assert!(toml::from_str::<DeyeConfig>(r#"freq_source = "multiplus""#).is_err());
    }

    /// RS (AC-2) at 51.4 Hz, MultiPlus (AC-1) at 50.0 Hz, both fresh.
    fn two_networks(now: DateTime<Utc>, rs_age_secs: i64) -> Arc<RwLock<EnergyState>> {
        let s = EnergyState {
            ac_frequency_hz: Some(50.0),
            ac_frequency_last_ts: Some(now),
            rs_ac_frequency_hz: Some(51.4),
            rs_ac_frequency_last_ts: Some(now - chrono::Duration::seconds(rs_age_secs)),
            ..Default::default()
        };
        Arc::new(RwLock::new(s))
    }

    #[tokio::test]
    async fn decision_reads_the_configured_network() {
        let now = t(0);
        let state = two_networks(now, 5);

        let rs = read_inputs(&state, &cfg(), now).await;
        assert_eq!((rs.freq_hz, rs.freq_stale, rs.freq_raw), (51.4, false, Some(51.4)));

        let vebus = DeyeConfig { freq_source: DeyeFreqSource::Vebus, ..cfg() };
        let mp = read_inputs(&state, &vebus, now).await;
        assert_eq!((mp.freq_hz, mp.freq_stale, mp.freq_raw), (50.0, false, Some(50.0)));
    }

    #[tokio::test]
    async fn silent_rs_frequency_is_stale_and_nominal() {
        let now = t(0);
        // Beyond input_max_age_secs (90 s): the last 51.4 Hz must not hold the DEYE off.
        let state = two_networks(now, 120);
        let rs = read_inputs(&state, &cfg(), now).await;
        assert_eq!((rs.freq_hz, rs.freq_stale, rs.freq_raw), (NOMINAL_FREQ_HZ, true, Some(51.4)));
        // Never received (RS absent) → stale too.
        assert_eq!(freq_input(None, None, 90, now), (NOMINAL_FREQ_HZ, true));
        // One missed keepalive (60 s) is still fresh.
        assert_eq!(freq_input(Some(50.0), Some(t(-60)), 90, now), (50.0, false));
    }
}

#[cfg(test)]
mod mppt_inputs_tests {
    use super::mppt_inputs;
    use crate::types::MpptState;
    use chrono::{Duration, Utc};

    fn mppt(instance: u32, state: i64, age_secs: i64) -> MpptState {
        MpptState {
            instance,
            state: Some(state),
            state_last_ts: Some(Utc::now() - Duration::seconds(age_secs)),
            ..Default::default()
        }
    }

    #[test]
    fn one_fresh_full_charger_among_six_cuts() {
        let v = [mppt(273, 3, 5), mppt(288, 3, 5), mppt(289, 3, 5),
                 mppt(290, 5, 5), mppt(291, 3, 5), mppt(292, 3, 5)];
        assert_eq!(mppt_inputs(&v, &[4, 5, 6], 120, Utc::now()), (false, true));
    }

    #[test]
    fn silent_charger_frozen_in_float_does_not_count() {
        let v = [mppt(273, 3, 5), mppt(290, 5, 600)];
        assert_eq!(mppt_inputs(&v, &[4, 5, 6], 120, Utc::now()), (false, false));
    }

    #[test]
    fn no_fresh_charger_is_stale() {
        let v = [mppt(273, 5, 600), MpptState { instance: 288, ..Default::default() }];
        assert_eq!(mppt_inputs(&v, &[4, 5, 6], 120, Utc::now()), (true, false));
    }
}
