//! Les deux radars vus de la même façon : positions dans la pièce, réglages décrits, zones.
//!
//! Repère de la pièce, vue de dessus : `u` vers la droite, `v` vers le bas, depuis le coin en haut à gauche ; `h` au-dessus
//! du sol. Axes du protocole vérifiés sur place : X vers la droite, Y vers le bas, Z = distance sous un radar au plafond.
//! Au mur, le radar est au milieu du bas du plan : Y longe le mur, Z s'en éloigne, X descend.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modele {
    /// HLK-LD6001A : une zone surveillée.
    A,
    /// HLK-LD6001B : six zones ignorées.
    B,
}

/// Une cible un peu au-delà du mur est encore dans la pièce : le radar est précis à 30 cm près.
const MARGE_M: f64 = 0.3;
pub const COTE_MAX_M: f64 = 5.0;
pub const HAUTEUR_MAX_M: f64 = 3.0;

/// Un réglage du radar. `lu` : son nom dans la réponse de la carte ; `ecrit` : dans le formulaire ; `par` : unités de la carte
/// dans une unité affichée.
struct Def {
    ecrit: &'static str,
    lu: &'static str,
    nom: &'static str,
    aide: &'static str,
    unite: Option<&'static str>,
    par: f64,
    min: f64,
    max: f64,
    pas: f64,
    avance: bool,
}

const A: &[Def] = &[
    Def { ecrit: "range_cm", lu: "rangeCm", nom: "Portée", aide: "Distance au-delà de laquelle le radar ne regarde plus.", unite: Some("m"), par: 100.0, min: 0.5, max: 5.0, pas: 0.1, avance: false },
    Def { ecrit: "sens_far", lu: "sensFar", nom: "Seuil au loin", aide: "Plus il est haut, moins le radar est sensible loin de lui. 4 à la livraison.", unite: None, par: 1.0, min: 1.0, max: 9.0, pas: 1.0, avance: false },
    Def { ecrit: "sens_near", lu: "sensNear", nom: "Seuil de près", aide: "Même réglage, près du radar. 5 à la livraison ; le fabricant ne le décrit pas.", unite: None, par: 1.0, min: 1.0, max: 9.0, pas: 1.0, avance: false },
    Def { ecrit: "height_cm", lu: "heightCm", nom: "Hauteur de pose", aide: "Du sol au radar, posé au plafond.", unite: Some("m"), par: 100.0, min: 2.5, max: 3.2, pas: 0.05, avance: false },
    Def { ecrit: "hrange_cm", lu: "hrangeCm", nom: "Hauteur balayée", aide: "Absent des documents du fabricant. 2 m à la livraison.", unite: Some("m"), par: 100.0, min: 0.5, max: 5.0, pas: 0.1, avance: true },
    Def { ecrit: "heartbeat_s", lu: "heartbeatS", nom: "Signe de vie", aide: "Délai entre deux messages d’état du radar.", unite: Some("s"), par: 1.0, min: 10.0, max: 999.0, pas: 1.0, avance: true },
];
const B: &[Def] = &[
    Def { ecrit: "range_cm", lu: "rangeCm", nom: "Portée", aide: "Distance au-delà de laquelle le radar ne regarde plus.", unite: Some("m"), par: 100.0, min: 0.5, max: 10.0, pas: 0.1, avance: false },
    Def { ecrit: "sensitivity", lu: "sensitivity", nom: "Sensibilité", aide: "2 à la livraison. Le fabricant ne dit pas dans quel sens elle varie, et les essais n’ont pas tranché.", unite: None, par: 1.0, min: 1.0, max: 19.0, pas: 1.0, avance: false },
    Def { ecrit: "scan_ms", lu: "scanMs", nom: "Intervalle de mesure", aide: "100 ms : dix mesures par seconde.", unite: Some("ms"), par: 1.0, min: 100.0, max: 10_000.0, pas: 100.0, avance: true },
    Def { ecrit: "monitor_s", lu: "monitorS", nom: "Intervalle de comptage", aide: "Délai entre deux comptages du radar.", unite: Some("s"), par: 1.0, min: 1.0, max: 99.0, pas: 1.0, avance: true },
    Def { ecrit: "heartbeat_s", lu: "heartbeatS", nom: "Signe de vie", aide: "Délai entre deux messages d’état du radar.", unite: Some("s"), par: 1.0, min: 10.0, max: 999.0, pas: 1.0, avance: true },
];

