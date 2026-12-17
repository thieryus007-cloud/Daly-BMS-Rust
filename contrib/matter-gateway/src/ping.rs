//! Ping IPv6 d'un appareil depuis le Pi5, par `/usr/bin/ping` sans privilège (socket ICMP non
//! privilégiée : `net.ipv4.ping_group_range` couvre tous les groupes sur le Pi5). La cible est
//! toujours une adresse annoncée par l'appareil lui-même, jamais une adresse de l'appelant.

use std::net::Ipv6Addr;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{anyhow, bail};

const PING: &str = "/usr/bin/ping";
/// Échos envoyés.
pub const COUNT: u32 = 4;
/// Durée maximale de `ping` en secondes : un appareil endormi ne répond qu'à son réveil.
const DEADLINE_S: u32 = 12;

/// Préfixes IPv6 routés par le Pi5 (format de `/proc/net/ipv6_route`), hors route par défaut,
/// routes d'hôte, interface `lo`, lien local et multicast : le préfixe Thread annoncé par les
/// OTBR et celui du réseau local.
#[must_use]
pub fn routed_prefixes(table: &str) -> Vec<(Ipv6Addr, u8)> {
    let mut out = Vec::new();
    for line in table.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 10 {
            continue;
        }
        let (Ok(dest), Ok(len)) = (u128::from_str_radix(f[0], 16), u8::from_str_radix(f[1], 16)) else {
            continue;
        };
        let net = Ipv6Addr::from(dest);
        let link_local = net.segments()[0] & 0xffc0 == 0xfe80;
        if len == 0 || len > 127 || f[9] == "lo" || net.is_multicast() || link_local {
            continue;
        }
        if !out.contains(&(net, len)) {
            out.push((net, len));
        }
    }
    out
}

fn in_prefix(ip: Ipv6Addr, (net, len): (Ipv6Addr, u8)) -> bool {
    let mask = u128::MAX.checked_shl(128 - u32::from(len)).unwrap_or(0);
    u128::from(ip) & mask == u128::from(net) & mask
}

/// Adresse à pinguer : la première que le Pi5 route (préfixe Thread des OTBR, réseau local),
/// sinon la première annoncée (`false` : sans route connue, la réponse est peu probable).
#[must_use]
pub fn pick(addrs: &[Ipv6Addr], prefixes: &[(Ipv6Addr, u8)]) -> Option<(Ipv6Addr, bool)> {
    addrs
        .iter()
        .find(|a| prefixes.iter().any(|p| in_prefix(**a, *p)))
        .map(|a| (*a, true))
        .or_else(|| addrs.first().map(|a| (*a, false)))
}

#[derive(Debug, PartialEq)]
pub struct Stats {
    pub sent: u32,
    pub received: u32,
    /// min, moyenne, max en ms (absent sans aucune réponse).
    pub rtt_ms: Option<(f64, f64, f64)>,
}

/// Résumé de `ping -q` (sortie en anglais, `LC_ALL=C`).
#[must_use]
pub fn parse(out: &str) -> Option<Stats> {
    let (mut sent, mut received, mut rtt) = (None, None, None);
    for line in out.lines() {
        if let Some((a, rest)) = line.split_once(" packets transmitted, ") {
            sent = a.trim().parse().ok();
            received = rest.split_whitespace().next().and_then(|r| r.parse().ok());
        } else if line.starts_with("rtt ") || line.starts_with("round-trip ") {
            if let Some((_, v)) = line.split_once(" = ") {
                let n: Vec<f64> = v.split(['/', ' ']).filter_map(|x| x.parse().ok()).collect();
                if n.len() >= 3 {
                    rtt = Some((n[0], n[1], n[2]));
                }
            }
        }
    }
    Some(Stats { sent: sent?, received: received?, rtt_ms: rtt })
}

