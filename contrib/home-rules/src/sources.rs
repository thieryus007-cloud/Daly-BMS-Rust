//! Objets en lecture seule tirés de sujets MQTT hors passerelles (énergie Victron, chauffe-eau,
//! irradiance, climatiseurs Toshiba…), décrits dans la configuration (`[[objets_mqtt]]`), et
//! l'objet agrégé des chargeurs solaires (`[mppt]`, « MPPT global »). Aucun n'est commandable :
//! le garde-fou n'accepte que la famille Matter.

use std::collections::{BTreeMap, HashMap, VecDeque};

use serde_json::{json, Map, Value};

use crate::config::{Config, Mppt, ObjetMqtt};
use crate::objets::Objet;

/// Champs lus pour chaque chargeur solaire (`N/<portail>/solarcharger/<instance>/<champ>`).
pub const CHAMPS_MPPT: &[&str] = &["Yield/Power", "State", "MppOperationMode", "History/Daily/0/Yield"];

/// `MppOperationMode` 1 : production limitée (tension ou courant). États « batterie pleine »
/// (absorption, float, storage) et 252 (piloté par le DVCC), comme `energy-manager`.
const MPP_LIMITE: i64 = 1;
const MPP_SUIVI: i64 = 2;
const ETATS_PLEINS: [i64; 3] = [4, 5, 6];
const ETAT_DVCC: i64 = 252;

/// Un sujet correspond-il au motif (`+` = un niveau, `#` = tout le reste) ?
pub fn correspond(motif: &str, sujet: &str) -> bool {
    let mut m = motif.split('/');
    let mut s = sujet.split('/');
    loop {
        match (m.next(), s.next()) {
            (Some("#"), _) => return true,
            (None, None) => return true,
            (Some("+"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            _ => return false,
        }
    }
}

/// Charge d'un message : JSON (`{"value": x}` de Venus ramené à `x`), sinon le texte.
pub fn lire_charge(charge: &[u8]) -> Value {
    let t = String::from_utf8_lossy(charge);
    let t = t.trim();
    if t.is_empty() {
        return Value::Null;
    }
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Object(o)) if o.len() == 1 && o.contains_key("value") => o.get("value").cloned().unwrap_or(Value::Null),
        Ok(v) => v,
        Err(_) => Value::String(t.to_string()),
    }
}

fn vrai(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => matches!(s.to_ascii_lowercase().as_str(), "online" | "on" | "true" | "1"),
        _ => false,
    }
}

fn arrondi(x: f64, decimales: i32) -> Value {
    let p = 10f64.powi(decimales);
    json!((x * p).round() / p)
}

/// Échantillons d'une valeur numérique, pour des moyennes glissantes pondérées par le temps
/// (chaque valeur vaut jusqu'à la suivante, la dernière jusqu'à maintenant). Une valeur absente
/// marque une coupure (service arrêté) : l'intervalle qui la suit ne compte pas.
#[derive(Debug, Default)]
struct Serie {
    points: VecDeque<(i64, Option<f64>)>,
}

impl Serie {
    fn ajouter(&mut self, t_ms: i64, v: f64, garder_ms: i64) {
        self.points.push_back((t_ms, Some(v)));
        self.elaguer(t_ms, garder_ms);
    }

    /// Garder un point antérieur au début de la plus longue fenêtre : il couvre son début.
    fn elaguer(&mut self, t_ms: i64, garder_ms: i64) {
        while self.points.len() >= 2 && self.points[1].0 <= t_ms - garder_ms {
            self.points.pop_front();
        }
    }

    /// Moyenne sur `fenetre_ms` jusqu'à `maintenant` ; `None` si moins de 90 % est couvert.
    fn moyenne(&self, maintenant: i64, fenetre_ms: i64) -> Option<f64> {
        let debut = maintenant - fenetre_ms;
        let (mut somme, mut couvert) = (0.0, 0i64);
        for (i, (t, v)) in self.points.iter().enumerate() {
            let Some(v) = v else { continue };
            let fin = self.points.get(i + 1).map_or(maintenant, |p| p.0).min(maintenant);
            let a = (*t).max(debut);
            if fin > a {
                somme += v * (fin - a) as f64;
                couvert += fin - a;
            }
        }
        (couvert > 0 && couvert * 10 >= fenetre_ms * 9).then(|| somme / couvert as f64)
    }

