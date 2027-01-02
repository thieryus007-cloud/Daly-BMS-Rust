//! Commandes de l'interface : traduit la demande d'une page en requêtes vers le service qui
//! possède l'appareil, et dit à quoi reconnaître que l'appareil a obéi. Aucune autre partie du
//! service n'écrit vers un appareil.
//!
//! Fichier de référence éprouvé : à copier dans `contrib/maison/src/commandes.rs`.
//! Déroulement d'une commande : docs/dashboards/01-architecture.md § 7.

use std::collections::HashSet;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Deserialize)]
pub struct Demande {
    pub objet: String,
    pub cle: String,
    pub valeur: Value,
    pub id_client: String,
}

/// Service amont, selon le propriétaire de l'appareil.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amont {
    Daly,
    HomeRules,
    EnergyManager,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Requete {
    pub amont: Amont,
    pub methode: &'static str,
    pub chemin: String,
    pub corps: Value,
}

/// Relecture attendue ; sans aucune, la réponse 2xx du service amont vaut confirmation.
#[derive(Debug, Clone, PartialEq)]
pub struct Attendu {
    pub point: String,
    /// Champ d'un point de type objet (« /suspended »).
    pub pointeur: Option<&'static str>,
    pub valeur: Value,
    pub tolerance: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Envoyées dans l'ordre ; la première qui échoue arrête tout.
    pub requetes: Vec<Requete>,
    pub attendus: Vec<Attendu>,
    pub delai: Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Refus {
    /// 403 : `commandes = false` dans la configuration.
    Desactivees,
    /// 403 : appareil toujours alimenté.
    Protege(String),
    /// 422 : commande inconnue ou valeur hors plage.
    Invalide(String),
}

/// Ce que le service sait au moment de la demande (configuration et derniers relevés).
#[derive(Default)]
pub struct Contexte {
    pub actives: bool,
    pub proteges: HashSet<String>,
    /// Points commandables d'après le registre : « matter:2/on ».
    pub commandables: HashSet<String>,
    /// Lampes en couleur : celles dont le registre a un point « hue_deg » (les autres n'ont que du blanc).
    pub en_couleur: HashSet<String>,
    /// Climatiseurs dont la règle est en service et non suspendue.
    pub regle_active: HashSet<String>,
    /// Automatismes que l'interface peut mettre en pause, et ceux dont elle change les réglages.
    pub pausables: HashSet<String>,
    pub reglables: HashSet<String>,
    pub volume_max: f64,
    /// La règle d'energy-manager tient les DEYE coupés : une voie rendue ne se fermera que plus tard.
    pub deye_coupes: bool,
}

fn invalide<T>(m: impl Into<String>) -> Result<T, Refus> {
    Err(Refus::Invalide(m.into()))
}
fn nombre(v: &Value, min: f64, max: f64, quoi: &str) -> Result<f64, Refus> {
    match v.as_f64().filter(|x| (min..=max).contains(x)) {
        Some(x) => Ok(x),
        None => invalide(format!("{quoi} : {v} refusé ({min} à {max})")),
    }
}
fn booleen(v: &Value, quoi: &str) -> Result<bool, Refus> {
    v.as_bool().map_or_else(|| invalide(format!("{quoi} : vrai ou faux attendu")), Ok)
}
fn texte<'a>(v: &'a Value, permis: &[&str], quoi: &str) -> Result<&'a str, Refus> {
    match v.as_str().filter(|s| permis.contains(s)) {
        Some(s) => Ok(s),
        None => invalide(format!("{quoi} : {v} refusé ({})", permis.join(", "))),
    }
}
/// Motif écrit par la personne ; absent ou vide : `None`.
fn motif(v: &Value) -> Result<Option<&str>, Refus> {
    match v.as_str().map(str::trim) {
        Some(t) if t.chars().count() > 200 => invalide("motif : 200 caractères au plus"),
        t => Ok(t.filter(|t| !t.is_empty())),
    }
}
/// Titre de la file de l'enceinte : son rang et son adresse, tels que lus ; l'amont refuse si la file a changé.
fn dans_la_file(v: &Value, avec_place: bool) -> Result<Value, Refus> {
    let rang = |k: &str| v[k].as_u64().filter(|n| (1..=100_000).contains(n));
    match (rang("piste"), v["adresse"].as_str().filter(|a| (1..=2000).contains(&a.len())), rang("devant")) {
        (Some(piste), Some(adresse), Some(devant)) if avec_place => Ok(json!({"piste": piste, "adresse": adresse, "devant": devant})),
        (Some(piste), Some(adresse), _) if !avec_place => Ok(json!({"piste": piste, "adresse": adresse})),
        _ => invalide("file : rang et adresse attendus"),
    }
}
fn egal(point: String, valeur: Value, tolerance: f64) -> Attendu {
    Attendu { point, pointeur: None, valeur, tolerance }
}
fn poster(amont: Amont, chemin: String, corps: Value) -> Requete {
    Requete { amont, methode: "POST", chemin, corps }
}

