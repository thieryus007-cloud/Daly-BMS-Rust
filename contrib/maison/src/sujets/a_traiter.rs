//! « À traiter » : alarmes, sources muettes, automatismes à l'arrêt, appareils injoignables, piles faibles
//! (docs/dashboards/02-donnees.md § 5).

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{json, Value};

use super::pieces::{nombre, vive, vrai, Points};
use super::registre::{Objet, Registre};
use super::{alarmes, automatismes, memoire, texte, Amonts};
use crate::amont::Source;
use crate::config::Config;
use crate::synthese::{entier, heure};

const MINUTE: i64 = 60_000;
const JOUR: i64 = 1440 * MINUTE;

#[derive(Serialize, Debug, Clone)]
pub struct Element {
    pub id: String,
    pub genre: &'static str,
    pub gravite: &'static str,
    pub titre: String,
    pub detail: String,
    pub depuis: Option<i64>,
    pub lien: Option<String>,
    pub actions: Vec<&'static str>,
    pub alarme: Option<Value>,
    pub automatisme: Option<String>,
    /// Appareil concerné : un seul élément par appareil, et partage avec l'écran Sécurité.
    pub objet: Option<String>,
}

fn element(id: String, genre: &'static str, gravite: &'static str, titre: String, detail: String) -> Element {
    Element { id, genre, gravite, titre, detail, depuis: None, lien: None, actions: vec![], alarme: None, automatisme: None, objet: None }
}

/// « Étage 3, Salle de bain ».
fn lieu(o: &Objet, r: &Registre) -> String {
    let Some(z) = r.zones.iter().find(|z| Some(&z.id) == o.lieu.as_ref()) else { return String::new() };
    let etage = r.etages.iter().find(|e| !z.exterieur && Some(&e.id) == z.etage.as_ref());
    etage.map_or_else(|| z.nom.clone(), |e| format!("{}, {}", e.nom, z.nom))
}

/// Nom court ; s'il n'est que celui de la pièce, le genre passe devant : « Présence Bain 3 ».
fn appellation(o: &Objet, r: &Registre) -> String {
    let de_zone = r.zones.iter().any(|z| Some(&z.id) == o.lieu.as_ref() && z.court == o.court);
    let genre = match o.genre.as_str() {
        "lampe" => "Lampe",
        "presence" => "Présence",
        "climat" => "Capteur",
        "mouvement" => "Porte",
        _ => "",
    };
    if de_zone && !genre.is_empty() { format!("{genre} {}", o.court) } else { o.court.clone() }
}

/// Service d'où viennent les relevés d'une famille d'objets, en plus de home-rules.
fn porteuse(id: &str) -> Option<Source> {
    match id.split(':').next().unwrap_or("") {
        "bms" | "victron" | "et112" | "ats" | "tasmota" | "shelly" | "capteur" | "energie" => Some(Source::Daly),
        "lg" | "toshiba" | "deye" => Some(Source::EnergyManager),
        "radar" => Some(Source::Radars),
        _ => None,
    }
}

fn a_voir(x: &Value) -> bool {
    x["acquittee"] != true && x["sommeil"].is_null() && x["masquee_par"].is_null()
}

/// Alarme critique en cours, pour les notifications.
#[derive(Debug, PartialEq)]
pub struct Critique {
    pub cle: String,
    pub depuis: i64,
    pub titre: String,
    pub detail: String,
}
fn en_cours(a: &Amonts) -> impl Iterator<Item = &Value> {
    a.liste("alertes", "/alarmes").iter().filter(|x| a_voir(x) && x["active"] == true && alarmes::gravite(texte(x, "severite")) == "critique")
}
pub fn critique(a: &Amonts) -> bool {
    en_cours(a).next().is_some()
}
pub fn critiques(a: &Amonts, r: &Registre) -> Vec<Critique> {
    en_cours(a).map(|x| {
        let detail: Vec<String> = [alarmes::sujet(x, r), alarmes::mesure(a, x).unwrap_or_default()].into_iter().filter(|t| !t.is_empty()).collect();
        Critique { cle: format!("{}:{}", texte(x, "regle"), texte(x, "instance")), depuis: x["depuis_ms"].as_i64().unwrap_or(0), titre: texte(x, "description").into(), detail: detail.join(" · ") }
    }).collect()
}

fn des_alarmes<'a>(a: &'a Amonts, r: &'a Registre) -> impl Iterator<Item = Element> + 'a {
    a.liste("alertes", "/alarmes").iter().filter(|x| a_voir(x)).map(move |x| {
        let (regle, instance) = (texte(x, "regle"), texte(x, "instance"));
        let revenue = if x["active"] == false { "revenue à la normale" } else { "" };
        let detail: Vec<String> = [alarmes::sujet(x, r), alarmes::mesure(a, x).unwrap_or_default(), revenue.into()].into_iter().filter(|t| !t.is_empty()).collect();
        Element {
            depuis: x["depuis_ms"].as_i64(),
            lien: Some("/alarmes".into()),
            actions: vec!["acquitter", "sommeil"],
            alarme: Some(json!({"regle": regle, "instance": instance})),
            ..element(format!("alarme:{regle}:{instance}"), "alarme", alarmes::gravite(texte(x, "severite")), texte(x, "description").into(), detail.join(" · "))
        }
    })
}