/// Pièce telle que la carte la garde.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub largeur_m: f64,
    pub longueur_m: f64,
    pub hauteur_m: f64,
    /// Au mur : hauteur du radar, et sa distance du mur de gauche.
    pub radar_h_m: f64,
    pub decalage_m: f64,
    pub mur: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cible {
    pub id: i64,
    pub u: f64,
    pub v: f64,
    pub h: f64,
    /// Vitesse sur le plan, en m/s.
    pub vu: f64,
    pub vv: f64,
    /// Faux : derrière un mur ; montrée, jamais comptée.
    pub dedans: bool,
}

/// Rectangle dans le repère de la pièce.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub active: bool,
    pub u1: f64,
    pub v1: f64,
    pub u2: f64,
    pub v2: f64,
}

/// Un relevé de `/hlk_targets.json`.
#[derive(Debug, Clone, Default)]
pub struct Lecture {
    pub cibles: Vec<[f64; 6]>,
    pub ids: Vec<i64>,
    pub points: Vec<[f64; 4]>,
    pub trames: i64,
    pub uptime_s: i64,
    pub memoire_o: Option<i64>,
    pub rssi_dbm: Option<i64>,
    pub recuperations: Option<i64>,
}

fn arrondi(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

impl Modele {
    pub const TOUS: [Modele; 2] = [Modele::A, Modele::B];

    pub fn cle(self) -> &'static str {
        ["ld6001a", "ld6001b"][self as usize]
    }
    /// Comme sur l'étiquette du module.
    pub fn nom(self) -> &'static str {
        ["HLK-LD6001A", "HLK-LD6001B"][self as usize]
    }
    /// Début de l'identifiant d'un radar : « 6001a-01 ».
    pub fn prefixe(self) -> &'static str {
        ["6001a", "6001b"][self as usize]
    }
    pub fn depuis(cle: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|m| m.cle() == cle)
    }
    /// D'après la réponse de `/radar_settings` : chaque micrologiciel a ses propres noms de réglages.
    pub fn reconnaitre(reglages: &Value) -> Option<Self> {
        Self::TOUS.into_iter().find(|m| m.defs().iter().all(|d| reglages[d.lu].is_number()))
    }
    fn defs(self) -> &'static [Def] {
        [A, B][self as usize]
    }

    /// Réglages avec leurs bornes ; `relu` : ce que le radar dit appliquer, s'il l'a dit.
    pub fn decrire(self, r: &Value) -> Value {
        self.defs().iter().map(|d| {
            let lire = |v: &Value| v[d.lu].as_f64().map(|x| arrondi(x / d.par));
            json!({"cle": d.ecrit, "nom": d.nom, "aide": d.aide, "unite": d.unite, "min": d.min, "max": d.max, "pas": d.pas, "avance": d.avance, "valeur": lire(r), "relu": lire(&r["live"])})
        }).collect()
    }

    /// Formulaire pour la carte ; refuse une clé inconnue ou une valeur hors bornes, sans rien envoyer.
    pub fn formulaire(self, demande: &serde_json::Map<String, Value>) -> Result<Vec<(String, String)>, String> {
        demande.iter().map(|(cle, v)| {
            let d = self.defs().iter().find(|d| d.ecrit == cle).ok_or_else(|| format!("Réglage inconnu : {cle}."))?;
            let x = v.as_f64().filter(|x| (d.min..=d.max).contains(x)).ok_or_else(|| format!("{} : entre {} et {}.", d.nom, d.min, d.max))?;
            Ok((d.ecrit.to_string(), ((x * d.par).round() as i64).to_string()))
        }).collect()
    }

    /// Ce que la carte a gardé est-il ce qu'on lui a demandé ? Elle ignore en silence une valeur qui ne lui plaît pas.
    pub fn accepte(self, envoye: &[(String, String)], reponse: &Value) -> bool {
        envoye.iter().all(|(k, v)| self.defs().iter().find(|d| d.ecrit == k).is_none_or(|d| reponse[d.lu].as_i64().is_some_and(|x| x.to_string() == *v)))
    }

    pub fn portee_m(self, r: &Value) -> Option<f64> {
        r["rangeCm"].as_f64().map(|x| x / 100.0)
    }
    pub fn version(self, r: &Value) -> Option<String> {
        r["live"]["version"].as_str().filter(|v| !v.is_empty()).map(|v| v.chars().take(40).collect())
    }

    /// Zones, pour une pose au plafond : au mur, leur sens n'est pas établi.
    pub fn zones(self, r: &Value, p: &Piece) -> Vec<Zone> {
        if p.mur {
            return vec![];
        }
        let (du, dv) = (p.largeur_m / 2.0, p.longueur_m / 2.0);
        let zone = |active: bool, l: [f64; 4]| Zone { active, u1: arrondi(l[0].min(l[2]) + du), v1: arrondi(l[1].min(l[3]) + dv), u2: arrondi(l[0].max(l[2]) + du), v2: arrondi(l[1].max(l[3]) + dv) };
        match self {
            Modele::A => {
                let z = &r["zone"];
                let m = |k: &str| z[k].as_f64().unwrap_or(0.0) / 100.0;
                vec![zone(z["enabled"] == true, [m("xNeg"), m("yNeg"), m("xPos"), m("yPos")])]
            }
            Modele::B => r["zones"].as_array().into_iter().flatten().map(|z| {
                let m = |k: &str| z[k].as_f64().unwrap_or(0.0);
                zone(z["enabled"] == true, [m("x1"), m("y1"), m("x2"), m("y2")])
            }).collect(),
        }
    }
    /// « surveillee » : tout le reste est ignoré ; « ignoree » : seul le rectangle l'est.
    pub fn genre_zone(self) -> &'static str {
        ["surveillee", "ignoree"][self as usize]
    }

    /// Formulaires pour poser ces zones : un par envoi, car la carte 6001B lit 255 octets au plus.
    pub fn formulaires_zones(self, zones: &[Zone], actuelles: &[Zone], p: &Piece) -> Result<Vec<Vec<(String, String)>>, String> {
        if p.mur {
            return Err("Les zones ne se règlent que pour un radar au plafond.".into());
        }
        if zones.len() != actuelles.len() {
            return Err(format!("{} zone(s) attendue(s).", actuelles.len()));
        }
        let (du, dv) = (p.largeur_m / 2.0, p.longueur_m / 2.0);
        let bouts = |z: &Zone| [z.u1.min(z.u2) - du, z.v1.min(z.v2) - dv, z.u1.max(z.u2) - du, z.v1.max(z.v2) - dv];
        let oui = |a: bool| if a { "1" } else { "0" }.to_string();
        let mut l = Vec::new();
        for (i, (z, avant)) in zones.iter().zip(actuelles).enumerate() {
            if z == avant {
                continue;
            }
            let b = bouts(z);
            if b.iter().any(|x| !x.is_finite() || x.abs() > COTE_MAX_M) || z.active && (b[2] - b[0] < 0.2 || b[3] - b[1] < 0.2) {
                return Err("Une zone fait au moins 20 cm de côté, à 5 m du radar au plus.".into());
            }
            l.push(match self {
                Modele::A => {
                    if z.active && (b[0] > -0.2 || b[1] > -0.2 || b[2] < 0.2 || b[3] < 0.2) {
                        return Err("La zone surveillée doit entourer le radar, à 20 cm au moins de chaque côté.".into());
                    }
                    let cm = |x: f64| ((x * 100.0).round() as i64).to_string();
                    let mut f = vec![("zone_en".to_string(), oui(z.active))];
                    if z.active {
                        f.extend(["zone_x_neg", "zone_y_neg", "zone_x_pos", "zone_y_pos"].iter().zip(b).map(|(k, x)| (k.to_string(), cm(x))));
                    }
                    f
                }
                Modele::B => {
                    let mut f = vec![(format!("z{i}_en"), oui(z.active))];
                    f.extend(["x1", "y1", "x2", "y2"].iter().zip(b).map(|(k, x)| (format!("z{i}_{k}"), format!("{x:.2}"))));
                    f
                }
            });
        }
        Ok(l)
    }

    /// Relevé d'une carte. La 6001B donne deux listes : la seconde, plus fine, a des identifiants et des vitesses.
    pub fn lire(self, j: &Value) -> Option<Lecture> {
        let trames = j["frameCount"].as_i64()?;
        let suivies = j["debug2Targets"].as_array().filter(|l| self == Modele::B && !l.is_empty()).or_else(|| j["targets"].as_array())?;
        let nombre = |v: &Value, k: &str| v[k].as_f64().filter(|x| x.is_finite());
        let (mut cibles, mut ids) = (vec![], vec![]);
        for (i, c) in suivies.iter().enumerate().take(32) {
            let (Some(x), Some(y), Some(z)) = (nombre(c, "x"), nombre(c, "y"), nombre(c, "z")) else { continue };
            let v = |k| nombre(c, k).unwrap_or(0.0);
            cibles.push([x, y, z, v("vx"), v("vy"), v("vz")]);
            ids.push(c["id"].as_i64().unwrap_or(i as i64));
        }
        let points = j["points"].as_array().into_iter().flatten().take(200).filter_map(|p| Some([nombre(p, "x")?, nombre(p, "y")?, nombre(p, "z")?, nombre(p, "d").unwrap_or(0.0)])).collect();
        Some(Lecture { cibles, ids, points, trames, uptime_s: j["uptimeS"].as_i64().unwrap_or(0), memoire_o: j["freeHeap"].as_i64(), rssi_dbm: j["rssi"].as_i64().filter(|x| *x < 0), recuperations: j["recoveryCount"].as_i64() })
    }
}