    fn instantane(&self) -> Value {
        Value::Array(self.points.iter().map(|(t, v)| json!([t, v])).collect())
    }

    /// Reprend les points d'un instantané pris à `arret_ms` ; l'intervalle depuis l'arrêt est
    /// une coupure. Rend vrai si au moins un point a été repris.
    fn reprendre(&mut self, v: &Value, arret_ms: i64, maintenant: i64, garder_ms: i64) -> bool {
        let mut points: VecDeque<(i64, Option<f64>)> = VecDeque::new();
        for p in v.as_array().into_iter().flatten() {
            let (Some(t), x) = (p.get(0).and_then(Value::as_i64), p.get(1).and_then(Value::as_f64)) else { return false };
            if t > arret_ms || points.back().is_some_and(|b| b.0 > t) {
                return false;
            }
            points.push_back((t, x));
        }
        if points.iter().all(|p| p.1.is_none()) {
            return false;
        }
        points.push_back((arret_ms, None));
        self.points = points;
        self.elaguer(maintenant, garder_ms);
        true
    }
}

fn moyennes(series: &HashMap<String, Serie>, fenetres: &BTreeMap<String, Vec<u64>>, maintenant: i64, m: &mut Map<String, Value>) {
    for (cle, fs) in fenetres {
        for f in fs {
            let v = series
                .get(cle)
                .and_then(|s| s.moyenne(maintenant, i64::try_from(*f).unwrap_or(i64::MAX / 2) * 1000))
                .map_or(Value::Null, |x| arrondi(x, 1));
            m.insert(format!("{cle}_moy_{f}s"), v);
        }
    }
}

/// Moyennes glissantes d'un objet rejoué (rejeu d'un programme) : mêmes séries et même
/// calcul que le service, sur les valeurs rejouées.
#[derive(Debug, Default)]
pub struct MoyennesRejeu {
    fenetres: BTreeMap<String, Vec<u64>>,
    series: HashMap<String, Serie>,
}

impl MoyennesRejeu {
    pub fn new(fenetres: BTreeMap<String, Vec<u64>>) -> Self {
        Self { fenetres, series: HashMap::new() }
    }

    pub fn vide(&self) -> bool {
        self.fenetres.is_empty()
    }

    /// Nouvelle valeur de `cle` (ignorée si la clé n'a pas de moyenne ou n'est pas un nombre).
    pub fn ajouter(&mut self, cle: &str, t_ms: i64, v: &Value) {
        let (Some(fs), Some(x)) = (self.fenetres.get(cle), v.as_f64()) else { return };
        let g = garder_ms(fs);
        self.series.entry(cle.to_string()).or_default().ajouter(t_ms, x, g);
    }

    /// Clés `<clé>_moy_<N>s` à l'instant `t_ms`.
    pub fn calculer(&self, t_ms: i64, m: &mut Map<String, Value>) {
        moyennes(&self.series, &self.fenetres, t_ms, m);
    }
}

fn garder_ms(fenetres: &[u64]) -> i64 {
    fenetres.iter().max().map_or(0, |s| i64::try_from(*s).unwrap_or(i64::MAX / 2) * 1000)
}

struct Lien {
    motif: String,
    pointeur: Option<String>,
    cle: String,
}

struct Simple {
    def: ObjetMqtt,
    liens: Vec<Lien>,
    valeurs: Map<String, Value>,
    disponible: Option<bool>,
    recu: bool,
    maj_s: i64,
    series: HashMap<String, Serie>,
}

impl Simple {
    fn new(def: ObjetMqtt) -> Self {
        let liens = def
            .valeurs
            .iter()
            .map(|(cle, s)| {
                let (motif, pointeur) = match s.split_once('#') {
                    Some((m, p)) => (m.to_string(), Some(p.to_string())),
                    None => (s.clone(), None),
                };
                Lien { motif, pointeur, cle: cle.clone() }
            })
            .collect();
        Self { def, liens, valeurs: Map::new(), disponible: None, recu: false, maj_s: 0, series: HashMap::new() }
    }