pub fn preparer(d: &Demande, c: &Contexte) -> Result<Plan, Refus> {
    if !c.actives {
        return Err(Refus::Desactivees);
    }
    let (famille, id) = d.objet.split_once(':').unwrap_or((d.objet.as_str(), ""));
    let point = format!("{}/{}", d.objet, d.cle);
    let v = &d.valeur;
    let s = Duration::from_secs;
    match (famille, d.cle.as_str()) {
        // ── Matter : lampes et prises. Marche et arrêt explicites, jamais « basculer ». ──
        ("matter", "on" | "brightness_pct" | "color_temp_k" | "couleur") => {
            let permise = if d.cle == "couleur" { c.en_couleur.contains(&d.objet) } else { c.commandables.contains(&point) };
            if !permise {
                return invalide(format!("{point} n'est pas commandable"));
            }
            let (corps, attendus) = match d.cle.as_str() {
                "on" => {
                    let marche = booleen(v, "marche")?;
                    if !marche && c.proteges.contains(&d.objet) {
                        return Err(Refus::Protege(d.objet.clone()));
                    }
                    (json!({"action": if marche { "on" } else { "off" }}), vec![egal(point, json!(marche), 0.0)])
                }
                "brightness_pct" => {
                    let x = nombre(v, 1.0, 100.0, "luminosité")?;
                    (json!({"action": "brightness", "value": x}), vec![egal(point, json!(x), 2.0)])
                }
                "color_temp_k" => {
                    let x = nombre(v, 1000.0, 10_000.0, "teinte de blanc")?;
                    (json!({"action": "color_temp", "value": x}), vec![egal(point, json!(x), 60.0)])
                }
                _ => {
                    let hue = nombre(&v["hue"], 0.0, 360.0, "teinte")?;
                    let saturation = nombre(&v["saturation"], 0.0, 100.0, "saturation")?;
                    (json!({"action": "color", "hue": hue, "saturation": saturation}), vec![])
                }
            };
            let requete = poster(Amont::Daly, format!("/api/v1/matter/nodes/{id}/command"), corps);
            Ok(Plan { requetes: vec![requete], attendus, delai: s(8) })
        }

        // ── Chauffe-eau : un mode pour une durée, devant toute la logique ; `AUTO` la rend. Tenu par energy-manager. ──
        ("lg", "manuel") if id == "chauffe-eau" => {
            let mode = texte(&v["mode"], &["HEAT_PUMP", "TURBO", "VACATION", "AUTO"], "mode")?;
            let mut corps = json!({"mode": mode, "par": "application"});
            if mode != "AUTO" {
                corps["duree_min"] = json!((nombre(&v["duree_h"], 0.25, 24.0, "durée (heures)")? * 60.0).round());
            }
            let requete = poster(Amont::EnergyManager, "/api/v1/em/water_heater/manuel".into(), corps);
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(20) })
        }

        // ── Mode de la maison, tenu par home-rules. ──
        ("maison", "mode") if id == "mode" => {
            let mode = texte(v, &["present", "absent", "nuit", "vacances"], "mode")?;
            let requete = poster(Amont::HomeRules, "/api/maison/mode".into(), json!({"mode": mode, "par": "application"}));
            Ok(Plan { requetes: vec![requete], attendus: vec![egal(point, json!(mode), 0.0)], delai: s(8) })
        }

        // ── Départs du tableau : Tongou, voies du Shelly des DEYE. La page demande avant de couper. ──
        ("tasmota", "relais") | ("shelly", "canal1_relais" | "canal2_relais") => {
            if !c.commandables.contains(&point) {
                return invalide(format!("{point} n'est pas commandable"));
            }
            let marche = booleen(v, "marche")?;
            let (chemin, delai) = match d.cle.as_str() {
                "relais" => (format!("/api/v1/tasmota/{id}/control"), s(12)),
                // Le Shelly est relu toutes les 30 s.
                voie => (format!("/api/v1/shelly/{id}/channel/{}/control", u8::from(voie == "canal2_relais")), s(35)),
            };
            let attendus = if famille == "shelly" && marche && c.deye_coupes { vec![] } else { vec![egal(point, json!(u8::from(marche)), 0.0)] };
            let requete = poster(Amont::Daly, chemin, json!({"state": if marche { "on" } else { "off" }}));
            Ok(Plan { requetes: vec![requete], attendus, delai })
        }

        // ── Climatiseurs : la règle est suspendue AVANT le réglage, sinon elle l'annule. ──
        ("toshiba", "reglage") => {
            let champs = v.as_object().filter(|o| !o.is_empty());
            let Some(champs) = champs else { return invalide("réglage vide") };
            let mut corps = Map::new();
            let mut attendus = Vec::new();
            for (k, x) in champs {
                let champ = match k.as_str() {
                    "power" => booleen(x, "marche").map(|_| "power")?,
                    "target_temp" => nombre(x, 17.0, 30.0, "consigne").map(|_| "target_temp")?,
                    "pwr_level" if [50, 75, 100].iter().any(|n| x.as_i64() == Some(*n)) => "power_level",
                    "mode" | "preset" | "fan" | "swing" if x.is_string() => k.as_str(),
                    _ => return invalide(format!("réglage {k} : {x} refusé")),
                };
                corps.insert(champ.to_string(), x.clone());
                attendus.push(egal(format!("{}/{k}", d.objet), x.clone(), 0.0));
            }
            let mut requetes = Vec::new();
            if c.regle_active.contains(&d.objet) {
                requetes.push(poster(Amont::Daly, format!("/api/v1/toshiba/rules/{id}/suspend"), json!({"mode": "next_slot"})));
            }
            requetes.push(poster(Amont::Daly, format!("/api/v1/toshiba/{id}/command"), Value::Object(corps)));
            Ok(Plan { requetes, attendus, delai: s(30) })
        }
        ("toshiba", "suspension") => {
            let mode = texte(v, &["next_slot", "none"], "suspension")?;
            let valeur = if mode == "none" { Value::Null } else { json!(mode) };
            let attendu = Attendu { point: format!("{}/regle", d.objet), pointeur: Some("/suspended"), valeur, tolerance: 0.0 };
            let requete = poster(Amont::Daly, format!("/api/v1/toshiba/rules/{id}/suspend"), json!({"mode": mode}));
            Ok(Plan { requetes: vec![requete], attendus: vec![attendu], delai: s(12) })
        }

        // ── Enceinte (relais de home-rules, en-tête X-Santuario ajouté à l'envoi). ──
        ("musique", action) => {
            let (nom, corps, attendus) = match action {
                "lecture" => {
                    let joue = booleen(v, "lecture")?;
                    (if joue { "reprendre" } else { "pause" }, json!({}), vec![egal(point, json!(joue), 0.0)])
                }
                "volume" => {
                    let x = nombre(v, 0.0, c.volume_max, "volume")?.round();
                    ("volume", json!({"volume": x as i64}), vec![egal(point, json!(x as i64), 0.0)])
                }
                "piste" => (texte(v, &["suivant", "precedent"], "piste")?, json!({}), vec![]),
                "jouer" | "ensuite" | "ajouter" if v.is_object() => (action, v.clone(), vec![]),
                "position" => (action, json!({"position_ms": nombre(v, 0.0, 86_400_000.0, "position")? as i64}), vec![]),
                "mode" => {
                    let repetition = texte(&v["repetition"], &["non", "tout", "titre"], "répétition")?;
                    (action, json!({"aleatoire": booleen(&v["aleatoire"], "lecture aléatoire")?, "repetition": repetition}), vec![])
                }
                "restaurer" => (action, json!({}), vec![]),
                "aller" | "retirer" => (action, dans_la_file(v, false)?, vec![]),
                "deplacer" => (action, dans_la_file(v, true)?, vec![]),
                "favori" => {
                    let Some(titre) = v["titre"].as_i64().filter(|n| *n > 0) else { return invalide("favori : titre attendu") };
                    let requete = poster(Amont::HomeRules, format!("/musique/api/v1/musique/titres/{titre}/favori"), json!({"favori": booleen(&v["favori"], "favori")?}));
                    return Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(8) });
                }
                _ => return invalide(format!("musique : {action} refusé")),
            };
            let requete = poster(Amont::HomeRules, format!("/musique/api/v1/musique/lecteur/{nom}"), corps);
            Ok(Plan { requetes: vec![requete], attendus, delai: s(8) })
        }

        // ── Automatismes : pause des graphes permis, réglages des programmes permis. ──
        ("automatisme", "etat") => {
            let etat = texte(v, &["actif", "inactif"], "état")?;
            if !c.pausables.contains(id) {
                return invalide(format!("{id} ne se met pas en pause d'ici"));
            }
            let requete = poster(Amont::HomeRules, format!("/api/automatismes/{id}/etat"), json!({"etat": etat}));
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }
        ("automatisme", cle) if cle.starts_with("consigne:") => {
            let bloc = &cle["consigne:".len()..];
            if !c.reglables.contains(id) || bloc.len() != 36 || !bloc.chars().all(|x| x.is_ascii_hexdigit() || x == '-') {
                return invalide(format!("réglage {id} {bloc} refusé"));
            }
            let requete = Requete {
                amont: Amont::HomeRules,
                methode: "PUT",
                chemin: format!("/api/automatismes/{id}/consignes/{bloc}"),
                corps: json!({"valeur": v}),
            };
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }

        // ── Alarmes : acquitter, mettre en sommeil pour une durée bornée, réveiller. ──
        ("alarme", "reveiller") => {
            let Some(silence) = v["silence"].as_i64().filter(|x| *x > 0) else { return invalide("alarme : silence attendu") };
            let requete = poster(Amont::Daly, format!("/api/v1/alerts/silences/{silence}/expire"), json!({}));
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }
        // Toutes celles qui sont revenues à la normale sans avoir été vues ; jamais les actives.
        ("alarme", "acquitter_revenues") => {
            let requete = poster(Amont::Daly, "/api/v1/alerts/etat/acquitter".into(), json!({"revenues": true}));
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }
        // Maintenance : toutes les alarmes dont les étiquettes correspondent se taisent, pour une durée et un motif.
        ("alarme", "maintenance") => {
            let filtres: Vec<&str> = v["filtres"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).collect();
            if filtres.is_empty() || filtres.len() > 10 || filtres.iter().any(|t| t.chars().count() > 200) {
                return invalide("maintenance : 1 à 10 filtres attendus");
            }
            let (duree, motif) = (nombre(&v["duree_s"], 300.0, 604_800.0, "durée")? as i64, motif(&v["motif"])?);
            let Some(motif) = motif else { return invalide("maintenance : motif obligatoire") };
            let requete = poster(Amont::Daly, "/api/v1/alerts/silences".into(), json!({"matchers": filtres, "duration_secs": duree, "comment": motif}));
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }
        ("alarme", "acquitter" | "sommeil") => {
            let (Some(regle), Some(instance)) = (v["regle"].as_str(), v["instance"].as_str()) else {
                return invalide("alarme : règle et instance attendues");
            };
            let corps = if d.cle == "acquitter" {
                json!({"regle": regle, "instance": instance})
            } else {
                let duree = nombre(&v["duree_s"], 300.0, 604_800.0, "durée")? as i64;
                json!({"regle": regle, "instance": instance, "duree_s": duree, "motif": motif(&v["motif"])?.unwrap_or("Mise en sommeil depuis le tableau de bord")})
            };
            let requete = poster(Amont::Daly, format!("/api/v1/alerts/etat/{}", d.cle), corps);
            Ok(Plan { requetes: vec![requete], attendus: vec![], delai: s(10) })
        }

        _ => invalide(format!("commande inconnue : {point}")),
    }
}

