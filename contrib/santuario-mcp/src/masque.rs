//! Masquage des identifiants matériels avant tout envoi au modèle (plan § 5.7 C, § 7.1).
//!
//! Un objet `ble:<12 hex>` (dérivé de la MAC) devient `ble:<nom-de-l-appareil>`, alias
//! réversible pour les paramètres des outils. Les MAC, les sujets `tongou_…` et
//! `shellypro2pm-…`, l'identifiant du portail Venus (`N/<portail>/…`) et les adresses du
//! réseau local (origine d'un changement de réglage) sont masqués.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

static MOTIFS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b", "<mac>"),
        (r"tongou_[0-9A-Fa-f]{6}", "tongou_<masqué>"),
        (r"shellypro2pm-[0-9A-Fa-f]{6,}", "shellypro2pm-<masqué>"),
        (r"N/[0-9A-Fa-f]{12}/", "N/<portail>/"),
        (r"ble:[0-9A-Fa-f]{12}\b", "ble:<masqué>"),
        (r"\b(?:192\.168|10\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01]))\.\d{1,3}\.\d{1,3}\b", "<adresse locale>"),
    ]
    .into_iter()
    .map(|(m, r)| (Regex::new(m).expect("motif"), r))
    .collect()
});

static HEX12: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^ble:([0-9A-Fa-f]{12})$").expect("motif"));

#[derive(Default)]
pub struct Masque {
    /// (identifiant réel sans « ble: », alias sans « ble: »).
    paires: Vec<(String, String)>,
}

pub(crate) fn slug(nom: &str) -> String {
    let mut s = String::new();
    for c in nom.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    s.trim_matches('-').to_string()
}

impl Masque {
    /// Alias des objets BLE d'après les points du registre (nom de l'appareil avant « · »).
    pub fn depuis_registre(points: &[Value]) -> Masque {
        let mut noms: BTreeMap<String, String> = BTreeMap::new();
        for p in points {
            let (Some(objet), Some(nom)) = (p["objet"].as_str(), p["nom"].as_str()) else { continue };
            if let Some(c) = HEX12.captures(objet) {
                noms.entry(c[1].to_string()).or_insert_with(|| nom.split(" · ").next().unwrap_or("").to_string());
            }
        }
        let mut pris: Vec<String> = Vec::new();
        let mut paires = Vec::new();
        for (n, (hex, nom)) in noms.into_iter().enumerate() {
            let base = match slug(&nom) {
                s if s.is_empty() || s.contains(&hex.to_lowercase()) => format!("capteur-{}", n + 1),
                s => s,
            };
            let mut alias = base.clone();
            let mut k = 2;
            while pris.contains(&alias) {
                alias = format!("{base}-{k}");
                k += 1;
            }
            pris.push(alias.clone());
            paires.push((hex, alias));
        }
        Masque { paires }
    }

    /// Texte envoyé au modèle : alias BLE, puis motifs masqués.
    pub fn appliquer(&self, texte: &str) -> String {
        let mut t = texte.to_string();
        for (hex, alias) in &self.paires {
            t = t.replace(&format!("ble:{hex}"), &format!("ble:{alias}"));
            // Le même identifiant sans préfixe (sujets MQTT des passerelles BLE).
            t = t.replace(hex.as_str(), alias);
        }
        for (motif, remplacement) in MOTIFS.iter() {
            t = motif.replace_all(&t, *remplacement).into_owned();
        }
        t
    }

    /// Identifiant réel d'un point ou d'un objet donné avec un alias (`ble:<alias>[/clé]`).
    pub fn reel(&self, id: &str) -> String {
        let Some(reste) = id.strip_prefix("ble:") else { return id.to_string() };
        let (objet, cle) = reste.split_once('/').map_or((reste, None), |(o, c)| (o, Some(c)));
        let objet = self.paires.iter().find(|(_, a)| a == objet).map_or(objet, |(h, _)| h.as_str());
        match cle {
            Some(c) => format!("ble:{objet}/{c}"),
            None => format!("ble:{objet}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn alias_et_motifs() {
        let points = vec![
            json!({"objet": "ble:a1b2c3d4e5f6", "nom": "Porte du garage · Température"}),
            json!({"objet": "ble:a1b2c3d4e5f6", "nom": "Porte du garage · Pile"}),
            json!({"objet": "ble:0011223344aa", "nom": "Porte du garage · Pile"}),
            json!({"objet": "ble:ffeeddccbbaa", "nom": "ble:ffeeddccbbaa · Pile"}),
            json!({"objet": "matter:2", "nom": "Lampe · Marche"}),
        ];
        let m = Masque::depuis_registre(&points);
        let t = m.appliquer(r#"{"id":"ble:a1b2c3d4e5f6/temperature","sujet":"santuario/ble/a1b2c3d4e5f6/state"}"#);
        // Alias dans l'ordre des identifiants : stables d'un démarrage à l'autre.
        assert_eq!(t, r#"{"id":"ble:porte-du-garage-2/temperature","sujet":"santuario/ble/porte-du-garage-2/state"}"#);
        assert_eq!(m.appliquer("ble:0011223344aa"), "ble:porte-du-garage");
        // Nom qui reprend l'identifiant : alias neutre.
        assert_eq!(m.appliquer("ble:ffeeddccbbaa/pile"), "ble:capteur-3/pile");
        assert_eq!(m.reel("ble:porte-du-garage-2/temperature"), "ble:a1b2c3d4e5f6/temperature");
        assert_eq!(m.reel("ble:porte-du-garage"), "ble:0011223344aa");
        assert_eq!(m.reel("matter:2/on"), "matter:2/on");
        // Motifs, même sans registre.
        let vide = Masque::default();
        assert_eq!(vide.appliquer("santuario/tasmota/tongou_ABC123/power"), "santuario/tasmota/tongou_<masqué>/power");
        assert_eq!(vide.appliquer("mac 02:00:00:00:00:01 ok"), "mac <mac> ok");
        assert_eq!(vide.appliquer("N/0123456789ab/battery/274/Soc"), "N/<portail>/battery/274/Soc");
        assert_eq!(vide.appliquer("shellypro2pm-0123456789ab/status"), "shellypro2pm-<masqué>/status");
        assert_eq!(vide.appliquer("ble:0123456789ab"), "ble:<masqué>");
        assert_eq!(
            vide.appliquer("page /dashboard/toshiba, 192.168.200.17, Firefox (Windows)"),
            "page /dashboard/toshiba, <adresse locale>, Firefox (Windows)"
        );
        assert_eq!(vide.appliquer("10.0.0.7 et 172.20.1.2"), "<adresse locale> et <adresse locale>");
        assert_eq!(vide.appliquer("version 1.10.2.3"), "version 1.10.2.3");
        // Identifiants de blocs (UUID) intacts.
        assert_eq!(vide.appliquer("cc320000-0000-4000-8000-000000000003"), "cc320000-0000-4000-8000-000000000003");
    }
}
