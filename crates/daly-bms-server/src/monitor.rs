//! Agent de monitoring autonome — surveille l'ensemble du système Pi5.
//!
//! Vérifie toutes les 30 secondes :
//! - Services systemd de la maison (`SYSTEMD_SERVICES`, via systemctl)
//! - Services réseau via sonde TCP : mosquitto, energy-manager, venus MQTT
//! - Port série RS485 (`[serial] port` de la configuration)
//! - CPU, RAM, disques (système et NVMe), charge système, uptime
//! - Liste des processus (top 20 par CPU, mesuré entre deux relevés)
//! - I/O réseau (octets/s)
//! - Température CPU

use crate::state::{AppState, DiskUsage, MonitorSnapshot, ProcessInfo, ServiceStatus};
use chrono::Utc;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::time::interval;
use tracing::{info, warn};

/// Services réseau à sonder : (label, host, port, service_systemd_à_redémarrer).
const TCP_SERVICES: &[(&str, &str, u16, Option<&str>)] = &[
    ("mosquitto",      "127.0.0.1",     1883, Some("mosquitto-broker")),
    ("energy-manager", "127.0.0.1",     8081, None),
    ("venus-mqtt",     "192.168.1.120", 1883, None),
];

/// Services systemd affichés : (unité, rôle). Une unité qui n'est pas installée n'est pas
/// affichée ; une unité arrêtée l'est, en rouge.
const SYSTEMD_SERVICES: &[(&str, &str)] = &[
    ("daly-bms",                "batteries, compteurs, alarmes"),
    ("energy-manager",          "règles d'énergie"),
    ("mosquitto-broker",        "messagerie MQTT"),
    ("home-rules",              "automatismes"),
    ("matter-gateway",          "appareils Matter"),
    ("ble-gateway",             "capteurs Bluetooth"),
    ("santuario-planificateur", "prévision et plan d'énergie"),
    ("santuario-collecteur",    "mémoire des événements"),
    ("santuario-maison",        "tableaux de bord"),
    ("santuario-musique",       "musique"),
    ("santuario-mcp",           "accès de Claude"),
    ("go2rtc",                  "vidéo des caméras"),
    ("remootio-mqtt-rs",        "garage"),
    ("mqtt-homekit-sensors",    "capteurs HomeKit"),
    ("ota-server",              "mises à jour des ESP32"),
    ("grafana-server",          "courbes Grafana"),
    ("nginx",                   "accès web"),
    ("smbd",                    "dossiers partagés"),
    ("chrony",                  "heure"),
];

/// Disques affichés : (nom, point de montage).
const DISKS: &[(&str, &str)] = &[("eMMC (système)", "/"), ("NVMe", "/mnt/nvme")];

// =============================================================================
// Agent principal
// =============================================================================

/// Démarre l'agent de monitoring en arrière-plan.
pub async fn run_monitor_agent(state: AppState) {
    info!("Agent de monitoring Pi5 démarré (intervalle: 30s)");
    let mut ticker   = interval(Duration::from_secs(30));
    let mut prev_net = read_net_bytes().await;
    let mut prev_net_ts = Instant::now();
    // Le premier affichage porte sur une seconde, les suivants sur l'intervalle entier.
    let mut prev_procs = sample_processes().await;
    tokio::time::sleep(Duration::from_secs(1)).await;

    loop {
        ticker.tick().await;

        // Heartbeat watchdog systemd — doit arriver avant WatchdogSec=60
        let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Watchdog]);

        let curr_net    = read_net_bytes().await;
        let elapsed_s   = prev_net_ts.elapsed().as_secs_f64().max(1.0);
        let net_rx_bps  = ((curr_net.0.saturating_sub(prev_net.0)) as f64 / elapsed_s) as u64;
        let net_tx_bps  = ((curr_net.1.saturating_sub(prev_net.1)) as f64 / elapsed_s) as u64;
        prev_net        = curr_net;
        prev_net_ts     = Instant::now();

        let curr_procs = sample_processes().await;
        let snap = collect_snapshot(&state, net_rx_bps, net_tx_bps, &prev_procs, &curr_procs).await;
        prev_procs = curr_procs;
        // Les métriques système sont écrites dans metrics-store (redb) via
        // on_monitor_snapshot (hook d'écriture côté state.rs).
        state.on_monitor_snapshot(snap).await;

        // Auto-télémétrie mémoire (investigation RSS §17 — axe B) : RSS
        // kernel + stats jemalloc → metrics-store. Visualisé dans le
        // dashboard Grafana « 21 - Mémoire daly-bms » : permet de
        // distinguer fuite applicative (allocated croît) et rétention
        // allocateur (resident/RSS croissent, allocated plat).
        write_process_memory_metrics(&state).await;

        // Heap profiling jemalloc à la demande (investigation fuite §18) :
        // si `DALY_JEMALLOC_PROF=1` ET jemalloc compilé+activé avec prof, dump
        // un profil toutes les ~5 min dans /tmp/jeprof.<ts>.heap. Diff de deux
        // dumps via `jeprof` = call-stack exact de ce qui croît. No-op (et
        // silencieux) en exploitation normale.
        maybe_dump_jemalloc_profile();
    }
}