/// L'appareil a-t-il obéi ? `relu` : dernière valeur du point.
pub fn obei(a: &Attendu, relu: &Value) -> bool {
    let relu = a.pointeur.map_or(Some(relu), |p| relu.pointer(p));
    match (a.valeur.as_f64(), relu.and_then(Value::as_f64)) {
        (Some(voulu), Some(x)) => (voulu - x).abs() <= a.tolerance + 1e-6,
        _ => relu.unwrap_or(&Value::Null) == &a.valeur,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contexte() -> Contexte {
        let l = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        Contexte {
            actives: true,
            proteges: l(&["matter:8", "matter:25"]),
            commandables: l(&["matter:2/on", "matter:2/brightness_pct", "matter:2/color_temp_k", "matter:8/on", "matter:25/on", "tasmota:3/relais", "shelly:1/canal1_relais", "shelly:1/canal2_relais"]),
            en_couleur: l(&["matter:26"]),
            regle_active: l(&["toshiba:Shorai-31"]),
            pausables: l(&["veilleuse-nanoleaf"]),
            reglables: l(&["chauffe-eau-programme"]),
            volume_max: 15.0,
            deye_coupes: false,
        }
    }
    fn demander(objet: &str, cle: &str, valeur: Value) -> Result<Plan, Refus> {
        preparer(&Demande { objet: objet.into(), cle: cle.into(), valeur, id_client: "t".into() }, &contexte())
    }

    #[test]
    fn un_appareil_protege_ne_s_arrete_jamais() {
        for o in ["matter:8", "matter:25"] {
            assert_eq!(demander(o, "on", json!(false)), Err(Refus::Protege(o.into())));
            assert!(demander(o, "on", json!(true)).is_ok());
            for v in [json!("toggle"), json!("off"), json!(0), Value::Null] {
                assert!(matches!(demander(o, "on", v), Err(Refus::Invalide(_))));
            }
        }
    }

    #[test]
    fn lampe() {
        let p = demander("matter:2", "brightness_pct", json!(82)).unwrap();
        assert_eq!(p.requetes, vec![poster(Amont::Daly, "/api/v1/matter/nodes/2/command".into(), json!({"action": "brightness", "value": 82.0}))]);
        assert!(obei(&p.attendus[0], &json!(80.7)) && !obei(&p.attendus[0], &json!(60)) && !obei(&p.attendus[0], &Value::Null));
        for v in [json!(0), json!(101), json!("82")] {
            assert!(demander("matter:2", "brightness_pct", v).is_err());
        }
        let bleu = json!({"hue": 220, "saturation": 60});
        assert_eq!(demander("matter:26", "couleur", bleu.clone()).unwrap().requetes[0].corps["action"], "color");
        assert!(demander("matter:2", "couleur", bleu).is_err(), "lampe blanche");
        assert!(demander("matter:19", "on", json!(true)).is_err(), "jamais vue : aucun point commandable");
    }

    #[test]
    fn la_regle_est_suspendue_avant_le_reglage() {
        let v = json!({"mode": "heat", "target_temp": 21, "pwr_level": 75});
        let p = demander("toshiba:Shorai-31", "reglage", v.clone()).unwrap();
        let chemins: Vec<_> = p.requetes.iter().map(|r| r.chemin.as_str()).collect();
        assert_eq!(chemins, ["/api/v1/toshiba/rules/Shorai-31/suspend", "/api/v1/toshiba/Shorai-31/command"]);
        assert_eq!(p.requetes[0].corps, json!({"mode": "next_slot"}));
        assert_eq!(p.requetes[1].corps, json!({"mode": "heat", "target_temp": 21, "power_level": 75}));
        assert_eq!(p.attendus.len(), 3);
        assert_eq!(demander("toshiba:Shorai-33", "reglage", v).unwrap().requetes.len(), 1, "règle déjà suspendue ou absente");
        for v in [json!({}), json!({"target_temp": 31}), json!({"pwr_level": 60}), json!({"ota": true}), json!(true)] {
            assert!(demander("toshiba:Shorai-31", "reglage", v).is_err());
        }
        let p = demander("toshiba:Shorai-31", "suspension", json!("none")).unwrap();
        assert!(obei(&p.attendus[0], &json!({"suspended": null})) && !obei(&p.attendus[0], &json!({"suspended": "next_slot"})));
        assert!(demander("toshiba:Shorai-31", "suspension", json!("manual")).is_err(), "jamais sans limite de durée");
    }

    #[test]
    fn automatismes_et_alarmes() {
        assert!(demander("automatisme:veilleuse-nanoleaf", "etat", json!("inactif")).is_ok());
        assert!(demander("automatisme:surveillance-froid", "etat", json!("inactif")).is_err());
        let bloc = "0a1b2c3d-0000-4000-8000-0123456789ab";
        let p = demander("automatisme:chauffe-eau-programme", &format!("consigne:{bloc}"), json!(60)).unwrap();
        assert_eq!((p.requetes[0].methode, &p.requetes[0].corps), ("PUT", &json!({"valeur": 60})));
        assert!(demander("automatisme:deye-reglages-programme", &format!("consigne:{bloc}"), json!(51)).is_err());
        assert!(demander("automatisme:chauffe-eau-programme", "consigne:../etat", json!(1)).is_err());
        let v = json!({"regle": "r", "instance": "i", "duree_s": 3600});
        assert_eq!(demander("alarme", "sommeil", v).unwrap().requetes[0].corps["duree_s"], 3600);
        assert!(demander("alarme", "sommeil", json!({"regle": "r", "instance": "i"})).is_err(), "durée obligatoire");
        assert_eq!(demander("alarme", "reveiller", json!({"silence": 12})).unwrap().requetes[0].chemin, "/api/v1/alerts/silences/12/expire");
        assert!(demander("alarme", "reveiller", json!({"silence": "../routage"})).is_err());
        let motif = |v: Value| demander("alarme", "sommeil", v).unwrap().requetes[0].corps["motif"].clone();
        assert_eq!(motif(json!({"regle": "r", "instance": "i", "duree_s": 1800, "motif": " capteur en panne "})), "capteur en panne");
        assert_eq!(motif(json!({"regle": "r", "instance": "i", "duree_s": 1800, "motif": ""})), "Mise en sommeil depuis le tableau de bord");
        assert_eq!(demander("alarme", "acquitter_revenues", json!(true)).unwrap().requetes[0].corps, json!({"revenues": true}));
        let m = |filtres: Value, motif: &str| demander("alarme", "maintenance", json!({"filtres": filtres, "duree_s": 14_400, "motif": motif}));
        let p = m(json!(["bms_id=\"0x02\"", " "]), "Cellule remplacée").unwrap();
        assert_eq!((p.requetes[0].chemin.as_str(), &p.requetes[0].corps), ("/api/v1/alerts/silences", &json!({"matchers": ["bms_id=\"0x02\""], "duration_secs": 14_400, "comment": "Cellule remplacée"})));
        assert!(m(json!([]), "x").is_err() && m(json!(["  "]), "x").is_err() && m(json!(["a=\"b\""]), " ").is_err(), "jamais toute la maison, jamais sans motif");
    }

    #[test]
    fn mode_du_chauffe_eau() {
        let corps = |v: Value| demander("lg:chauffe-eau", "manuel", v).map(|p| (p.requetes[0].chemin.clone(), p.requetes[0].corps.clone()));
        let chemin = || "/api/v1/em/water_heater/manuel".to_string();
        assert_eq!(corps(json!({"mode": "TURBO", "duree_h": 1.5})).unwrap(), (chemin(), json!({"mode": "TURBO", "duree_min": 90.0, "par": "application"})));
        assert_eq!(corps(json!({"mode": "AUTO"})).unwrap(), (chemin(), json!({"mode": "AUTO", "par": "application"})));
        for v in [json!("TURBO"), json!({"mode": "TURBO"}), json!({"mode": "turbo", "duree_h": 1}), json!({"mode": "TURBO", "duree_h": 25}), Value::Null] {
            assert!(corps(v).is_err());
        }
        assert!(demander("lg:autre", "manuel", json!({"mode": "AUTO"})).is_err());
    }

    #[test]
    fn mode_de_la_maison() {
        let p = demander("maison:mode", "mode", json!("absent")).unwrap();
        assert_eq!(p.requetes, vec![poster(Amont::HomeRules, "/api/maison/mode".into(), json!({"mode": "absent", "par": "application"}))]);
        assert!(obei(&p.attendus[0], &json!("absent")) && !obei(&p.attendus[0], &json!("present")));
        assert!(demander("maison:mode", "mode", json!("fete")).is_err() && demander("maison:autre", "mode", json!("nuit")).is_err());
    }

    #[test]
    fn departs_du_tableau() {
        let p = demander("tasmota:3", "relais", json!(false)).unwrap();
        assert_eq!(p.requetes, vec![poster(Amont::Daly, "/api/v1/tasmota/3/control".into(), json!({"state": "off"}))]);
        assert!(obei(&p.attendus[0], &json!(0.0)) && !obei(&p.attendus[0], &json!(1)) && !obei(&p.attendus[0], &Value::Null));
        for v in [json!("off"), json!(0), Value::Null] {
            assert!(demander("tasmota:3", "relais", v).is_err(), "vrai ou faux, rien d'autre");
        }
        let p = demander("shelly:1", "canal2_relais", json!(true)).unwrap();
        assert_eq!((p.requetes[0].chemin.as_str(), &p.requetes[0].corps, p.attendus.len()), ("/api/v1/shelly/1/channel/1/control", &json!({"state": "on"}), 1));
        // Règle en coupure : la voie est rendue, elle ne se fermera qu'avec la règle.
        let retenus = Contexte { deye_coupes: true, ..contexte() };
        let d = |marche: bool| Demande { objet: "shelly:1".into(), cle: "canal1_relais".into(), valeur: json!(marche), id_client: "t".into() };
        assert_eq!((preparer(&d(true), &retenus).unwrap().attendus.len(), preparer(&d(false), &retenus).unwrap().attendus.len()), (0, 1));
    }

    #[test]
    fn rien_d_autre_ne_passe() {
        for (o, k) in [("ats:chint", "source"), ("tasmota:6", "relais"), ("shelly:2", "canal1_relais"), ("shelly:1", "canal3_relais"), ("bms:1", "charge_autorisee"), ("lg:chauffe-eau", "mode"), ("garage", "porte")] {
            assert!(matches!(demander(o, k, json!(true)), Err(Refus::Invalide(_))), "{o}/{k}");
        }
        assert!(demander("musique:enceinte", "volume", json!(16)).is_err());
        // Position, ordre de lecture, file, favori : ce que sait faire la page de la bibliothèque, valeurs contrôlées.
        let part = |cle: &str, v: Value| demander("musique:enceinte", cle, v).map(|p| (p.requetes[0].chemin.rsplit('/').next().unwrap().to_string(), p.requetes[0].corps.clone()));
        assert_eq!(part("position", json!(61_000)).unwrap(), ("position".into(), json!({"position_ms": 61_000})));
        assert_eq!(part("mode", json!({"aleatoire": true, "repetition": "titre"})).unwrap().1, json!({"aleatoire": true, "repetition": "titre"}));
        assert_eq!(part("restaurer", json!(true)).unwrap(), ("restaurer".into(), json!({})));
        assert_eq!(part("aller", json!({"piste": 3, "adresse": "x:1"})).unwrap().1, json!({"piste": 3, "adresse": "x:1"}));
        assert_eq!(part("deplacer", json!({"piste": 3, "adresse": "x:1", "devant": 2})).unwrap().1, json!({"piste": 3, "adresse": "x:1", "devant": 2}));
        let f = demander("musique:enceinte", "favori", json!({"titre": 7, "favori": true})).unwrap();
        assert_eq!((f.requetes[0].chemin.as_str(), &f.requetes[0].corps), ("/musique/api/v1/musique/titres/7/favori", &json!({"favori": true})));
        for (cle, v) in [
            ("position", json!(-1)), ("mode", json!({"aleatoire": true})), ("mode", json!({"aleatoire": 1, "repetition": "non"})), ("aller", json!({"piste": 0, "adresse": "x"})),
            ("retirer", json!({"piste": 2})), ("deplacer", json!({"piste": 2, "adresse": "x"})), ("favori", json!({"titre": "7/../9", "favori": true})), ("effacer", json!({})),
        ] {
            assert!(part(cle, v.clone()).is_err(), "{cle} {v}");
        }
        let eteint = Contexte { actives: false, ..contexte() };
        let d = Demande { objet: "matter:2".into(), cle: "on".into(), valeur: json!(true), id_client: "t".into() };
        assert_eq!(preparer(&d, &eteint), Err(Refus::Desactivees));
    }
}