impl Piece {
    pub fn depuis(j: &Value) -> Option<Self> {
        let m = |k: &str| j[k].as_f64().map(arrondi);
        let (largeur_m, longueur_m, hauteur_m) = (m("width")?, m("length")?, m("height")?);
        (largeur_m > 0.0 && longueur_m > 0.0 && hauteur_m > 0.0).then_some(())?;
        Some(Self { largeur_m, longueur_m, hauteur_m, radar_h_m: m("radarHeight").unwrap_or(1.5), decalage_m: m("wallOffsetM").unwrap_or(largeur_m / 2.0), mur: j["mount"].as_i64() == Some(1) })
    }

    pub fn controler(&self) -> Result<(), String> {
        let cote = |x: f64| (1.0..=COTE_MAX_M).contains(&x);
        if !cote(self.largeur_m) || !cote(self.longueur_m) {
            return Err("Largeur et longueur : de 1 à 5 m, la limite de la carte.".into());
        }
        if !(2.0..=HAUTEUR_MAX_M).contains(&self.hauteur_m) {
            return Err("Hauteur de la pièce : de 2 à 3 m, la limite de la carte.".into());
        }
        if self.mur && (!(0.3..=self.hauteur_m).contains(&self.radar_h_m) || !(0.0..=self.largeur_m).contains(&self.decalage_m)) {
            return Err("Le radar doit être sur le mur : revoyez sa hauteur et sa distance du mur de gauche.".into());
        }
        Ok(())
    }

