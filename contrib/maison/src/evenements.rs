//! Journal de la maison : les événements du socle, en phrases (docs/dashboards/ecrans/07-securite.md § 7). Aucune
//! adresse du réseau n'en sort : seulement la page et le navigateur.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::amont::{encoder, Source};
use crate::horloge::maintenant_ms;
use crate::releves::Maison;
use crate::sujets::registre::{self, Registre};
use crate::sujets::synthese::insecables;
use crate::sujets::texte;
use crate::web::{erreur, Erreur};

const TYPES: [&str; 9] = ["alarme_declenchee", "alarme_acquittee", "alarme_resolue", "changement", "decision", "commande", "relecture", "disponibilite", "note"];
/// Le collecteur garde 30 jours.
pub const JOURS: i64 = 30;

/// D'où part un geste : l'endroit, et le navigateur.
#[derive(Debug, PartialEq)]
pub enum Endroit {
    Ecran(String),
    Page(String),
    Programme,
}
impl Endroit {
    pub fn nom(&self) -> String {
        match self {
            Endroit::Ecran(n) => format!("écran {n}"),
            Endroit::Page(n) => format!("page {n}"),
            Endroit::Programme => "programme".into(),
        }
    }
    /// « depuis l’écran Lumières », « par un programme de la maison »
    pub fn depuis(&self) -> String {
        match self {
            Endroit::Ecran(n) => format!("depuis l’écran {n}"),
            Endroit::Page(n) => format!("depuis la page {n}"),
            Endroit::Programme => "par un programme de la maison".into(),
        }
    }
}

const ECRANS: [(&str, &str); 11] = [("energie", "Énergie"), ("pieces", "Pièces"), ("confort", "Confort"), ("lumieres", "Lumières"), ("securite", "Sécurité"), ("alarmes", "Alarmes"),
    ("appareils", "Appareils"), ("automatismes", "Automatismes"), ("musique", "Musique"), ("systeme", "Système"), ("kiosque", "mural")];
const PAGES: [(&str, &str); 8] = [("toshiba", "Toshiba"), ("alerts", "Alertes"), ("matter", "Matter"), ("tasmota", "Tasmota"), ("bms", "BMS"), ("ats", "Commutateur"), ("settings", "Réglages"), ("visualization", "Synoptique")];

fn endroit(chemin: &str, source: &str, r: Option<&Registre>) -> Endroit {
    let l: Vec<&str> = chemin.split('/').filter(|m| !m.is_empty()).collect();
    let nom = |t: &[(&str, &str)], m: &str| t.iter().find(|x| x.0 == m).map(|x| x.1.to_string());
    match l.as_slice() {
        [] if source == "home-rules" => Endroit::Page("Automatismes".into()),
        [] => Endroit::Ecran("Accueil".into()),
        ["#" | "programmes", ..] => Endroit::Page("Automatismes".into()),
        ["musique"] if chemin.ends_with('/') => Endroit::Page("Musique".into()),
        ["dashboard"] => Endroit::Page("Tableau de bord".into()),
        ["dashboard", p, ..] => Endroit::Page(nom(&PAGES, p).unwrap_or_else(|| (*p).to_string())),
        ["pieces", z, ..] => Endroit::Ecran(r.and_then(|r| r.zones.iter().find(|x| x.id == *z)).map_or_else(|| "Pièces".into(), |z| z.court.clone())),
        [e, ..] => nom(&ECRANS, e).map_or_else(|| Endroit::Page((*e).to_string()), Endroit::Ecran),
    }
}

/// « page /dashboard/toshiba, <adresse>, Safari (macOS) » : l'endroit et le navigateur ; `None` si l'origine n'est pas dite.
pub fn origine(par: &str, source: &str, r: Option<&Registre>) -> Option<(Endroit, Option<String>)> {
    let mut l = par.split(", ").filter(|m| m.parse::<IpAddr>().is_err());
    let lieu = l.next()?;
    let ou = match lieu.strip_prefix("page ") {
        Some(p) => endroit(p, source, r),
        None if lieu == "API" => Endroit::Programme,
        None => return None,
    };
    Some((ou, l.next().map(str::to_string)))
}

fn dire_origine(par: &str, source: &str, r: Option<&Registre>) -> Option<String> {
    let (ou, navigateur) = origine(par, source, r)?;
    Some(match (ou, navigateur) {
        (Endroit::Programme, Some(n)) => format!("programme ({n})"),
        (ou, Some(n)) => format!("{}, {n}", ou.nom()),
        (ou, None) => ou.nom(),
    })
}

/// Retire les parenthèses dont le contenu ne dit rien à l'écran.
pub fn sans_parentheses(t: &str, inutile: impl Fn(&str) -> bool) -> String {
    let (mut r, mut reste) = (String::new(), t);
    while let Some((avant, suite)) = reste.split_once(" (") {
        r.push_str(avant);
        match suite.split_once(')') {
            Some((dedans, apres)) if inutile(dedans) => reste = apres,
            _ => { r.push_str(" ("); reste = suite; }
        }
    }
    r + reste
}

