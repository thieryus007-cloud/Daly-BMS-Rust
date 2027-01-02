//! « À traiter » : alarmes, sources muettes, automatismes à l'arrêt, appareils injoignables, piles faibles
//! (docs/dashboards/02-donnees.md § 5).

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{json, Value};

use super::pieces::{nombre, vive, vrai, Points};
use super::registre::{Objet, Registre};
use super::{alarmes, automatismes, derives, memoire, texte, Amonts};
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
        "fumee" => "Fumée",
        "fuite" => "Fuite",
        "air" => "Air",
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

/// Ce que dit un détecteur : point, gravité, titre, conduite à tenir.
const DANGERS: &[(&str, &str, &str, &str)] = &[
    ("smoke", "critique", "Fumée détectée", "Sortez et appelez le 18 ou le 112."),
    ("co", "critique", "Monoxyde de carbone détecté", "Ouvrez, sortez et appelez le 18 ou le 112."),
    ("leak", "critique", "Fuite d’eau détectée", "Fermez l’arrivée d’eau."),
    ("freeze", "haute", "Gel détecté", "Une canalisation peut geler."),
    // Bouton « Essai » du détecteur : annoncé comme une alarme, rien à traiter.
    ("testing", "essai", "Essai du détecteur", "Il arrive bien jusqu’à vous."),
];
/// Détecteurs en alarme. Un détecteur qui ne répond plus reste en alarme : le feu a pu le faire taire.
fn dangers(a: &Amonts) -> impl Iterator<Item = (&str, i64, &'static (&'static str, &'static str, &'static str, &'static str))> {
    a.liste("valeurs", "/valeurs").iter().filter(|v| v["valeur"] == true).filter_map(|v| {
        let (objet, cle) = texte(v, "point").rsplit_once('/')?;
        Some((objet, v["ts"].as_i64().unwrap_or(0), DANGERS.iter().find(|d| d.0 == cle)?))
    })
}
/// « Cuisine, étage 3 · Sortez… » ; un détecteur inconnu du registre garde son identifiant.
fn situer(objet: &str, conduite: &str, r: &Registre) -> String {
    let ou = r.objets.iter().find(|o| o.id == objet).map_or_else(|| objet.to_string(), |o| {
        let l = lieu(o, r);
        if l.is_empty() { o.court.clone() } else { l }
    });
    format!("{ou} · {conduite}")
}

/// Alarme critique en cours, pour les notifications.
#[derive(Debug, PartialEq)]
pub struct Critique {
    pub cle: String,
    /// Titre de la notification.
    pub entete: &'static str,
    /// Écran ouvert par la notification.
    pub chemin: &'static str,
    pub depuis: i64,
    pub titre: String,
    pub detail: String,
}
fn en_cours(a: &Amonts) -> impl Iterator<Item = &Value> {
    a.liste("alertes", "/alarmes").iter().filter(|x| a_voir(x) && x["active"] == true && alarmes::gravite(texte(x, "severite")) == "critique")
}
pub fn critique(a: &Amonts) -> bool {
    en_cours(a).next().is_some() || dangers(a).any(|(_, _, d)| d.1 == "critique")
}
/// Quelque chose à annoncer : une alarme critique ou l'essai d'un détecteur.
pub fn annonce(a: &Amonts) -> bool {
    critique(a) || dangers(a).any(|(_, _, d)| d.1 == "essai")
}
pub fn critiques(a: &Amonts, r: &Registre) -> Vec<Critique> {
    let detecteurs = dangers(a).filter(|(_, _, d)| matches!(d.1, "critique" | "essai")).map(|(o, depuis, d)| Critique {
        entete: if d.1 == "essai" { "Essai" } else { "Danger" },
        cle: format!("danger:{o}:{}", d.0), chemin: "/securite", depuis, titre: d.2.into(), detail: situer(o, d.3, r),
    });
    detecteurs.chain(en_cours(a).map(|x| {
        let detail: Vec<String> = [alarmes::sujet(x, r), alarmes::mesure(a, x).unwrap_or_default()].into_iter().filter(|t| !t.is_empty()).collect();
        Critique { entete: "Alarme critique", chemin: "/alarmes", cle: format!("{}:{}", texte(x, "regle"), texte(x, "instance")), depuis: x["depuis_ms"].as_i64().unwrap_or(0), titre: texte(x, "description").into(), detail: detail.join(" · ") }
    })).collect()
}

fn des_dangers<'a>(a: &'a Amonts, r: &'a Registre) -> impl Iterator<Item = Element> + 'a {
    dangers(a).filter(|(_, _, d)| d.1 != "essai").map(move |(o, depuis, d)| Element {
        depuis: (depuis > 0).then_some(depuis), objet: Some(o.to_string()),
        ..element(format!("danger:{o}:{}", d.0), "danger", d.1, d.2.into(), situer(o, d.3, r))
    })
}