    /// Applique un message ; vrai si l'objet a changé.
    fn recu(&mut self, sujet: &str, v: &Value, t_ms: i64) -> bool {
        let mut change = false;
        if self.def.disponibilite.as_deref().is_some_and(|d| correspond(d, sujet)) {
            self.disponible = Some(vrai(v));
            change = true;
        }
        for l in self.liens.iter().filter(|l| correspond(&l.motif, sujet)) {
            let x = match &l.pointeur {
                Some(p) => v.pointer(p).cloned().unwrap_or(Value::Null),
                None => v.clone(),
            };
            if l.cle == "*" {
                if let Some(o) = x.as_object() {
                    for (k, y) in o {
                        self.valeurs.insert(k.clone(), y.clone());
                    }
                }
            } else {
                if let (Some(f), Some(n)) = (self.def.moyennes.get(&l.cle), x.as_f64()) {
                    let g = garder_ms(f);
                    self.series.entry(l.cle.clone()).or_default().ajouter(t_ms, n, g);
                }
                self.valeurs.insert(l.cle.clone(), x);
            }
            self.recu = true;
            change = true;
        }
        if change {
            self.maj_s = t_ms / 1000;
        }
        change
    }

    fn objet(&self, t_ms: i64) -> Objet {
        let mut valeurs = self.valeurs.clone();
        moyennes(&self.series, &self.def.moyennes, t_ms, &mut valeurs);
        Objet {
            id: self.def.id.clone(),
            nom: self.def.nom.clone(),
            genre: self.def.genre.clone(),
            genres: vec![self.def.genre.clone()],
            source: "mqtt",
            disponible: self.disponible.unwrap_or(self.recu),
            valeurs,
            maj_s: self.maj_s,
            vendor_id: None,
            product_id: None,
            autorise: None,
        }
    }
}

#[derive(Debug, Default)]
struct Chargeur {
    pv_w: Option<f64>,
    etat: Option<i64>,
    mode_mpp: Option<i64>,
    rendement_kwh: Option<f64>,
    maj_ms: i64,
}

struct Mppts {
    def: Mppt,
    chargeurs: BTreeMap<u32, Chargeur>,
    serie: Serie,
    maj_s: i64,
}

impl Mppts {
    fn recu(&mut self, sujet: &str, v: &Value, t_ms: i64) -> bool {
        let p: Vec<&str> = sujet.splitn(5, '/').collect();
        let [_, _, "solarcharger", inst, champ] = p.as_slice() else { return false };
        let Ok(inst) = inst.parse::<u32>() else { return false };
        if !self.def.instances.is_empty() && !self.def.instances.contains(&inst) {
            return false;
        }
        let c = self.chargeurs.entry(inst).or_default();
        match *champ {
            "Yield/Power" => c.pv_w = v.as_f64(),
            "State" => c.etat = v.as_i64(),
            "MppOperationMode" => c.mode_mpp = v.as_i64(),
            "History/Daily/0/Yield" => c.rendement_kwh = v.as_f64(),
            _ => return false,
        }
        c.maj_ms = t_ms;
        self.maj_s = t_ms / 1000;
        if *champ == "Yield/Power" {
            let total: f64 = self.chargeurs.values().filter_map(|c| c.pv_w).sum();
            self.serie.ajouter(t_ms, total, garder_ms(&self.def.moyennes));
        }
        true
    }