/// « depuis 2026-12-28T08:53:47 » : l'événement porte déjà sa date.
pub fn date_seule(t: &str) -> bool {
    t.starts_with("depuis 20")
}

/// Réglages d'une unité dans les mots de l'écran : « target_temp : 19 → 20 » devient « consigne : 19 → 20 ».
pub fn en_mots(t: &str) -> String {
    const MOTS: [(&str, &str); 14] = [("target_temp", "consigne"), ("power_level", "puissance"), ("preset", "préréglage"), ("budget_w", "budget"), ("start_below_w", "départ sous"), ("settle_min", "attente"), ("temp_low", "relance sous"),
        ("temp_high", "arrêt à"), ("priority", "priorité"), ("fan", "ventilation"), ("swing", "balayage"), ("slots", "créneaux"), ("suspended", "suspension"), ("winter", "hiver")];
    let t = MOTS.iter().fold(t.to_string(), |t, (a, b)| t.replace(&format!("{a} :"), &format!("{b} :")));
    t.replace('\'', "’").lines().collect::<Vec<_>>().join(" ; ")
}

/// « 900 → 900.0 » : la même valeur, écrite autrement.
fn sans_effet(diff: &str) -> bool {
    !diff.is_empty() && diff.lines().all(|l| l.rsplit(" : ").next().and_then(|v| v.split_once(" → ")).is_some_and(|(a, b)| a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-9)))
}

fn phrase(e: &Value) -> Option<String> {
    let message = texte(e, "message");
    let alarme = |mot: &str| {
        let t = message.split_once(" : ").map_or(message, |x| x.1);
        let t = t.split(" — ").next().unwrap_or(t);
        format!("{mot} : {}", t.rsplit_once(", valeur ").map_or(t, |x| x.0))
    };
    Some(match texte(e, "type") {
        "alarme_declenchee" => alarme("Alarme"),
        "alarme_acquittee" => alarme("Alarme vue"),
        "alarme_resolue" => alarme("Alarme terminée"),
        "changement" => {
            let c = &e["changement"];
            if sans_effet(texte(c, "diff")) {
                return None;
            }
            let t = en_mots(&sans_parentheses(texte(c, "resume"), |d| d == texte(c, "cible") || date_seule(d)));
            format!("{} changé : {t}", if c["domaine"] == "automatisme" { "Automatisme" } else { "Réglage" })
        }
        // Le reste peut finir par l'origine du geste : elle se dit à part.
        _ => message.split(" — ").next().unwrap_or(message).split(" (API, ").next().unwrap_or(message).split(" (page ").next().unwrap_or(message).to_string(),
    })
}

/// Événements amont (du plus récent au plus ancien) en phrases ; la durée d'une alarme vient de son déclenchement, s'il est dans la liste.
pub fn en_clair(l: &[Value], r: Option<&Registre>) -> Vec<Value> {
    let cle = |e: &Value| (e["alarme"]["regle"].clone(), e["alarme"]["instance"].clone());
    l.iter().enumerate().filter_map(|(i, e)| {
        let par = e["changement"]["par"].as_str().or_else(|| e["donnees"]["par"].as_str()).or_else(|| e["donnees"]["origine"].as_str());
        let debut = (e["type"] == "alarme_resolue").then(|| l[i + 1..].iter().find(|x| x["type"] == "alarme_declenchee" && cle(x) == cle(e))).flatten();
        let gravite = match texte(e, "severite") { "critique" => "critique", "avertissement" => "haute", _ => "info" };
        let mut t = json!({
            "id": e["id"], "ts": e["ts"], "type": e["type"], "gravite": gravite, "objet": e["appareil"].as_str(), "texte": phrase(e)?,
            "par": par.and_then(|p| dire_origine(p, texte(e, "source"), r)), "duree_ms": debut.and_then(|d| Some(e["ts"].as_i64()? - d["ts"].as_i64()?)),
        });
        insecables(&mut t);
        Some(t)
    }).collect()
}

#[derive(Deserialize)]
pub struct Recherche {
    debut: Option<i64>,
    fin: Option<i64>,
    objet: Option<String>,
    types: Option<String>,
    limite: Option<u32>,
}