/// Appareils que le Pi5 a refusés depuis un jour.
fn des_refus(a: &Amonts, maintenant: i64) -> impl Iterator<Item = Element> + '_ {
    a.json("reseau").into_iter().flat_map(move |r| crate::reseau::refuses(r, maintenant)).map(|(id, nom, ts, voulait)| Element {
        depuis: Some(ts), lien: Some("/systeme".into()),
        ..element(format!("reseau:{id}"), "reseau", "moyenne", format!("Appareil inconnu refusé : {nom}"), voulait)
    })
}

/// Pannes lentes : un appareil qui s'écarte de son habitude.
fn des_derives(a: &Amonts, maintenant: i64) -> impl Iterator<Item = Element> {
    derives::appareils(a, maintenant).into_iter().filter(|x| x["etat"] == "derive").map(|x| Element {
        depuis: x["depuis_ts"].as_i64(), lien: Some("/systeme".into()),
        ..element(format!("derive:{}", texte(&x, "id")), "derive", if x["genre"] == "capteur" { "basse" } else { "moyenne" }, format!("{} : à vérifier", texte(&x, "nom")), derives::detail(&x))
    })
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

/// Un détecteur de fumée ou de fuite qui ne marche plus compte plus qu'un capteur ordinaire.
fn detecteur(o: &Objet) -> bool {
    matches!(o.genre.as_str(), "fumee" | "fuite")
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
            if !o.intermittent && (attente..if detecteur(o) { i64::MAX } else { 7 * JOUR }).contains(&(maintenant - depuis)) {
                let gravite = if o.protege || detecteur(o) { "moyenne" } else { "basse" };
                l.push(poser(Element { depuis: Some(depuis), actions: vec!["normal"], ..element(format!("injoignable:{}", o.id), "injoignable", gravite, format!("{} ne répond plus", appellation(o, r)), lieu(o, r)) }));
            }
            continue;
        }
        for (cle, quoi, detail) in [("device_fault", "en panne", "Ce détecteur ne protège plus."), ("end_of_life", "à remplacer", "Ce détecteur arrive en fin de vie.")] {
            if vrai(p, &o.id, cle) == Some(true) {
                l.push(poser(element(format!("{cle}:{}", o.id), "danger", "moyenne", format!("{} : {quoi}", appellation(o, r)), detail.into())));
            }
        }
        let pile = nombre(p, &o.id, "battery_pct").or_else(|| nombre(p, &o.id, "battery"));
        if pile.is_some_and(|x| x < 15.0) || vrai(p, &o.id, "battery_low") == Some(true) {
            let titre = pile.map_or_else(|| format!("{} : pile faible", appellation(o, r)), |x| format!("{} : pile à {} %", appellation(o, r), entier(x)));
            l.push(poser(element(format!("pile:{}", o.id), "pile", if detecteur(o) || pile.is_some_and(|x| x < 5.0) { "moyenne" } else { "basse" }, titre, "À remplacer dans les prochains jours.".into())));
        }
    }
    l
}

/// Liste triée : gravité, puis le plus récent.
pub fn construire(a: &Amonts, c: &Config, r: &Registre, p: &Points, maintenant: i64) -> Vec<Element> {
    let mut l: Vec<Element> = des_dangers(a, r).chain(des_alarmes(a, r)).chain(des_sources(a, maintenant)).chain(des_refus(a, maintenant)).collect();
    // Tout le reste passe par home-rules : muet, il n'apprend plus rien sur les appareils.
    if !a.muette(Source::HomeRules) {
        l.extend(des_automatismes(a, c));
        l.extend(des_derives(a, maintenant));
        l.extend(des_appareils(a, r, p, maintenant));
    }
    l.sort_by_key(|e| (alarmes::rang(e.gravite), std::cmp::Reverse(e.depuis)));
    let mut vus: HashMap<String, ()> = HashMap::new();
    l.retain(|e| e.objet.as_ref().is_none_or(|o| vus.insert(o.clone(), ()).is_none()));
    l
}