    fn objet(&self, t_ms: i64) -> Objet {
        let frais = |c: &Chargeur| t_ms - c.maj_ms <= self.def.frais_s * 1000;
        let compter = |f: &dyn Fn(&Chargeur) -> bool| self.chargeurs.values().filter(|c| frais(c) && f(c)).count();
        let pv: f64 = self.chargeurs.values().filter_map(|c| c.pv_w).sum();
        let rendement: f64 = self.chargeurs.values().filter_map(|c| c.rendement_kwh).sum();
        let nb_frais = compter(&|_| true);
        let mut valeurs = Map::new();
        valeurs.insert("pv_w".into(), arrondi(pv, 1));
        valeurs.insert("rendement_jour_kwh".into(), arrondi(rendement, 2));
        valeurs.insert("nb".into(), json!(self.chargeurs.len()));
        valeurs.insert("nb_frais".into(), json!(nb_frais));
        valeurs.insert(
            "bridees".into(),
            json!(compter(&|c| c.mode_mpp == Some(MPP_LIMITE) && c.etat.is_some_and(|e| ETATS_PLEINS.contains(&e) || e == ETAT_DVCC))),
        );
        valeurs.insert("suivi_mpp".into(), json!(compter(&|c| c.mode_mpp == Some(MPP_SUIVI))));
        valeurs.insert("pleins".into(), json!(compter(&|c| c.etat.is_some_and(|e| ETATS_PLEINS.contains(&e)))));
        valeurs.insert(
            "chargeurs".into(),
            Value::Array(
                self.chargeurs
                    .iter()
                    .map(|(i, c)| {
                        json!({
                            "instance": i, "pv_w": c.pv_w, "etat": c.etat, "mode_mpp": c.mode_mpp,
                            "rendement_jour_kwh": c.rendement_kwh, "age_s": (t_ms - c.maj_ms).max(0) / 1000,
                        })
                    })
                    .collect(),
            ),
        );
        for f in &self.def.moyennes {
            let v = self
                .serie
                .moyenne(t_ms, i64::try_from(*f).unwrap_or(i64::MAX / 2) * 1000)
                .map_or(Value::Null, |x| arrondi(x, 1));
            valeurs.insert(format!("pv_w_moy_{f}s"), v);
        }
        Objet {
            id: self.def.id.clone(),
            nom: self.def.nom.clone(),
            genre: "solaire".into(),
            genres: vec!["solaire".into()],
            source: "mqtt",
            disponible: nb_frais > 0,
            valeurs,
            maj_s: self.maj_s,
            vendor_id: None,
            product_id: None,
            autorise: None,
        }
    }
}

/// Les objets MQTT de la configuration et leur état.
pub struct Sources {
    simples: Vec<Simple>,
    mppt: Option<Mppts>,
}

impl Sources {
    pub fn new(config: &Config) -> Self {
        Self {
            simples: config.objets_mqtt.iter().cloned().map(Simple::new).collect(),
            mppt: config.mppt.clone().map(|def| Mppts { def, chargeurs: BTreeMap::new(), serie: Serie::default(), maj_s: 0 }),
        }
    }

    /// Fenêtres des moyennes glissantes d'un objet (clé → secondes), vide s'il n'en a pas.
    pub fn fenetres(&self, id: &str) -> BTreeMap<String, Vec<u64>> {
        if let Some(s) = self.simples.iter().find(|s| s.def.id == id) {
            return s.def.moyennes.clone();
        }
        match &self.mppt {
            Some(m) if m.def.id == id && !m.def.moyennes.is_empty() => BTreeMap::from([("pv_w".to_string(), m.def.moyennes.clone())]),
            _ => BTreeMap::new(),
        }
    }

    /// Applique un message ; rend les objets modifiés (à ranger dans le catalogue).
    pub fn recu(&mut self, sujet: &str, charge: &[u8], t_ms: i64) -> Vec<Objet> {
        let v = lire_charge(charge);
        let mut r = Vec::new();
        for s in &mut self.simples {
            if s.recu(sujet, &v, t_ms) {
                r.push(s.objet(t_ms));
            }
        }
        if let Some(m) = &mut self.mppt {
            if sujet.starts_with("N/") && m.recu(sujet, &v, t_ms) {
                r.push(m.objet(t_ms));
            }
        }
        r
    }

    /// Séries des moyennes glissantes, pour les reprendre au redémarrage.
    pub fn instantane(&self, t_ms: i64) -> Value {
        let mut objets = Map::new();
        for s in &self.simples {
            let series: Map<String, Value> = s.series.iter().map(|(k, x)| (k.clone(), x.instantane())).collect();
            if !series.is_empty() {
                objets.insert(s.def.id.clone(), Value::Object(series));
            }
        }
        json!({"arret_ms": t_ms, "objets": objets, "mppt": self.mppt.as_ref().map(|m| m.serie.instantane())})
    }