/// Dump périodique d'un profil heap jemalloc, gardé par `DALY_JEMALLOC_PROF`.
/// Nécessite un binaire compilé avec la feature `profiling` (--enable-prof)
/// ET `prof:true,prof_active:true` dans `_RJEM_MALLOC_CONF`. Dump 1 tick sur
/// 10 (~5 min à 30 s/tick).
#[cfg(not(target_env = "msvc"))]
fn maybe_dump_jemalloc_profile() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICK: AtomicU64 = AtomicU64::new(0);

    if std::env::var_os("DALY_JEMALLOC_PROF").is_none() {
        return;
    }
    let n = TICK.fetch_add(1, Ordering::Relaxed);
    if !n.is_multiple_of(10) {
        return;
    }
    let ts = Utc::now().format("%Y%m%dT%H%M%S");
    let path = format!("/tmp/jeprof.{ts}.heap");
    let Ok(cpath) = std::ffi::CString::new(path.clone()) else { return };
    // mallctl("prof.dump", NULL, NULL, &filename, sizeof(ptr)).
    // Échoue proprement (ENOENT) si le binaire n'a pas prof compilé/activé.
    let res = unsafe { tikv_jemalloc_ctl::raw::write(b"prof.dump\0", cpath.as_ptr()) };
    match res {
        Ok(()) => info!(profile = %path, "jemalloc heap profile écrit"),
        Err(e) => warn!(error = %e, "jemalloc prof.dump a échoué (prof non activé ?)"),
    }
}

#[cfg(target_env = "msvc")]
fn maybe_dump_jemalloc_profile() {}

// =============================================================================
// Auto-télémétrie mémoire du process (RSS + jemalloc)
// =============================================================================

async fn write_process_memory_metrics(state: &AppState) {
    let Some(store) = state.metrics_store() else { return };
    let stats = crate::redb_writes::ProcessMemoryStats {
        rss_bytes: read_rss_bytes("/proc/self/status").await,
        ..jemalloc_stats()
    };
    crate::redb_writes::write_process_memory(&store.writer(), &state.redb_rl, &stats);
}

/// Mémoire occupée par un processus (VmRSS), en octets ; `status` : son fichier `/proc/<pid>/status`.
async fn read_rss_bytes(status: &str) -> Option<u64> {
    let content = tokio::fs::read_to_string(status).await.ok()?;
    let kb: u64 = content
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some(kb * 1024)
}

/// Statistiques jemalloc via mallctl (tikv-jemalloc-ctl). `epoch::advance()`
/// est obligatoire avant lecture : les compteurs agrégés ne sont rafraîchis
/// qu'au passage d'epoch. Coût négligeable à 1 appel / 30 s.
#[cfg(not(target_env = "msvc"))]
fn jemalloc_stats() -> crate::redb_writes::ProcessMemoryStats {
    use tikv_jemalloc_ctl::{epoch, stats};
    if epoch::advance().is_err() {
        return crate::redb_writes::ProcessMemoryStats::default();
    }
    crate::redb_writes::ProcessMemoryStats {
        rss_bytes:          None,
        jemalloc_allocated: stats::allocated::read().ok().map(|v| v as u64),
        jemalloc_active:    stats::active::read().ok().map(|v| v as u64),
        jemalloc_resident:  stats::resident::read().ok().map(|v| v as u64),
        jemalloc_mapped:    stats::mapped::read().ok().map(|v| v as u64),
        jemalloc_retained:  stats::retained::read().ok().map(|v| v as u64),
    }
}

