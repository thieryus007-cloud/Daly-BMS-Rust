//! Manager des services D-Bus — orchestre N services batterie.
//!
//! Reçoit les événements MQTT depuis `mqtt_source` et les route vers le
//! `BatteryServiceHandle` correspondant. Gère la création dynamique des
//! services D-Bus et le watchdog de déconnexion.

use crate::battery_service::{BatteryServiceHandle, create_battery_service};
use crate::config::{BmsRef, VenusConfig};
use crate::dvcc_bms::{self, PackInput, Reason};
use crate::dvcc_service::{create_dvcc_service, DvccServiceHandle};
use crate::mqtt_source::MqttEvent;
use anyhow::Result;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::time::interval;
use tracing::{error, info, warn};

// =============================================================================
// Manager
// =============================================================================

/// Gestionnaire des services D-Bus Venus OS pour tous les BMS.
pub struct BatteryManager {
    cfg:      VenusConfig,
    bms_refs: Vec<BmsRef>,
    services: HashMap<u8, BatteryServiceHandle>,
    rx:       mpsc::Receiver<MqttEvent>,
    dvcc:     DvccShadow,
}

/// État du BMS agrégé DVCC : hystérésis par pack, journal, et (étape S1,
/// `publish_info = true`) le service D-Bus publié.
#[derive(Default)]
struct DvccShadow {
    prev:           HashMap<u8, Reason>,
    last_key:       String,
    last_log:       Option<Instant>,
    service:        Option<DvccServiceHandle>,
    /// Début du repli en cours (aucun pack frais).
    fallback_since: Option<Instant>,
}

impl BatteryManager {
    pub fn new(cfg: VenusConfig, bms_refs: Vec<BmsRef>, rx: mpsc::Receiver<MqttEvent>) -> Self {
        Self {
            cfg,
            bms_refs,
            services: HashMap::new(),
            rx,
            dvcc: DvccShadow::default(),
        }
    }

    /// Boucle principale : traite les événements MQTT et le watchdog.
    pub async fn run(mut self) -> Result<()> {
        if !self.cfg.enabled {
            info!("Service Venus D-Bus désactivé (enabled = false)");
            while self.rx.recv().await.is_some() {}
            return Ok(());
        }

        let watchdog_dur  = Duration::from_secs(self.cfg.watchdog_sec);
        let republish_dur = Duration::from_secs(self.cfg.republish_sec);
        let mut republish_tick = interval(republish_dur);
        let mut dvcc_tick = interval(Duration::from_secs(self.cfg.dvcc_bms.update_sec.max(1)));

        if self.cfg.dvcc_bms.enabled && self.cfg.dvcc_bms.publish_info {
            info!(
                device_instance = self.cfg.dvcc_bms.device_instance,
                "DVCC : publication du BMS agrégé activée (publish_info = true)"
            );
        }

        info!(
            dbus_bus     = %self.cfg.dbus_bus,
            prefix       = %self.cfg.service_prefix,
            watchdog_sec = self.cfg.watchdog_sec,
            "BatteryManager démarré"
        );

        loop {
            tokio::select! {
                Some(evt) = self.rx.recv() => {
                    if let Err(e) = self.handle_mqtt_event(evt).await {
                        error!("Erreur traitement événement MQTT : {:#}", e);
                    }
                }

                _ = republish_tick.tick() => {
                    self.republish_and_watchdog(watchdog_dur).await;
                }

                _ = dvcc_tick.tick() => {
                    self.dvcc_update().await;
                }
            }
        }
    }

    /// Traite un événement MQTT : crée le service si besoin, puis met à jour.
    async fn handle_mqtt_event(&mut self, evt: MqttEvent) -> Result<()> {
        let idx = evt.mqtt_index;

        if !self.services.contains_key(&idx) {
            let handle = self.create_service_for_index(idx).await?;
            self.services.insert(idx, handle);
        }

        let product_name = self.product_name_for_index(idx);

        if let Some(svc) = self.services.get(&idx) {
            svc.update(&evt.payload, &product_name).await?;
        }

        Ok(())
    }

    /// Crée un service D-Bus pour un mqtt_index donné.
    async fn create_service_for_index(&self, idx: u8) -> Result<BatteryServiceHandle> {
        let service_suffix  = format!("{}_{}", self.cfg.service_prefix, idx);
        let device_instance = self.device_instance_for_index(idx);
        let product_name    = self.product_name_for_index(idx);

        create_battery_service(
            &self.cfg.dbus_bus,
            &service_suffix,
            device_instance,
            product_name,
        )
        .await
    }