    pub fn formulaire(&self) -> Vec<(String, String)> {
        let f = |k: &str, x: f64| (k.to_string(), format!("{x:.2}"));
        vec![f("width", self.largeur_m), f("length", self.longueur_m), f("height", self.hauteur_m), f("radar_height", self.radar_h_m), f("wall_offset_m", self.decalage_m), ("mount".into(), u8::from(self.mur).to_string())]
    }

    /// Point ou vecteur du radar dans les axes de la pièce.
    fn tourner(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        if self.mur { [y, -z, -x] } else { [x, y, -z] }
    }
    pub fn radar(&self) -> [f64; 3] {
        if self.mur { [self.decalage_m, self.longueur_m, self.radar_h_m] } else { [self.largeur_m / 2.0, self.longueur_m / 2.0, self.hauteur_m] }
    }
    fn placer(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let (r, d) = (self.radar(), self.tourner(x, y, z));
        [0, 1, 2].map(|i| arrondi(r[i] + d[i]))
    }
    fn dedans(&self, u: f64, v: f64) -> bool {
        (-MARGE_M..=self.largeur_m + MARGE_M).contains(&u) && (-MARGE_M..=self.longueur_m + MARGE_M).contains(&v)
    }

    pub fn cibles(&self, l: &Lecture) -> Vec<Cible> {
        l.cibles.iter().zip(&l.ids).map(|(c, id)| {
            let [u, v, h] = self.placer(c[0], c[1], c[2]);
            let [vu, vv, _] = self.tourner(c[3], c[4], c[5]).map(arrondi);
            Cible { id: *id, u, v, h, vu, vv, dedans: self.dedans(u, v) }
        }).collect()
    }
    /// Nuage de points : place, et valeur Doppler brute.
    pub fn points(&self, l: &Lecture) -> Vec<[f64; 4]> {
        l.points.iter().map(|p| { let [u, v, h] = self.placer(p[0], p[1], p[2]); [u, v, h, arrondi(p[3])] }).collect()
    }
}