#[cfg(target_env = "msvc")]
fn jemalloc_stats() -> crate::redb_writes::ProcessMemoryStats {
    crate::redb_writes::ProcessMemoryStats::default()
}

// =============================================================================
// Collecte complète
// =============================================================================

async fn collect_snapshot(
    state: &AppState,
    net_rx_bps: u64,
    net_tx_bps: u64,
    prev_procs: &ProcSample,
    curr_procs: &ProcSample,
) -> MonitorSnapshot {
    let mut services         = Vec::new();
    let mut network_services = Vec::new();
    let mut auto_actions     = Vec::new();

    // ── Services systemd ──────────────────────────────────────────────────────
    for (name, role, mut status) in read_systemd_services().await {
        let mut active = status == "active";
        // Répondre prouve la marche, même si systemctl est injoignable.
        if name == "daly-bms" && !active {
            (active, status) = (true, "active".to_string());
        } else if name == "energy-manager" && !active && tcp_probe("127.0.0.1", 8081).await {
            (active, status) = (true, "active (port 8081)".to_string());
        } else if name == "mosquitto-broker" && !active {
            active = tcp_probe("127.0.0.1", 1883).await;
        }
        services.push(ServiceStatus { name: name.to_string(), role: role.to_string(), active, status });
    }

    // ── Sondes TCP ───────────────────────────────────────────────────────────
    for &(name, host, port, svc_to_restart) in TCP_SERVICES {
        let reachable = tcp_probe(host, port).await;

        if !reachable {
            if let Some(svc) = svc_to_restart {
                if restart_systemd_service(svc).await {
                    let msg = format!("Redémarré service systemd: {}", svc);
                    info!("{}", msg);
                    auto_actions.push(msg);
                    network_services.push(ServiceStatus {
                        name: name.to_string(), role: String::new(), active: false, status: "restarted".to_string(),
                    });
                } else {
                    warn!("Échec redémarrage service systemd: {}", svc);
                    network_services.push(ServiceStatus {
                        name: name.to_string(), role: String::new(), active: false, status: "down".to_string(),
                    });
                }
            } else {
                network_services.push(ServiceStatus {
                    name: name.to_string(), role: String::new(), active: false, status: "unreachable".to_string(),
                });
            }
        } else {
            network_services.push(ServiceStatus {
                name: name.to_string(), role: String::new(), active: true, status: format!("{}:{}", host, port),
            });
        }
    }

    // ── Port série RS485 ─────────────────────────────────────────────────────
    // Port configuré (`[serial] port`) : FTDI by-id, HAT /dev/ttySC0… — vide en
    // détection automatique, compté alors comme absent.
    let serial_port = &state.config.serial.port;
    let serial_port_ok = !serial_port.is_empty()
        && tokio::fs::metadata(serial_port).await.is_ok();

    // ── Métriques système ────────────────────────────────────────────────────
    let load_avg       = read_load_avg().await;
    let cpu_percent    = read_cpu_percent().await;
    let disks          = read_disks().await;
    let disk_percent   = disks.first().map_or(0.0, |d| d.percent);
    let uptime_secs    = read_uptime_secs().await;
    let (mem_total_mb, mem_used_mb, mem_avail_mb) = read_memory_detailed().await;
    let (swap_total_mb, swap_used_mb) = read_swap().await;
    let memory_percent = if mem_total_mb > 0 {
        (mem_used_mb as f32 / mem_total_mb as f32) * 100.0
    } else { 0.0 };
    let _ = mem_avail_mb; // used only to compute mem_used_mb above

    // ── Température CPU ───────────────────────────────────────────────────────
    let cpu_temp_c = read_cpu_temp().await;

    // ── Processus ─────────────────────────────────────────────────────────────
    let processes = list_processes(prev_procs, curr_procs, mem_total_mb).await;

    MonitorSnapshot {
        timestamp: Utc::now(),
        services,
        network_services,
        serial_port_ok,
        load_avg,
        cpu_percent,
        memory_percent,
        disk_percent,
        disks,
        uptime_secs,
        auto_actions,
        processes,
        mem_total_mb,
        mem_used_mb,
        swap_total_mb,
        swap_used_mb,
        net_rx_bps,
        net_tx_bps,
        cpu_temp_c,
    }
}