    /// Retourne le `DeviceInstance` D-Bus pour un index MQTT.
    ///
    /// Cherche le BmsRef dont le `mqtt_index` correspond à `idx`.
    /// Utilise `device_instance` si explicitement configuré, sinon `mqtt_index`.
    fn device_instance_for_index(&self, idx: u8) -> u32 {
        for (pos, bms) in self.bms_refs.iter().enumerate() {
            let bms_idx = bms.mqtt_index.unwrap_or((pos + 1) as u8);
            if bms_idx == idx {
                return bms.device_instance.unwrap_or(bms_idx as u32);
            }
        }
        idx as u32
    }

    /// Retourne le nom produit pour un index MQTT.
    fn product_name_for_index(&self, idx: u8) -> String {
        for (pos, bms) in self.bms_refs.iter().enumerate() {
            let bms_idx = bms.mqtt_index.unwrap_or((pos + 1) as u8);
            if bms_idx == idx {
                if let Some(name) = &bms.name {
                    return name.clone();
                }
            }
        }
        format!("Daly BMS {}", idx)
    }

    /// Plan DVCC : calcule les limites du BMS agrégé, les écrit au journal
    /// (changement, ou toutes les `log_every_sec`) et, si `publish_info`, les
    /// publie sur le service `battery.{prefix}_bms` (créé au premier calcul ;
    /// en cas d'échec, nouvel essai au calcul suivant).
    async fn dvcc_update(&mut self) {
        let cfg = &self.cfg.dvcc_bms;
        if !cfg.enabled {
            return;
        }
        let now = Instant::now();
        let fresh_dur = Duration::from_secs(cfg.fresh_sec);
        let mut packs: Vec<PackInput> = self
            .services
            .iter()
            .map(|(idx, svc)| {
                let v = svc.values.lock();
                PackInput {
                    idx: *idx,
                    fresh: v.connected == 1 && now.duration_since(v.last_update) <= fresh_dur,
                    allow_to_charge: v.allow_to_charge != 0,
                    capacity_ah: v.installed_capacity,
                    min_cell_t: v.min_cell_temperature,
                    max_cell_t: v.max_cell_temperature,
                    max_cell_v: v.max_cell_voltage,
                }
            })
            .collect();
        packs.sort_by_key(|p| p.idx);

        let agg = dvcc_bms::aggregate(cfg, &packs, &self.dvcc.prev);
        self.dvcc.prev = agg.packs.iter().map(|p| (p.idx, p.reason)).collect();

        // Alarme de repli seulement s'il dure : un redémarrage du service
        // (~25 s avant le premier message pack) ne doit pas la déclencher.
        if agg.normal {
            self.dvcc.fallback_since = None;
        } else if self.dvcc.fallback_since.is_none() {
            self.dvcc.fallback_since = Some(now);
        }
        let fallback_alarm = self.dvcc.fallback_since.is_some_and(|t| {
            now.duration_since(t) >= Duration::from_secs(cfg.fallback_alarm_after_sec)
        });

        let key = format!("{}|alarme:{}", agg.change_key(), fallback_alarm);
        let due = self
            .dvcc
            .last_log
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(cfg.log_every_sec));
        if key != self.dvcc.last_key || due {
            let mode = if cfg.publish_info { "publié sur D-Bus" } else { "ombre, sans effet" };
            let alarm = if fallback_alarm { " — ALARME repli" } else { "" };
            info!("DVCC BMS agrégé ({}) : {}{}", mode, agg, alarm);
            self.dvcc.last_key = key;
            self.dvcc.last_log = Some(now);
        }

        if !cfg.publish_info {
            return;
        }
        if self.dvcc.service.is_none() {
            let suffix = format!("{}_bms", self.cfg.service_prefix);
            match create_dvcc_service(
                &self.cfg.dbus_bus,
                &suffix,
                cfg.device_instance,
                cfg.product_name.clone(),
                &agg,
            )
            .await
            {
                Ok(h) => self.dvcc.service = Some(h),
                Err(e) => {
                    error!("DVCC : création du service {} impossible : {:#}", suffix, e);
                    return;
                }
            }
        }
        if let Some(svc) = &self.dvcc.service {
            if let Err(e) = svc.update(&agg, fallback_alarm).await {
                warn!("DVCC : mise à jour du service {} : {:#}", svc.service_name, e);
            }
        }
    }

    /// Republication forcée (keepalive Venus OS) et vérification watchdog.
    async fn republish_and_watchdog(&self, watchdog_dur: Duration) {
        let now = Instant::now();

        for (idx, svc) in &self.services {
            let last_update = {
                let guard = svc.values.lock();
                guard.last_update
            };

            if now.duration_since(last_update) > watchdog_dur {
                if let Err(e) = svc.set_disconnected().await {
                    warn!(index = idx, "Erreur watchdog disconnect : {:#}", e);
                }
            } else if let Err(e) = svc.republish().await {
                warn!(index = idx, "Erreur republication keepalive : {:#}", e);
            }
        }
    }
}