/// Du plus récent au plus ancien ; sans période, les dernières 24 h.
pub async fn lister(State(m): State<Arc<Maison>>, Query(q): Query<Recherche>) -> Result<Json<Value>, Erreur> {
    let non = |t: &str| Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, t));
    let ts = maintenant_ms();
    let fin = q.fin.unwrap_or(ts).min(ts);
    let debut = q.debut.unwrap_or(fin - 86_400_000);
    if debut >= fin || debut < ts - (JOURS + 1) * 86_400_000 {
        return non("Période hors du journal gardé.");
    }
    let types = q.types.unwrap_or_else(|| TYPES[..4].join(","));
    if types.split(',').any(|t| !TYPES.contains(&t)) {
        return non("Type d’événement inconnu.");
    }
    let objet = q.objet.map_or_else(String::new, |o| format!("&appareil={}", encoder(&o)));
    let lu = m.amont.lire(Source::HomeRules, &format!("/api/v1/socle/evenements?debut={debut}&fin={fin}&types={types}&limite={}{objet}", q.limite.unwrap_or(200).clamp(1, 1000))).await.map_err(|e| {
        tracing::warn!("événements : {e}");
        erreur(StatusCode::BAD_GATEWAY, "Le journal ne répond pas.")
    })?;
    let r = registre::construire(&m.amonts(), &m.config);
    Ok(Json(en_clair(lu["evenements"].as_array().map_or(&[], Vec::as_slice), r.as_ref()).into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origines_sans_adresse() {
        let f = |par: &str, source: &str| dire_origine(par, source, None);
        assert_eq!(f("page /dashboard/toshiba, 192.0.2.10, Safari (macOS)", "daly-bms-server").as_deref(), Some("page Toshiba, Safari (macOS)"));
        assert_eq!(f("page /, 192.0.2.10, Edge (Windows)", "home-rules").as_deref(), Some("page Automatismes, Edge (Windows)"));
        assert_eq!(f("page /, 192.0.2.10, Edge (Windows)", "").as_deref(), Some("écran Accueil, Edge (Windows)"));
        assert_eq!(f("page /#/automatisme/x, 2001:db8::1", "home-rules").as_deref(), Some("page Automatismes"));
        assert_eq!(f("page /lumieres, 192.0.2.10, Safari (iOS)", "").as_deref(), Some("écran Lumières, Safari (iOS)"));
        assert_eq!(f("API, 192.0.2.10, Python", "home-rules").as_deref(), Some("programme (Python)"));
        assert_eq!(f("non signalé : configuration retenue modifiée sans événement natif", "collecteur"), None);
        assert_eq!(origine("page /confort, 192.0.2.10", "", None).unwrap().0.depuis(), "depuis l’écran Confort");
    }

    #[test]
    fn phrases_des_evenements() {
        let e = |r#type: &str, ts: i64, message: &str, plus: Value| {
            let mut x = json!({"id": format!("x-{ts}"), "ts": ts, "type": r#type, "severite": "avertissement", "source": "daly-bms-server", "message": message});
            x.as_object_mut().unwrap().extend(plus.as_object().unwrap().clone());
            x
        };
        let a = |instance: &str| json!({"alarme": {"regle": "eau", "instance": instance}});
        let l = [
            e("changement", 9, "", json!({"changement": {"domaine": "configuration", "cible": "toshiba:Shorai-33", "diff": "suspension : aucune → jusqu'au créneau suivant (depuis 2026-12-28T08:53:47)",
                "resume": "Shorai-33 : suspension : aucune → jusqu'au créneau suivant (depuis 2026-12-28T08:53:47)", "par": "API, 192.0.2.1, node"}})),
            e("changement", 8, "", json!({"changement": {"domaine": "configuration", "diff": "budget_w : 900 → 900.0\nstart_below_w : 750 → 750.0", "resume": "Règles Toshiba : 2 réglages communs modifiés"}})),
            e("changement", 7, "", json!({"changement": {"domaine": "automatisme", "cible": "annonce", "diff": "x", "resume": "Annonce : batterie basse (annonce) : observation → actif"}})),
            e("alarme_resolue", 6, "Alarme résolue : Chauffe-eau sous 30 °C depuis 3 h", a("")),
            e("alarme_acquittee", 5, "Alarme acquittée : Chauffe-eau sous 30 °C — page /dashboard/alerts, 192.0.2.1, Edge (Windows)", json!({"alarme": {"regle": "eau", "instance": ""}, "donnees": {"par": "page /dashboard/alerts, 192.0.2.1, Edge (Windows)"}})),
            e("alarme_declenchee", 2, "Alarme déclenchée : Chauffe-eau sous 30 °C depuis 3 h, valeur 20.00", a("")),
            e("alarme_declenchee", 1, "Alarme déclenchée : Autre, valeur 1", a("source=x")),
        ];
        let d = en_clair(&l, None);
        let t: Vec<_> = d.iter().map(|x| texte(x, "texte").replace('\u{a0}', " ")).collect();
        assert_eq!(t, ["Réglage changé : Shorai-33 : suspension : aucune → jusqu’au créneau suivant", "Automatisme changé : Annonce : batterie basse : observation → actif",
            "Alarme terminée : Chauffe-eau sous 30 °C depuis 3 h", "Alarme vue : Chauffe-eau sous 30 °C", "Alarme : Chauffe-eau sous 30 °C depuis 3 h", "Alarme : Autre"], "un changement sans effet se tait");
        assert_eq!((&d[2]["duree_ms"], &d[3]["duree_ms"], &d[3]["par"], &d[4]["gravite"]), (&json!(4), &Value::Null, &json!("page Alertes, Edge (Windows)"), &json!("haute")));
        assert!(!json!(d).to_string().contains("192.0"), "aucune adresse ne sort");
    }
}