// =============================================================================
// Processus — /proc/<pid>/stat
// =============================================================================

/// Unités de temps processeur par seconde dans `/proc` : 100 sur tout Linux (USER_HZ).
const TICKS_PER_SEC: f64 = 100.0;

/// Lignes affichées et enregistrées.
const TOP_PROCESSES: usize = 20;

/// Un processus tel que lu dans `/proc/<pid>/stat`.
#[derive(Debug, Clone, PartialEq)]
struct ProcStat {
    name: String,
    state: String,
    /// Temps processeur utilisé depuis son démarrage, tous fils compris.
    cpu_ticks: u64,
    /// Heure de démarrage : distingue deux processus qui ont eu le même PID.
    start: u64,
    rss_pages: u64,
}

/// Relevé des processus ; deux relevés donnent la consommation entre les deux.
struct ProcSample {
    at: Instant,
    procs: HashMap<u32, ProcStat>,
}

fn parse_proc_stat(text: &str) -> Option<ProcStat> {
    // Le nom peut contenir des espaces et des parenthèses : la dernière ferme.
    let (head, tail) = text.rsplit_once(')')?;
    let f: Vec<&str> = tail.split_whitespace().collect();
    let num = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some(ProcStat {
        name: head.split_once('(')?.1.to_string(),
        state: f.first()?.to_string(),
        cpu_ticks: num(11)? + num(12)?,
        start: num(19)?,
        rss_pages: num(21)?,
    })
}

async fn sample_processes() -> ProcSample {
    tokio::task::spawn_blocking(|| {
        let procs = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let pid: u32 = e.file_name().to_str()?.parse().ok()?;
                Some((pid, parse_proc_stat(&std::fs::read_to_string(e.path().join("stat")).ok()?)?))
            })
            .collect();
        ProcSample { at: Instant::now(), procs }
    })
    .await
    .unwrap_or_else(|_| ProcSample { at: Instant::now(), procs: HashMap::new() })
}

/// Les plus gourmands entre deux relevés, à consommation égale les plus lourds en mémoire.
/// 100 % = un cœur occupé en permanence. Un processus né entre les deux compte depuis sa naissance.
fn busiest(prev: &HashMap<u32, ProcStat>, curr: &HashMap<u32, ProcStat>, elapsed_s: f64) -> Vec<(u32, f32)> {
    let mut l: Vec<(u32, f32, u64)> = curr
        .iter()
        .map(|(pid, p)| {
            let before = prev.get(pid).filter(|x| x.start == p.start).map_or(0, |x| x.cpu_ticks);
            let used_s = p.cpu_ticks.saturating_sub(before) as f64 / TICKS_PER_SEC;
            (*pid, (used_s / elapsed_s.max(0.1) * 100.0) as f32, p.rss_pages)
        })
        .collect();
    l.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    l.truncate(TOP_PROCESSES);
    l.into_iter().map(|(pid, cpu, _)| (pid, cpu)).collect()
}

async fn list_processes(prev: &ProcSample, curr: &ProcSample, mem_total_mb: u64) -> Vec<ProcessInfo> {
    let elapsed_s = curr.at.duration_since(prev.at).as_secs_f64();
    let mut l = Vec::with_capacity(TOP_PROCESSES);
    for (pid, cpu_percent) in busiest(&prev.procs, &curr.procs, elapsed_s) {
        let p = &curr.procs[&pid];
        // Un fil du noyau n'a pas de mémoire propre.
        let mem_rss_mb = read_rss_bytes(&format!("/proc/{pid}/status")).await.unwrap_or(0) as f32 / 1_048_576.0;
        l.push(ProcessInfo {
            pid,
            name: p.name.clone(),
            cpu_percent,
            mem_percent: if mem_total_mb > 0 { mem_rss_mb / mem_total_mb as f32 * 100.0 } else { 0.0 },
            mem_rss_mb,
            state: p.state.clone(),
        });
    }
    l
}