/// Envoie `COUNT` échos ICMPv6 à `addr`.
///
/// # Errors
/// `ping` absent, refusé (pas de route, adresse interdite) ou sortie illisible.
pub async fn run(addr: Ipv6Addr) -> anyhow::Result<Stats> {
    let child = tokio::process::Command::new(PING)
        .env_clear()
        .env("LC_ALL", "C")
        .args(["-6", "-n", "-q", "-i", "0.5", "-W", "3"])
        .args(["-c", &COUNT.to_string(), "-w", &DEADLINE_S.to_string()])
        .arg(addr.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(u64::from(DEADLINE_S) + 5), child)
        .await
        .map_err(|_| anyhow!("ping sans fin"))??;
    if let Some(s) = parse(&String::from_utf8_lossy(&out.stdout)) {
        return Ok(s);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    bail!("ping impossible : {}", err.lines().next().map_or("sortie illisible", str::trim))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Extrait de /proc/net/ipv6_route (adresses de documentation).
    const TABLE: &str = "\
00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000001 00000400 00000001 00000000 00000003    wlan0
fd000db8000200000000000000000000 40 00000000000000000000000000000000 00 fe800000000000000000000000000002 00000258 00000001 00000000 00000003    wlan0
fd000db8000200000000000000000000 40 00000000000000000000000000000000 00 fe800000000000000000000000000003 00000258 00000001 00000000 00000003    wlan0
fd000db8000900000000000000000000 40 00000000000000000000000000000000 00 00000000000000000000000000000000 00000258 00000001 00000000 00000001    wlan0
fe800000000000000000000000000000 40 00000000000000000000000000000000 00 00000000000000000000000000000000 00000100 00000001 00000000 00000001    wlan0
fd000db8000900000000000000000042 80 00000000000000000000000000000000 00 00000000000000000000000000000000 00000000 00000002 00000000 80200001       lo
ff000000000000000000000000000000 08 00000000000000000000000000000000 00 00000000000000000000000000000000 00000100 00000004 00000000 00000001    wlan0
";

    fn ip(s: &str) -> Ipv6Addr {
        s.parse().expect("ip")
    }

    #[test]
    fn only_routed_prefixes_are_kept() {
        let p = routed_prefixes(TABLE);
        assert_eq!(p, [(ip("fd00:db8:2::"), 64), (ip("fd00:db8:9::"), 64)]);
    }

    #[test]
    fn the_routed_address_is_chosen() {
        let p = routed_prefixes(TABLE);
        // Adresse du maillage (non routée) annoncée avant l'adresse du préfixe des OTBR.
        let addrs = [ip("fd00:db8:1::ff:fe00:1c01"), ip("fd00:db8:2::5")];
        assert_eq!(pick(&addrs, &p), Some((ip("fd00:db8:2::5"), true)));
        assert_eq!(pick(&addrs[..1], &p), Some((ip("fd00:db8:1::ff:fe00:1c01"), false)));
        assert_eq!(pick(&[], &p), None);
    }

    #[test]
    fn ping_summaries_are_read() {
        let ok = "PING fd00:db8:2::5 (fd00:db8:2::5) 56 data bytes\n\n--- fd00:db8:2::5 ping statistics ---\n\
                  4 packets transmitted, 3 received, 25% packet loss, time 1503ms\n\
                  rtt min/avg/max/mdev = 45.409/131.266/290.327/112.591 ms\n";
        assert_eq!(parse(ok), Some(Stats { sent: 4, received: 3, rtt_ms: Some((45.409, 131.266, 290.327)) }));
        let none = "--- fd00:db8:2::5 ping statistics ---\n4 packets transmitted, 0 received, 100% packet loss, time 12000ms\n";
        assert_eq!(parse(none), Some(Stats { sent: 4, received: 0, rtt_ms: None }));
        let errors = "4 packets transmitted, 0 received, +4 errors, 100% packet loss, time 3004ms\n";
        assert_eq!(parse(errors), Some(Stats { sent: 4, received: 0, rtt_ms: None }));
        assert_eq!(parse("ping: connect: Network is unreachable\n"), None);
    }
}