fn des_sources(a: &Amonts, maintenant: i64) -> impl Iterator<Item = Element> + '_ {
    a.muettes.iter().filter(move |(_, d)| maintenant - d >= 2 * MINUTE).map(|(s, depuis)| Element {
        depuis: (*depuis > 0).then_some(*depuis),
        ..element(format!("source:{}", s.nom()), "source", "haute", format!("{} ne répond plus", s.nom()),
            if *depuis > 0 { format!("Dernières valeurs connues : {}.", heure(depuis / 1000)) } else { "Aucune réponse depuis le démarrage.".into() })
    })
}

/// Une règle en service mais suspendue ou en erreur, ou une règle prioritaire à l'arrêt dont personne n'a repris
/// les objets (un remplacement laisse l'ancienne règle à l'arrêt : ce n'est pas une anomalie).
fn des_automatismes(a: &Amonts, c: &Config) -> Vec<Element> {
    let l = a.liste("automatismes", "/automatismes");
    let en_service = |x: &Value| x["etat"] == "actif";
    let un = |x: &Value, etat: &str, detail: String| {
        let id = texte(x, "id");
        let titre = format!("{} : automatisme {etat}", automatismes::nom(x, c));
        Element { lien: Some(format!("/automatismes?automatisme={id}")), automatisme: Some(id.into()), ..element(format!("pause:{id}"), "pause", "moyenne", titre, detail) }
    };
    let mut r: Vec<Element> = l.iter().filter(|x| en_service(x)).filter_map(|x| {
        let suspendu = automatismes::raison(&x["suspendu"]).map(|d| un(x, "en pause", d));
        suspendu.or_else(|| automatismes::raison(&x["derniere_erreur"]).map(|d| un(x, "en erreur", d)))
    }).collect();
    let mut servis: HashSet<&str> = l.iter().filter(|x| x["prioritaire"] == true && en_service(x)).flat_map(automatismes::objets).collect();
    // Celle qui observe passe d'abord : c'est elle qu'on vient d'arrêter, pas son ancêtre.
    for etat in ["observation", "inactif"] {
        for x in l.iter().filter(|x| x["prioritaire"] == true && x["etat"] == etat) {
            let objets = automatismes::objets(x);
            if objets.iter().any(|o| !servis.contains(o)) {
                servis.extend(objets);
                r.push(un(x, "en pause", if etat == "observation" { "Il observe, sans commander." } else { "Il est à l’arrêt." }.into()));
            }
        }
    }
    r
}

fn des_appareils(a: &Amonts, r: &Registre, p: &Points, maintenant: i64) -> Vec<Element> {
    let absents = memoire::absents(a.liste("valeurs", "/valeurs"));
    let dort = |id: &str| id.starts_with("ble:") || a.liste("matter", "/nodes").iter().any(|n| n["sleepy"] == true && id.strip_prefix("matter:") == Some(n["node_id"].to_string().as_str()));
    let muette = |o: &Objet| porteuse(&o.id).is_some_and(|s| a.muette(s));
    let mut l = Vec::new();
    for o in r.objets.iter().filter(|o| !o.masque && !muette(o)) {
        let poser = |e: Element| Element { objet: Some(o.id.clone()), ..e };
        if o.genre == "clim" && a.brut(&format!("{}/regle", o.id)).is_some_and(|x| x["suspended"] == "manual") {
            l.push(poser(Element { actions: vec!["reprendre"], ..element(format!("pause:{}", o.id), "pause", "moyenne", format!("{} est en pause", o.court), "Manuel, sans fin.".into()) }));
        }
        if let Some(dernier) = absents.get(o.id.as_str()) {
            let depuis = a.memoire.absent_depuis(&o.id).unwrap_or(*dernier);
            let attente = if dort(&o.id) { 120 } else { 15 } * MINUTE;
            if !o.intermittent && (attente..7 * JOUR).contains(&(maintenant - depuis)) {
                let gravite = if o.protege { "moyenne" } else { "basse" };
                l.push(poser(Element { depuis: Some(depuis), actions: vec!["normal"], ..element(format!("injoignable:{}", o.id), "injoignable", gravite, format!("{} ne répond plus", appellation(o, r)), lieu(o, r)) }));
            }
            continue;
        }
        let pile = nombre(p, &o.id, "battery_pct").or_else(|| nombre(p, &o.id, "battery"));
        if pile.is_some_and(|x| x < 15.0) || vrai(p, &o.id, "battery_low") == Some(true) {
            let titre = pile.map_or_else(|| format!("{} : pile faible", appellation(o, r)), |x| format!("{} : pile à {} %", appellation(o, r), entier(x)));
            l.push(poser(element(format!("pile:{}", o.id), "pile", if pile.is_some_and(|x| x < 5.0) { "moyenne" } else { "basse" }, titre, "À remplacer dans les prochains jours.".into())));
        }
    }
    l
}

