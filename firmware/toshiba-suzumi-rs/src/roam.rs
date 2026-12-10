//! Choix du point d'accès WiFi — **logique pure**, testable sur host.
//!
//! Le réseau est diffusé par plusieurs points d'accès (même SSID). Mesuré le
//! 10/12/2026 sur Shorai-31 : associée à un point d'accès du canal 6 à
//! −81 dBm, la carte perdait 20 à 73 % des trames de 1000 à 1472 o ; sur
//! celui du canal 11 à −63 dBm, 0 % à toutes les tailles. ESP-IDF ne change
//! jamais de point d'accès une fois associé : le firmware choisit donc
//! lui-même le plus fort (connexion par BSSID) et réévalue périodiquement.

/// Point d'accès vu au scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeenAp {
    pub bssid: [u8; 6],
    pub channel: u8,
    pub rssi: i8,
}

/// En dessous de ce RSSI (dBm), on cherche un meilleur point d'accès.
pub const ROAM_BELOW_DBM: i8 = -70;
/// Gain minimal (dB) pour changer de point d'accès (hystérésis).
pub const ROAM_MIN_GAIN_DB: i8 = 10;

/// Agrège plusieurs scans (un point d'accès peut manquer à un scan) en gardant
/// le meilleur RSSI par BSSID, puis renvoie le plus fort.
pub fn strongest(scans: &[Vec<SeenAp>]) -> Option<SeenAp> {
    let mut best: Vec<SeenAp> = Vec::new();
    for ap in scans.iter().flatten() {
        match best.iter_mut().find(|b| b.bssid == ap.bssid) {
            Some(b) if ap.rssi > b.rssi => *b = *ap,
            Some(_) => {}
            None => best.push(*ap),
        }
    }
    best.into_iter().max_by_key(|a| a.rssi)
}

/// Faut-il quitter le point d'accès courant pour `candidate` ?
pub fn should_roam(current_bssid: [u8; 6], current_rssi: i8, candidate: &SeenAp) -> bool {
    candidate.bssid != current_bssid
        && current_rssi < ROAM_BELOW_DBM
        && candidate.rssi as i16 - current_rssi as i16 >= ROAM_MIN_GAIN_DB as i16
}

/// BSSID en texte (`aa:bb:cc:dd:ee:ff`).
pub fn bssid_str(b: &[u8; 6]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(last: u8, channel: u8, rssi: i8) -> SeenAp {
        SeenAp { bssid: [0xf8, 0x5b, 0x1b, 0xbc, 0x15, last], channel, rssi }
    }

    #[test]
    fn strongest_merges_scans_and_keeps_best_reading() {
        // 1er scan : le point d'accès du canal 11 manque ; 2e scan : il apparaît.
        let scans = vec![vec![ap(0x74, 6, -81)], vec![ap(0x74, 6, -83), ap(0x9c, 11, -63)]];
        assert_eq!(strongest(&scans), Some(ap(0x9c, 11, -63)));
        assert_eq!(strongest(&[vec![ap(1, 6, -80)], vec![ap(1, 6, -70)]]), Some(ap(1, 6, -70)));
        assert_eq!(strongest(&[]), None);
    }

    #[test]
    fn roaming_needs_weak_link_and_clear_gain() {
        let cur = [0xf8, 0x5b, 0x1b, 0xbc, 0x15, 0x74];
        assert!(should_roam(cur, -81, &ap(0x9c, 11, -63)), "cas mesuré le 10/12");
        assert!(!should_roam(cur, -65, &ap(0x9c, 11, -50)), "lien correct : on reste");
        assert!(!should_roam(cur, -81, &ap(0x9c, 11, -75)), "gain < 10 dB : on reste");
        assert!(!should_roam(cur, -85, &ap(0x74, 6, -60)), "même point d'accès");
    }

    #[test]
    fn bssid_formatting() {
        assert_eq!(bssid_str(&[0xf8, 0x5b, 0x1b, 0xbc, 0x15, 0x9c]), "f8:5b:1b:bc:15:9c");
    }
}