#[cfg(test)]
pub mod essai {
    use super::*;

    /// Réponses réelles des deux cartes, sans le nom du réseau.
    pub fn reponse(m: Modele, quoi: &str) -> Value {
        let t = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("essais/{}-{quoi}.json", m.cle()))).unwrap();
        serde_json::from_slice(&t).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::essai::reponse;
    use super::*;

    fn piece(mur: bool) -> Piece {
        Piece { largeur_m: 4.0, longueur_m: 3.0, hauteur_m: 2.5, radar_h_m: 1.5, decalage_m: 1.0, mur }
    }

    #[test]
    fn les_deux_modeles_se_reconnaissent() {
        for m in Modele::TOUS {
            let r = reponse(m, "reglages");
            assert_eq!(Modele::reconnaitre(&r), Some(m));
            assert_eq!((m.portee_m(&r), Modele::depuis(m.cle())), (Some(4.0), Some(m)));
            assert!(m.version(&r).is_some());
            let d = m.decrire(&r);
            assert!(d.as_array().unwrap().iter().all(|x| x["valeur"].is_number() && x["valeur"] == x["relu"]), "{d}");
        }
        for r in [json!({}), json!({"sensitivity": 3}), json!({"erreur": "x"})] {
            assert_eq!(Modele::reconnaitre(&r), None);
        }
    }

    #[test]
    fn positions_reelles_dans_la_piece() {
        let p = Piece::depuis(&reponse(Modele::A, "piece")).unwrap();
        assert_eq!((p.largeur_m, p.hauteur_m, p.mur, p.radar()), (4.0, 2.5, false, [2.0, 2.0, 2.5]));
        let c = p.cibles(&Modele::A.lire(&reponse(Modele::A, "cibles")).unwrap());
        assert_eq!(c, [Cible { id: 3, u: 0.1, v: 2.13, h: 0.97, vu: 0.0, vv: 0.0, dedans: true }]);
        let l = Modele::B.lire(&reponse(Modele::B, "cibles")).unwrap();
        assert_eq!((l.ids.as_slice(), l.points.len(), p.cibles(&l)[1].v), ([1, 6].as_slice(), 1, 3.04), "liste fine de la 6001B");
        // Sans la liste fine, l'autre ; une réponse sans compteur de trames n'est pas un radar.
        let mut j = reponse(Modele::B, "cibles");
        j["debug2Targets"] = json!([]);
        assert_eq!(Modele::B.lire(&j).unwrap().ids, [0, 1]);
        assert!(Modele::A.lire(&json!({"targets": []})).is_none());
    }

    #[test]
    fn plafond_et_mur() {
        let l = Lecture { cibles: vec![[1.0, 0.5, 1.4, 0.3, 0.2, 0.0], [2.6, 0.0, 1.0, 0.0, 0.0, 0.0]], ids: vec![1, 2], ..Lecture::default() };
        let c = piece(false).cibles(&l);
        assert_eq!((c[0].u, c[0].v, c[0].h, c[0].vu, c[0].vv), (3.0, 2.0, 1.1, 0.3, 0.2));
        assert!(c[0].dedans && !c[1].dedans, "60 cm derrière le mur");
        // Au mur, à 1 m du coin : Y longe le mur, Z s'en éloigne, X descend.
        let c = piece(true).cibles(&l);
        assert_eq!((c[0].u, c[0].v, c[0].h, piece(true).radar()), (1.5, 1.6, 0.5, [1.0, 3.0, 1.5]));
    }

    #[test]
    fn reglages_controles_avant_l_envoi() {
        let m = |j: Value| j.as_object().unwrap().clone();
        assert_eq!(Modele::A.formulaire(&m(json!({"range_cm": 3.5}))).unwrap(), [("range_cm".to_string(), "350".to_string())]);
        assert!(Modele::A.formulaire(&m(json!({"range_cm": 8}))).unwrap_err().contains("Portée"));
        assert!(Modele::A.formulaire(&m(json!({"sensitivity": 3}))).unwrap_err().contains("inconnu"), "réglage de l'autre modèle");
        let f = Modele::B.formulaire(&m(json!({"heartbeat_s": 60}))).unwrap();
        assert!(Modele::B.accepte(&f, &reponse(Modele::B, "reglages")));
        assert!(!Modele::B.accepte(&[("heartbeat_s".into(), "61".into())], &reponse(Modele::B, "reglages")));
    }

    #[test]
    fn zones_aller_et_retour() {
        let p = Piece::depuis(&reponse(Modele::A, "piece")).unwrap();
        let (a, b) = (Modele::A.zones(&reponse(Modele::A, "reglages"), &p), Modele::B.zones(&reponse(Modele::B, "reglages"), &p));
        assert_eq!((a.len(), b.len(), a[0]), (1, 6, Zone { active: false, u1: -1.0, v1: -1.0, u2: 5.0, v2: 5.0 }));
        let z = |u1, v1, u2, v2| Zone { active: true, u1, v1, u2, v2 };
        let f = Modele::A.formulaires_zones(&[z(0.5, 0.0, 4.0, 3.5)], &a, &p).unwrap();
        assert_eq!(f[0].iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["1", "-150", "-200", "200", "150"]);
        assert!(Modele::A.formulaires_zones(&[z(2.5, 0.0, 4.0, 3.5)], &a, &p).unwrap_err().contains("entourer"));
        let mut n = b.clone();
        n[2] = z(3.0, 0.0, 4.0, 1.0);
        let f = Modele::B.formulaires_zones(&n, &b, &p).unwrap();
        assert_eq!(f.len(), 1, "seule la zone changée part");
        assert_eq!(f[0].iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&"), "z2_en=1&z2_x1=1.00&z2_y1=-2.00&z2_x2=2.00&z2_y2=-1.00");
        assert!(Modele::B.formulaires_zones(&n[..2], &b, &p).is_err());
        assert!(Modele::B.zones(&reponse(Modele::B, "reglages"), &piece(true)).is_empty());
    }

    #[test]
    fn piece_controlee() {
        assert!(piece(false).controler().is_ok() && piece(true).controler().is_ok());
        assert!(Piece { largeur_m: 5.5, ..piece(false) }.controler().is_err());
        assert!(Piece { decalage_m: 4.5, ..piece(true) }.controler().is_err());
        assert_eq!(piece(true).formulaire().last().unwrap().1, "1");
    }
}