// =============================================================================
// Réseau I/O — /proc/net/dev
// =============================================================================

/// Retourne (rx_bytes_total, tx_bytes_total) pour toutes les ifaces non-loopback.
async fn read_net_bytes() -> (u64, u64) {
    let Ok(content) = tokio::fs::read_to_string("/proc/net/dev").await else {
        return (0, 0);
    };
    let mut rx_total = 0u64;
    let mut tx_total = 0u64;
    for line in content.lines() {
        let line = line.trim();
        // Skip header lines and loopback
        let Some(colon_pos) = line.find(':') else { continue };
        let iface = line[..colon_pos].trim();
        if iface == "lo" { continue; }
        let data = &line[colon_pos + 1..];
        let mut fields = data.split_whitespace();
        if let Some(rx) = fields.next().and_then(|v| v.parse::<u64>().ok()) {
            rx_total += rx;
        }
        // Skip 7 receive fields (packets, errs, drop, fifo, frame, compressed, multicast)
        for _ in 0..7 { fields.next(); }
        if let Some(tx) = fields.next().and_then(|v| v.parse::<u64>().ok()) {
            tx_total += tx;
        }
    }
    (rx_total, tx_total)
}

// =============================================================================
// Température CPU
// =============================================================================

async fn read_cpu_temp() -> Option<f32> {
    // Raspberry Pi 5 / generic Linux thermal zone
    let paths = [
        "/sys/class/thermal/thermal_zone0/temp",
        "/sys/class/hwmon/hwmon0/temp1_input",
    ];
    for path in &paths {
        if let Ok(s) = tokio::fs::read_to_string(path).await {
            if let Ok(v) = s.trim().parse::<f32>() {
                return Some(v / 1000.0);
            }
        }
    }
    None
}

// =============================================================================
// Mémoire détaillée
// =============================================================================