    /// Reprend un instantané pris il y a moins que la fenêtre de chaque série ; le temps
    /// d'arrêt ne compte pas dans les moyennes. Rend le nombre de séries reprises.
    pub fn reprendre(&mut self, v: &Value, maintenant: i64) -> usize {
        let Some(arret_ms) = v.get("arret_ms").and_then(Value::as_i64) else { return 0 };
        if arret_ms > maintenant {
            return 0;
        }
        let mut n = 0;
        for s in &mut self.simples {
            for (cle, fs) in &s.def.moyennes {
                let g = garder_ms(fs);
                let Some(x) = v.get("objets").and_then(|o| o.get(&s.def.id)).and_then(|o| o.get(cle)) else { continue };
                if maintenant - arret_ms < g && s.series.entry(cle.clone()).or_default().reprendre(x, arret_ms, maintenant, g) {
                    n += 1;
                }
            }
        }
        if let (Some(m), Some(x)) = (&mut self.mppt, v.get("mppt")) {
            let g = garder_ms(&m.def.moyennes);
            if maintenant - arret_ms < g && m.serie.reprendre(x, arret_ms, maintenant, g) {
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(t: &str) -> Config {
        toml::from_str(&format!("[donnees]\ndossier = \"/tmp\"\n{t}")).unwrap()
    }

    #[test]
    fn motifs() {
        assert!(correspond("N/+/battery/274/Soc", "N/abc/battery/274/Soc"));
        assert!(!correspond("N/+/battery/274/Soc", "N/abc/battery/274/Dc/0/Power"));
        assert!(correspond("santuario/toshiba/#", "santuario/toshiba/Shorai-31/state"));
        assert!(!correspond("a/b", "a/b/c"));
        assert_eq!(lire_charge(br#"{"value": 58.0}"#), json!(58.0));
        assert_eq!(lire_charge(b"online"), json!("online"));
        assert_eq!(lire_charge(b" 14.76 "), json!(14.76));
    }

    #[test]
    fn objet_simple_pointeur_fusion_disponibilite() {
        let c = config(
            r##"
[[objets_mqtt]]
id = "toshiba:Shorai-32"
nom = "Shorai-32"
genre = "climat"
disponibilite = "santuario/toshiba/Shorai-32/availability"
[objets_mqtt.valeurs]
"*" = "santuario/toshiba/Shorai-32/state"
regle = "santuario/toshiba_rules/status#/units/Shorai-32"
"##,
        );
        let mut s = Sources::new(&c);
        let o = s.recu("santuario/toshiba/Shorai-32/state", br#"{"power":true,"mode":"heat"}"#, 1_000_000);
        assert_eq!(o.len(), 1);
        assert_eq!((o[0].valeurs["power"].clone(), o[0].disponible), (json!(true), true));
        let o = s.recu("santuario/toshiba/Shorai-32/availability", b"offline", 1_001_000);
        assert!(!o[0].disponible);
        let o = s.recu("santuario/toshiba_rules/status", br#"{"units":{"Shorai-32":{"action":"on"},"Shorai-31":{"action":"off"}}}"#, 1_002_000);
        assert_eq!(o[0].valeurs["regle"], json!({"action": "on"}));
        assert!(s.recu("santuario/autre", b"1", 1_003_000).is_empty());
    }

    #[test]
    fn temperature_de_piece_lue_sur_un_capteur_matter() {
        let c = config(
            r##"
[[objets_mqtt]]
id = "toshiba:Shorai-32"
nom = "Shorai-32"
genre = "climat"
[objets_mqtt.valeurs]
"*" = "santuario/toshiba/Shorai-32/state"
temp_piece_c = "santuario/matter/node/30/state#/values/temperature_c"
"##,
        );
        let mut s = Sources::new(&c);
        let etat = br#"{"available":true,"kind":"climate","label":"Temperature-32","values":{"humidity_pct":73.6,"temperature_c":13.81}}"#;
        let o = s.recu("santuario/matter/node/30/state", etat, 1_000_000);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].valeurs["temp_piece_c"], json!(13.81));
        assert!(s.recu("santuario/matter/node/31/state", etat, 1_001_000).is_empty(), "autre capteur");
    }

    #[test]
    fn moyenne_ponderee_par_le_temps() {
        let c = config(
            r#"
[[objets_mqtt]]
id = "victron:smartshunt"
nom = "SmartShunt"
[objets_mqtt.valeurs]
power_w = "N/+/battery/274/Dc/0/Power"
[objets_mqtt.moyennes]
power_w = [60]
"#,
        );
        let mut s = Sources::new(&c);
        // −100 W pendant 30 s puis +100 W pendant 30 s : moyenne nulle sur la minute.
        let o = s.recu("N/p/battery/274/Dc/0/Power", br#"{"value": -100}"#, 0);
        assert_eq!(o[0].valeurs["power_w_moy_60s"], Value::Null, "fenêtre pas encore couverte");
        s.recu("N/p/battery/274/Dc/0/Power", br#"{"value": 100}"#, 30_000);
        let o = s.recu("N/p/battery/274/Dc/0/Power", br#"{"value": 100}"#, 60_000);
        assert_eq!(o[0].valeurs["power_w_moy_60s"], json!(0.0));
        let o = s.recu("N/p/battery/274/Dc/0/Power", br#"{"value": 100}"#, 90_000);
        assert_eq!(o[0].valeurs["power_w_moy_60s"], json!(100.0));
    }

    #[test]
    fn moyennes_reprises_apres_un_redemarrage() {
        let c = config(
            r#"
[[objets_mqtt]]
id = "victron:smartshunt"
nom = "SmartShunt"
[objets_mqtt.valeurs]
power_w = "N/+/battery/274/Dc/0/Power"
[objets_mqtt.moyennes]
power_w = [60, 300]

[mppt]
instances = [273]
moyennes = [300]
"#,
        );
        let mut s = Sources::new(&c);
        for t in (0..=300).step_by(10) {
            s.recu("N/p/battery/274/Dc/0/Power", br#"{"value": 100}"#, t * 1000);
            s.recu("N/p/solarcharger/273/Yield/Power", b"800", t * 1000);
        }
        let instantane = s.instantane(300_000);
        let v: Value = serde_json::from_str(&instantane.to_string()).unwrap();

        // Sans reprise, la fenêtre de 300 s n'est couverte qu'au bout de 270 s.
        let mut neuf = Sources::new(&c);
        let o = neuf.recu("N/p/battery/274/Dc/0/Power", br#"{"value": 100}"#, 310_000);
        assert_eq!(o[0].valeurs["power_w_moy_300s"], Value::Null);

        // Reprise après 10 s d'arrêt : 290 s couvertes sur 300 ; la minute (50 s sur 60) attend.
        let mut repris = Sources::new(&c);
        assert_eq!(repris.reprendre(&v, 310_000), 2);
        let o = repris.recu("N/p/battery/274/Dc/0/Power", br#"{"value": -200}"#, 310_000);
        assert_eq!(o[0].valeurs["power_w_moy_300s"], json!(100.0));
        assert_eq!(o[0].valeurs["power_w_moy_60s"], Value::Null, "l'arrêt ne compte pas dans la fenêtre");
        let o = repris.recu("N/p/battery/274/Dc/0/Power", br#"{"value": -200}"#, 370_000);
        assert_eq!(o[0].valeurs["power_w_moy_60s"], json!(-200.0));
        let o = repris.recu("N/p/solarcharger/273/Yield/Power", b"800", 311_000);
        assert_eq!(o[0].valeurs["pv_w_moy_300s"], json!(800.0));

        // Instantané plus vieux que la fenêtre, ou daté du futur : rien n'est repris.
        assert_eq!(Sources::new(&c).reprendre(&v, 600_000), 0);
        assert_eq!(Sources::new(&c).reprendre(&v, 299_000), 0);
        // Après 100 s d'arrêt, les séries reprennent encore (leur plus longue fenêtre : 300 s).
        assert_eq!(Sources::new(&c).reprendre(&v, 400_000), 2);
    }

    #[test]
    fn mppt_global() {
        let c = config("[mppt]\ninstances = [273, 288]\nfrais_s = 90\nmoyennes = [60]\n");
        let mut s = Sources::new(&c);
        for (sujet, v) in [
            ("N/p/solarcharger/273/Yield/Power", "800"),
            ("N/p/solarcharger/273/State", "252"),
            ("N/p/solarcharger/273/MppOperationMode", "1"),
            ("N/p/solarcharger/288/Yield/Power", "400"),
            ("N/p/solarcharger/288/MppOperationMode", "2"),
            ("N/p/solarcharger/289/Yield/Power", "999"),
        ] {
            s.recu(sujet, format!("{{\"value\": {v}}}").as_bytes(), 10_000);
        }
        let o = s.recu("N/p/solarcharger/288/State", br#"{"value": 252}"#, 10_000).remove(0);
        assert_eq!(o.id, "victron:mppt");
        assert_eq!(o.valeurs["pv_w"], json!(1200.0), "289 n'est pas suivi");
        assert_eq!((o.valeurs["bridees"].clone(), o.valeurs["suivi_mpp"].clone()), (json!(1), json!(1)));
        // 273 muet depuis plus de 90 s : ne compte plus comme bridé.
        let o = s.recu("N/p/solarcharger/288/Yield/Power", br#"{"value": 400}"#, 105_000).remove(0);
        assert_eq!((o.valeurs["bridees"].clone(), o.valeurs["nb_frais"].clone()), (json!(0), json!(1)));
    }

    #[test]
    fn exemple_de_configuration() {
        let c: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        c.verifier().unwrap();
        assert!(c.objets_mqtt.len() == 15 && c.mppt.is_some(), "15 objets décrits et le MPPT global");
        let s = c.sujets_objets();
        assert!(s.iter().any(|x| x == "N/+/solarcharger/+/State"));
        assert!(s.iter().any(|x| x == "santuario/toshiba_rules/status"), "pointeur retiré du sujet");
        assert!(s.iter().any(|x| x == "santuario/bms/1/status"));
    }

    #[test]
    fn configuration_refusee() {
        let c: Config = toml::from_str(
            "[donnees]\ndossier = \"/tmp\"\n[[objets_mqtt]]\nid = \"matter:9\"\nnom = \"x\"\n[objets_mqtt.valeurs]\na = \"b\"\n",
        )
        .unwrap();
        assert!(c.verifier().is_err());
    }

    #[test]
    fn relais_verifies() {
        let base = "[donnees]\ndossier = \"/tmp\"\n";
        let relais = |sujet: &str| format!("[[relais]]\nobjet = \"matter:30\"\ncle = \"temperature_c\"\nsujet = \"{sujet}\"\n");
        let ok: Config = toml::from_str(&format!("{base}{}", relais("santuario/toshiba_rules/room/Shorai-32"))).unwrap();
        assert!(ok.verifier().is_ok());
        for sujet in ["", "santuario/matter/node/30/state", "santuario/ble/x/state", "santuario/home-rules/decision/x", "a/+/b"] {
            let c: Config = toml::from_str(&format!("{base}{}", relais(sujet))).unwrap();
            assert!(c.verifier().is_err(), "sujet « {sujet} » accepté");
        }
        let double = format!("{base}{}{}", relais("a/b"), relais("a/b"));
        assert!(toml::from_str::<Config>(&double).unwrap().verifier().is_err());
        // Sujets d'un bloc Publication : mêmes réserves, et jamais celui d'un relais.
        let publication = |sujets: &str| format!("{base}[publication]\nsujets = [{sujets}]\n");
        let ok: Config = toml::from_str(&publication("\"santuario/toshiba_rules/config\"")).unwrap();
        assert!(ok.verifier().is_ok());
        assert_eq!(ok.sujets_objets(), vec!["santuario/toshiba_rules/config".to_string()], "document retenu suivi");
        for sujets in ["\"\"", "\"santuario/matter/x\"", "\"santuario/home-rules/x\"", "\"a/#\"", "\"a/b\", \"a/b\""] {
            let c: Config = toml::from_str(&publication(sujets)).unwrap();
            assert!(c.verifier().is_err(), "sujets {sujets} acceptés");
        }
        let croise = format!("{}{}", publication("\"a/b\""), relais("a/b"));
        assert!(toml::from_str::<Config>(&croise).unwrap().verifier().is_err(), "sujet d'un relais");
    }
}