/// Éléments de l'écran Sécurité : froid, présence, portes, accès, caméras.
pub fn de_securite(l: &[Element], r: &Registre) -> usize {
    let concerne = |o: &Objet| o.protege || detecteur(o) || matches!(o.genre.as_str(), "presence" | "mouvement" | "acces" | "camera");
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
        assert_eq!(titres, [("Frigo 3 ne répond plus", "moyenne"), ("MPPT 290 (150/35) : à vérifier", "moyenne"), ("Chauffe-eau : automatisme en pause", "moyenne"), ("Présence Bain 3 : pile à 4 %", "moyenne"),
            ("Capteur Chambre 1 ne répond plus", "basse"), ("Entrée ne répond plus", "basse")]);
        assert_eq!(vus[0].2, "Étage 3, Cuisine");
        let alarmes = liste("alarme", |_| ());
        assert_eq!((alarmes[0].0.as_str(), alarmes[0].2.as_str(), alarmes[1].2.as_str()), ("Batterie très basse", "18 %", "Batterie 360 Ah · 84 mV"));
    }

    #[test]
    fn panne_lente() {
        let avec = |etat: &str, age_s: i64| liste("calme", |a| {
            let (mut json, ts) = (a.docs["prevision"].json.clone(), a.docs["prevision"].ts);
            json["derives"] = json!({"ts": ts / 1000 - age_s, "appareils": [{"id": "froid:8", "genre": "froid", "nom": "Frigo 3", "etat": etat, "constat": "consomme 31 % de plus que d’habitude", "cause": "Porte mal fermée.", "action": "Vérifier la porte.", "depuis_ts": ts / 1000 - 86_400}]});
            a.docs.insert("prevision", std::sync::Arc::new(super::super::Doc { json, ts }));
        });
        assert_eq!(avec("derive", 3600), [("Frigo 3 : à vérifier".to_string(), "moyenne", "Consomme 31 % de plus que d’habitude. Vérifier la porte.".to_string())]);
        assert!(avec("normal", 3600).is_empty() && avec("derive", 4 * 86_400).is_empty());
    }

    #[test]
    fn appareil_refuse() {
        let avec = |ferme: bool| liste("calme", |a| {
            let ts = a.docs["valeurs"].ts;
            a.docs.insert("reseau", std::sync::Arc::new(super::super::Doc { ts, json: json!({"ferme": ferme, "appareils": [{"id": "aa", "nom": "Téléphone ou ordinateur", "connu": false, "refuse_ts": ts - 1000, "services": ["Application"]}]}) }));
        });
        assert_eq!(avec(true), [("Appareil inconnu refusé : Téléphone ou ordinateur".to_string(), "moyenne", "Application".to_string())]);
        assert!(avec(false).is_empty());
    }

    #[test]
    fn detecteurs_en_alarme() {
        // Le détecteur de présence de la cantina, devenu détecteur de fumée, puis de fuite.
        let poser = |a: &mut Amonts, cle: &str, valeur: Value| {
            let point = json!({"id": format!("matter:12/{cle}"), "objet": "matter:12", "cle": cle, "nom": cle, "type": "booleen", "nature": "mesure", "maj": "sur_changement", "fraicheur_s": 3600, "source": {}});
            for (doc, liste, v) in [("objets", "", None), ("registre", "/points", Some(point)), ("valeurs", "/valeurs", Some(json!({"point": format!("matter:12/{cle}"), "valeur": valeur, "ts": 1_798_376_300_000_i64, "disponible": true, "qualite": "mesuree"})))] {
                let (mut json, ts) = (a.docs[doc].json.clone(), a.docs[doc].ts);
                let l = json.pointer_mut(liste).unwrap().as_array_mut().unwrap();
                match v {
                    Some(v) => l.push(v),
                    None => l.iter_mut().find(|o| o["id"] == "matter:12").unwrap()["genre"] = if cle == "leak" { "fuite" } else { "fumee" }.into(),
                }
                a.docs.insert(doc, std::sync::Arc::new(super::super::Doc { json, ts }));
            }
        };
        let vus = liste("calme", |a| poser(a, "smoke", json!(true)));
        assert_eq!(vus, [("Fumée détectée".to_string(), "critique", "Cantina, Séjour · Sortez et appelez le 18 ou le 112.".to_string())]);
        assert!(liste("calme", |a| poser(a, "smoke", json!(false))).is_empty());
        assert!(liste("calme", |a| poser(a, "testing", json!(true))).is_empty(), "un essai n'est pas une alarme");
        assert_eq!(liste("calme", |a| poser(a, "leak", json!(true)))[0].0, "Fuite d’eau détectée");
        assert_eq!(liste("calme", |a| poser(a, "device_fault", json!(true)))[0].1, "moyenne");

        let ((mut a, _), c) = (jeu("calme"), essai());
        assert!(!critique(&a));
        poser(&mut a, "testing", json!(true));
        let l = critiques(&a, &registre::construire(&a, &c).unwrap());
        assert!(annonce(&a) && !critique(&a), "un essai s'annonce sans alarme");
        assert_eq!((l.len(), l[0].entete, l[0].titre.as_str()), (1, "Essai", "Essai du détecteur"));
        let (mut a, _) = jeu("calme");
        poser(&mut a, "co", json!(true));
        let l = critiques(&a, &registre::construire(&a, &c).unwrap());
        assert!(critique(&a) && l.len() == 1);
        assert_eq!((l[0].cle.as_str(), l[0].entete, l[0].chemin, l[0].titre.as_str(), l[0].depuis), ("danger:matter:12:co", "Danger", "/securite", "Monoxyde de carbone détecté", 1_798_376_300_000));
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
