//! Publie l'état réel des sauvegardes du Pi5 sur `santuario/platform/venus`.
//!
//! Relayé sur le GX par `dbus-mqtt-venus` (service D-Bus `com.victronenergy.santuario.pi5`).
//!
//! Source : systemd, en lecture seule.
//! - `Backup` : `daly-bms-backup.service` (base redb, quotidienne) ;
//! - `SdCard` : `pi5-sdcard-backup.service` (image de la carte SD, hebdomadaire) ;
//! - `Restore` : la restauration est manuelle (`restore-from-backup.sh`), sans unité systemd :
//!   toujours `Status 0`, `LastRun 0`.
//!
//! `Status` : 0 = pas d'exécution depuis le démarrage du Pi5 (résultat inconnu),
//! 1 = en cours, 2 = dernière exécution réussie, 3 = dernière exécution en échec.
//! `LastRun` : fin de la dernière exécution (s Unix) ; à défaut, dernier déclenchement du
//! minuteur (fichier `stamp` de systemd, conservé au redémarrage) ; 0 si inconnu.
use std::collections::HashMap;
use std::time::UNIX_EPOCH;

use serde_json::json;
use tokio::time::{interval, timeout, Duration};
use tracing::warn;

use crate::bus::AppBus;
use crate::config::PlatformConfig;
use crate::mqtt::topics::publish;
use crate::types::MqttOutgoing;

/// Sauvegarde suivie : unité de service et minuteur qui la déclenche.
struct BackupUnit {
    service: &'static str,
    timer:   &'static str,
}

const REDB_BACKUP: BackupUnit =
    BackupUnit { service: "daly-bms-backup.service", timer: "daly-bms-backup.timer" };
const SDCARD_BACKUP: BackupUnit =
    BackupUnit { service: "pi5-sdcard-backup.service", timer: "pi5-sdcard-backup.timer" };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnitState {
    status:   i32,
    last_run: i64,
}

pub async fn spawn(cfg: PlatformConfig, bus: AppBus) {
    crate::supervise::spawn_critical(run(cfg, bus));
}

async fn run(cfg: PlatformConfig, bus: AppBus) {
    let mut ticker = interval(Duration::from_secs(cfg.publish_interval_secs));
    let mut warned = false;
    loop {
        ticker.tick().await;
        let backup = read_unit(&REDB_BACKUP, &mut warned).await;
        let sdcard = read_unit(&SDCARD_BACKUP, &mut warned).await;
        let payload = json!({
            "Backup":  { "Status": backup.status, "LastRun": backup.last_run },
            "SdCard":  { "Status": sdcard.status, "LastRun": sdcard.last_run },
            "Restore": { "Status": 0,             "LastRun": 0 },
        });
        bus.publish(MqttOutgoing::retained(publish::PLATFORM_VENUS, &payload)).await;
    }
}

/// Lit l'état d'une sauvegarde. En cas d'échec de `systemctl`, l'état reste « inconnu »
/// (0) et l'erreur n'est journalisée qu'une fois.
async fn read_unit(unit: &BackupUnit, warned: &mut bool) -> UnitState {
    let stamp = timer_stamp(unit.timer).await;
    let cmd = tokio::process::Command::new("systemctl")
        .args([
            "show", "--timestamp=unix", unit.service,
            "-p", "ActiveState", "-p", "Result", "-p", "ExecMainExitTimestamp",
        ])
        .kill_on_drop(true)
        .output();
    match timeout(Duration::from_secs(10), cmd).await {
        Ok(Ok(out)) if out.status.success() => {
            classify(&parse_show(&String::from_utf8_lossy(&out.stdout)), stamp)
        }
        other => {
            if !*warned {
                *warned = true;
                let detail = other.map(|r| r.map(|o| o.status));
                warn!("platform : lecture systemd de {} impossible ({:?})", unit.service, detail);
            }
            classify(&HashMap::new(), stamp)
        }
    }
}

/// Date de dernier déclenchement d'un minuteur `Persistent=true` : date de modification de
/// son fichier `stamp`, conservé au redémarrage.
async fn timer_stamp(timer: &str) -> Option<i64> {
    let meta = tokio::fs::metadata(format!("/var/lib/systemd/timers/stamp-{timer}")).await.ok()?;
    let secs = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

/// Découpe la sortie `clé=valeur` de `systemctl show`.
fn parse_show(out: &str) -> HashMap<&str, &str> {
    out.lines().filter_map(|l| l.split_once('=')).collect()
}

fn classify(props: &HashMap<&str, &str>, stamp: Option<i64>) -> UnitState {
    let active = props.get("ActiveState").copied().unwrap_or("");
    let result = props.get("Result").copied().unwrap_or("");
    let exit = props
        .get("ExecMainExitTimestamp")
        .and_then(|v| v.strip_prefix('@'))
        .and_then(|v| v.parse::<i64>().ok());
    let status = if matches!(active, "activating" | "active" | "reloading" | "deactivating") {
        1
    } else if exit.is_some() || active == "failed" {
        if result == "success" { 2 } else { 3 }
    } else {
        0
    };
    UnitState { status, last_run: exit.or(stamp).unwrap_or(0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(out: &str, stamp: Option<i64>) -> UnitState {
        classify(&parse_show(out), stamp)
    }

    #[test]
    fn success_since_boot_uses_exit_time() {
        let out = "Result=success\nExecMainExitTimestamp=@1796354529\nActiveState=inactive\n";
        assert_eq!(state(out, Some(1796354460)), UnitState { status: 2, last_run: 1796354529 });
    }

    #[test]
    fn not_run_since_boot_is_unknown_with_timer_stamp() {
        let out = "Result=success\nExecMainExitTimestamp=\nActiveState=inactive\n";
        assert_eq!(state(out, Some(1795918942)), UnitState { status: 0, last_run: 1795918942 });
        assert_eq!(state(out, None), UnitState { status: 0, last_run: 0 });
    }

    #[test]
    fn failure_is_error() {
        let out = "Result=exit-code\nExecMainExitTimestamp=@1796354529\nActiveState=failed\n";
        assert_eq!(state(out, None).status, 3);
        let out = "Result=timeout\nExecMainExitTimestamp=\nActiveState=failed\n";
        assert_eq!(state(out, None).status, 3);
    }

    #[test]
    fn running_is_in_progress() {
        let out = "Result=success\nExecMainExitTimestamp=\nActiveState=activating\n";
        assert_eq!(state(out, Some(1796354460)), UnitState { status: 1, last_run: 1796354460 });
    }

    #[test]
    fn systemctl_unreadable_is_unknown() {
        assert_eq!(state("", None), UnitState { status: 0, last_run: 0 });
    }
}