/// Retourne (total_mb, used_mb, available_mb)
async fn read_memory_detailed() -> (u64, u64, u64) {
    let Ok(content) = tokio::fs::read_to_string("/proc/meminfo").await else {
        return (0, 0, 0);
    };
    let mut total: u64 = 0;
    let mut available: u64 = 0;
    for line in content.lines() {
        if line.starts_with("MemTotal:") {
            total = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if line.starts_with("MemAvailable:") {
            available = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    let used = total.saturating_sub(available);
    (total / 1024, used / 1024, available / 1024)
}

async fn read_swap() -> (u64, u64) {
    let Ok(content) = tokio::fs::read_to_string("/proc/meminfo").await else {
        return (0, 0);
    };
    let mut total: u64 = 0;
    let mut free: u64 = 0;
    for line in content.lines() {
        if line.starts_with("SwapTotal:") {
            total = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        } else if line.starts_with("SwapFree:") {
            free = line.split_whitespace().nth(1).and_then(|v| v.parse().ok()).unwrap_or(0);
        }
    }
    (total / 1024, total.saturating_sub(free) / 1024)
}

// =============================================================================
// Helpers système (inchangés)
// =============================================================================

async fn tcp_probe(host: &str, port: u16) -> bool {
    let addr = format!("{}:{}", host, port);
    tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(addr))
        .await.map(|r| r.is_ok()).unwrap_or(false)
}

/// État des unités installées de `SYSTEMD_SERVICES` : (unité, rôle, état), dans l'ordre de la liste.
async fn read_systemd_services() -> Vec<(&'static str, &'static str, String)> {
    let out = Command::new("systemctl")
        .args(["show", "--property=Id,LoadState,ActiveState"])
        .args(SYSTEMD_SERVICES.iter().map(|(name, _)| format!("{name}.service")))
        .output()
        .await;
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    parse_systemd_show(&text)
}

/// `systemctl show` sépare les unités par une ligne vide. Une unité sans réponse est « unknown ».
fn parse_systemd_show(text: &str) -> Vec<(&'static str, &'static str, String)> {
    let value = |bloc: &str, key: &str| {
        bloc.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string)
    };
    SYSTEMD_SERVICES
        .iter()
        .filter_map(|&(name, role)| {
            let id = format!("{name}.service");
            let bloc = text.split("\n\n").find(|b| value(b, "Id=").as_deref() == Some(id.as_str()));
            let Some(bloc) = bloc else { return Some((name, role, "unknown".to_string())) };
            if value(bloc, "LoadState=").as_deref() == Some("not-found") {
                return None;
            }
            Some((name, role, value(bloc, "ActiveState=").unwrap_or_else(|| "unknown".to_string())))
        })
        .collect()
}

async fn read_load_avg() -> [f32; 3] {
    tokio::fs::read_to_string("/proc/loadavg").await.ok()
        .and_then(|s| {
            let mut p = s.split_whitespace();
            let a: f32 = p.next()?.parse().ok()?;
            let b: f32 = p.next()?.parse().ok()?;
            let c: f32 = p.next()?.parse().ok()?;
            Some([a, b, c])
        })
        .unwrap_or([0.0, 0.0, 0.0])
}

async fn read_cpu_percent() -> f32 {
    let read_stat = || async {
        tokio::fs::read_to_string("/proc/stat").await.ok().and_then(|s| {
            let line = s.lines().next()?;
            let mut parts = line.split_whitespace().skip(1);
            let user:    u64 = parts.next()?.parse().ok()?;
            let nice:    u64 = parts.next()?.parse().ok()?;
            let system:  u64 = parts.next()?.parse().ok()?;
            let idle:    u64 = parts.next()?.parse().ok()?;
            let iowait:  u64 = parts.next()?.parse().ok()?;
            let irq:     u64 = parts.next()?.parse().ok()?;
            let softirq: u64 = parts.next()?.parse().ok()?;
            let total = user + nice + system + idle + iowait + irq + softirq;
            Some((total, idle + iowait))
        })
    };
    let before = read_stat().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let after  = read_stat().await;
    if let (Some((t1, i1)), Some((t2, i2))) = (before, after) {
        let dt = (t2 - t1) as f32;
        let di = (i2 - i1) as f32;
        if dt > 0.0 { (1.0 - di / dt) * 100.0 } else { 0.0 }
    } else { 0.0 }
}

async fn read_disks() -> Vec<DiskUsage> {
    let out = Command::new("df")
        .args(["-B1", "--output=target,size,used,avail,pcent"])
        .args(DISKS.iter().map(|(_, mount)| *mount))
        .output()
        .await;
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    parse_df(&text)
}

/// Un disque absent n'a pas de ligne à son point de montage (`df` donne alors celle du disque
/// système) : `mounted` est faux et les valeurs sont nulles.
fn parse_df(text: &str) -> Vec<DiskUsage> {
    DISKS
        .iter()
        .map(|&(name, mount)| {
            let f = text
                .lines()
                .map(|l| l.split_whitespace().collect::<Vec<_>>())
                .find(|f| f.len() == 5 && f[0] == mount);
            let gb = |i: usize| {
                f.as_ref().and_then(|f| f[i].parse::<f64>().ok()).map_or(0.0, |v| (v / 1e8).round() / 10.0)
            };
            DiskUsage {
                name: name.to_string(),
                mount: mount.to_string(),
                mounted: f.is_some(),
                total_gb: gb(1),
                used_gb: gb(2),
                free_gb: gb(3),
                percent: f.as_ref().and_then(|f| f[4].trim_end_matches('%').parse().ok()).unwrap_or(0.0),
            }
        })
        .collect()
}

async fn read_uptime_secs() -> u64 {
    tokio::fs::read_to_string("/proc/uptime").await.ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

// =============================================================================
// Watchdog
// =============================================================================

const WATCHDOG_SERVICES: &[(&str, &str, u16, Option<&str>)] = &[
    // (label, host, port, systemd_unit_à_restart_si_injoignable)
    // L'unit énergy-manager.service doit être restartable par dalybms
    // via la règle polkit `contrib/polkit/50-dalybms-systemd-restart.rules`.
    ("energy-manager", "127.0.0.1", 8081, Some("energy-manager")),
];

const WATCHDOG_INTERVAL:      Duration = Duration::from_secs(15);
const WATCHDOG_CONFIRM_DELAY: Duration = Duration::from_secs(5);
const WATCHDOG_COOLDOWN:      Duration = Duration::from_secs(120);

pub async fn run_watchdog_agent(_state: AppState) {
    info!("Watchdog démarré (intervalle: {}s, cooldown: {}s)",
        WATCHDOG_INTERVAL.as_secs(), WATCHDOG_COOLDOWN.as_secs());
    let mut ticker       = interval(WATCHDOG_INTERVAL);
    let mut last_restart: Vec<Option<Instant>> = vec![None; WATCHDOG_SERVICES.len()];

    loop {
        ticker.tick().await;
        for (idx, &(name, host, port, systemd_unit)) in WATCHDOG_SERVICES.iter().enumerate() {
            if !tcp_probe(host, port).await {
                tokio::time::sleep(WATCHDOG_CONFIRM_DELAY).await;
                if tcp_probe(host, port).await { continue; }

                let cooldown_ok = last_restart[idx]
                    .map(|t| t.elapsed() >= WATCHDOG_COOLDOWN)
                    .unwrap_or(true);
                if !cooldown_ok {
                    warn!("Watchdog: {} injoignable mais cooldown actif", name);
                    continue;
                }

                warn!("Watchdog: {} injoignable — tentative de redémarrage", name);
                if let Some(unit) = systemd_unit {
                    if restart_systemd_service(unit).await {
                        info!("Watchdog: {} redémarré avec succès", name);
                        last_restart[idx] = Some(Instant::now());
                    } else {
                        warn!("Watchdog: échec redémarrage de {}", name);
                    }
                }
            }
        }
    }
}

// =============================================================================
// Métriques système → metrics-store (redb)
// =============================================================================

// Phase 5 cleanup : la fonction build_monitor_vm_rows() qui sérialisait les
// métriques système (pi5_cpu_percent, pi5_memory_percent, pi5_disk_percent,
// pi5_load_avg, pi5_cpu_temp_c, pi5_process_*) au format VmRow a été retirée
// avec le client VM. Pour réintroduire l'export de ces séries vers
// metrics-store, ajouter un hook dans state.rs::on_monitor_snapshot qui
// pousse directement dans le Writer redb (TODO si besoin réel d'observabilité
// système en prod).

// =============================================================================
// Point d'entrée unique — remplace les deux tokio::spawn dans main.rs
// =============================================================================

/// Démarre monitor_agent et watchdog_agent en arrière-plan.
/// Appeler depuis main.rs à la place des deux tokio::spawn séparés.
///
/// Note : l'instrumentation `tokio_metrics::TaskMonitor` a été retirée
/// après Phase 5 (l'exporteur VM qui consommait ces métriques a été retiré
/// avec le client VM, donc le TaskMonitor était orphelin). Le TaskMonitor
/// retenait un `Arc<RawMetrics>` par task instrumentée pour la durée de vie
/// du programme — supprimé pour éliminer cette rétention (audit fuite
/// mémoire phase 2.3, mai 2026).
pub fn spawn_all(state: AppState) {
    // Supervision (audit robustesse §2/§4) : si un agent se termine (retour) —
    // ce qui ne doit jamais arriver pour une boucle de monitoring/watchdog —
    // `spawn_critical` arrête le process pour un redémarrage propre par systemd,
    // au lieu de laisser le heartbeat manquant déclencher WatchdogSec (60 s). Le
    // heartbeat systemd vit dans monitor_agent : sa mort silencieuse donnait
    // auparavant une fausse impression de santé. Panics déjà fatals (panic=abort).
    let s_mon = state.clone();
    crate::spawn_critical(async move {
        run_monitor_agent(s_mon).await;
        tracing::error!("monitor_agent terminé de façon inattendue");
    });
    let s_wd = state.clone();
    crate::spawn_critical(async move {
        run_watchdog_agent(s_wd).await;
        tracing::error!("watchdog_agent terminé de façon inattendue");
    });
}

/// Redémarre une unité systemd. Nécessite une règle polkit autorisant
/// l'utilisateur `dalybms` à gérer l'unité concernée (voir
/// `contrib/polkit/50-dalybms-systemd-restart.rules`).
async fn restart_systemd_service(name: &str) -> bool {
    match Command::new("systemctl").args(["restart", name]).output().await {
        Ok(out) => {
            if !out.status.success() {
                warn!("systemctl restart {} → stderr: {}",
                    name, String::from_utf8_lossy(&out.stderr).trim());
            }
            out.status.success()
        }
        Err(e) => { warn!("systemctl restart {} → erreur: {}", name, e); false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn services_installes_seulement() {
        let l = parse_systemd_show(
            "Id=daly-bms.service\nLoadState=loaded\nActiveState=active\n\n\
             Id=smbd.service\nLoadState=not-found\nActiveState=inactive\n\n\
             Id=home-rules.service\nLoadState=loaded\nActiveState=failed\n",
        );
        let etat = |n: &str| l.iter().find(|(x, ..)| *x == n).map(|(.., s)| s.as_str());
        assert_eq!(etat("daly-bms"), Some("active"));
        assert_eq!(etat("home-rules"), Some("failed"));
        assert_eq!(etat("smbd"), None, "non installé : pas affiché");
        assert_eq!(etat("nginx"), Some("unknown"), "sans réponse : affiché, inconnu");
    }

    #[test]
    fn processus_lu_dans_proc() {
        let p = parse_proc_stat("186673 (santuario-musiq) S 1 186673 186673 0 -1 4194560 3563 29 298 0 110321 3946 0 0 30 10 3 0 15377462 574308352 2044 18446744073709551615 1 1 0 0").unwrap();
        assert_eq!((p.name.as_str(), p.state.as_str(), p.cpu_ticks, p.start, p.rss_pages), ("santuario-musiq", "S", 114_267, 15_377_462, 2044));
        let p = parse_proc_stat("7 (a) b (c) R 1 7 7 0 -1 0 0 0 0 0 5 6 0 0 20 0 1 0 99 0 3").unwrap();
        assert_eq!((p.name.as_str(), p.cpu_ticks, p.start, p.rss_pages), ("a) b (c", 11, 99, 3));
        assert_eq!(parse_proc_stat("7 (tronqué) R 1 7"), None);
    }

    #[test]
    fn consommation_entre_deux_releves() {
        let p = |cpu_ticks, start, rss_pages| ProcStat { name: "x".into(), state: "S".into(), cpu_ticks, start, rss_pages };
        // 1 : a beaucoup travaillé, au repos ; 2 : deux cœurs ; 3 : né depuis ; 4 : même PID, autre processus ; 5 : fini.
        let avant = HashMap::from([(1, p(114_267, 10, 9)), (2, p(1_000, 10, 1)), (4, p(5_000, 10, 1)), (5, p(1, 10, 1))]);
        let apres = HashMap::from([(1, p(114_267, 10, 9)), (2, p(7_000, 10, 1)), (3, p(300, 900, 1)), (4, p(30, 900, 1))]);
        assert_eq!(busiest(&avant, &apres, 30.0), [(2, 200.0), (3, 10.0), (4, 1.0), (1, 0.0)]);
        // Au repos, les plus lourds d'abord ; 20 lignes au plus.
        let tous: HashMap<u32, ProcStat> = (1..=30).map(|i| (i, p(50, 1, i as u64))).collect();
        let l = busiest(&tous, &tous, 30.0);
        assert_eq!((l.len(), l[0], l[19]), (20, (30, 0.0), (11, 0.0)));
    }

    #[test]
    fn disques_et_nvme_absent() {
        let tete = "Mounted on 1B-blocks Used Avail Use%\n/ 30187118592 19685474304 9200000000 69%\n";
        let l = parse_df(&format!("{tete}/mnt/nvme 250903556096 123205210112 115000000000 52%\n"));
        assert_eq!((l[0].percent, l[0].total_gb, l[0].mounted), (69.0, 30.2, true));
        assert_eq!((l[1].percent, l[1].used_gb, l[1].free_gb), (52.0, 123.2, 115.0));
        // NVMe non monté : df répète la ligne du disque système.
        let l = parse_df(&format!("{tete}/ 30187118592 19685474304 9200000000 69%\n"));
        assert!(!l[1].mounted && l[1].percent == 0.0);
    }
}