/// Liste triée : gravité, puis le plus récent.
pub fn construire(a: &Amonts, c: &Config, r: &Registre, p: &Points, maintenant: i64) -> Vec<Element> {
    let mut l: Vec<Element> = des_alarmes(a, r).chain(des_sources(a, maintenant)).collect();
    // Tout le reste passe par home-rules : muet, il n'apprend plus rien sur les appareils.
    if !a.muette(Source::HomeRules) {
        l.extend(des_automatismes(a, c));
        l.extend(des_appareils(a, r, p, maintenant));
    }
    l.sort_by_key(|e| (alarmes::rang(e.gravite), std::cmp::Reverse(e.depuis)));
    let mut vus: HashMap<String, ()> = HashMap::new();
    l.retain(|e| e.objet.as_ref().is_none_or(|o| vus.insert(o.clone(), ()).is_none()));
    l
}

/// Éléments de l'écran Sécurité : froid, présence, portes, accès, caméras.
pub fn de_securite(l: &[Element], r: &Registre) -> usize {
    let concerne = |o: &Objet| o.protege || matches!(o.genre.as_str(), "presence" | "mouvement" | "acces" | "camera");
    l.iter().filter(|e| r.objets.iter().any(|o| Some(&o.id) == e.objet.as_ref() && concerne(o))).count()
}

/// Lampes déjà vues, injoignables et qui devraient répondre.
pub fn lampes_injoignables(r: &Registre, p: &Points) -> usize {
    r.objets.iter().filter(|o| o.genre == "lampe" && !o.intermittent && !o.masque && p.get(&format!("{}/on", o.id)).is_some_and(|v| v.ts.is_some()) && vive(p, &o.id, "on").is_none()).count()
}

#[cfg(test)]
mod tests {
    use super::super::contrat::jeu;
    use super::super::{points, registre};
    use super::*;
    use crate::config::essai;

    fn liste(nom: &str, changer: impl Fn(&mut Amonts)) -> Vec<(String, &'static str, String)> {
        let ((mut a, t), c) = (jeu(nom), essai());
        changer(&mut a);
        let l = construire(&a, &c, &registre::construire(&a, &c).unwrap(), &points::construire(&a).unwrap(), t);
        l.into_iter().map(|e| (e.titre, e.gravite, e.detail)).collect()
    }

    #[test]
    fn ordre_et_regles() {
        assert!(liste("calme", |_| ()).is_empty(), "une règle remplacée n'est pas en pause, une lampe intermittente n'est pas une anomalie");
        let vus = liste("degrade", |_| ());
        let titres: Vec<_> = vus.iter().map(|e| (e.0.as_str(), e.1)).collect();
        assert_eq!(titres, [("Frigo 3 ne répond plus", "moyenne"), ("Chauffe-eau : automatisme en pause", "moyenne"), ("Présence Bain 3 : pile à 4 %", "moyenne"),
            ("Capteur Chambre 1 ne répond plus", "basse"), ("Entrée ne répond plus", "basse")]);
        assert_eq!(vus[0].2, "Étage 3, Cuisine");
        let alarmes = liste("alarme", |_| ());
        assert_eq!((alarmes[0].0.as_str(), alarmes[0].2.as_str(), alarmes[1].2.as_str()), ("Batterie très basse", "18 %", "Batterie 360 Ah · 84 mV"));
    }

    #[test]
    fn source_muette() {
        let vus = liste("degrade", |a| a.muettes.push((Source::HomeRules, 1_798_376_400_000 - 5 * MINUTE)));
        assert_eq!(vus.iter().map(|e| (e.0.as_str(), e.1)).collect::<Vec<_>>(), [("home-rules ne répond plus", "haute")], "une source muette masque ses appareils");
        assert_eq!(vus[0].2, "Dernières valeurs connues : 13:55.");
        assert!(liste("calme", |a| a.muettes.push((Source::Daly, 1_798_376_400_000 - MINUTE))).is_empty(), "moins de 2 min");
    }

    #[test]
    fn radar_muet() {
        // Muet depuis une demi-heure : dit une fois, et plus du tout quand c'est leur relais qui se tait.
        let vieillir = |a: &mut Amonts| {
            let mut json = a.docs["valeurs"].json.clone();
            json["valeurs"].as_array_mut().unwrap().iter_mut().filter(|v| super::super::texte(v, "point").starts_with("radar:6001b")).for_each(|v| v["ts"] = (1_798_376_400_000 - 30 * MINUTE).into());
            let ts = a.docs["valeurs"].ts;
            a.docs.insert("valeurs", std::sync::Arc::new(super::super::Doc { json, ts }));
        };
        assert!(liste("presence", |_| ()).is_empty(), "quelques secondes sans Wi-Fi ne sont pas une anomalie");
        let vus = liste("presence", vieillir);
        assert_eq!((vus.len(), vus[0].1, vus[0].2.as_str()), (1, "basse", "Cantina, Séjour"), "{vus:?}");
        let vus = liste("presence", |a| { vieillir(a); a.muettes.push((Source::Radars, 1_798_376_400_000 - 5 * MINUTE)) });
        assert_eq!(vus.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["santuario-radars ne répond plus"]);
    }
}
