//! « Pourquoi ? » : la chaîne qui a mené un appareil à son état, en phrases (docs/dashboards/ecrans/06-appareils.md § 5).
//! Une fonction pure par famille, « documents amont → étapes ». Une étape sans donnée ne s'écrit pas ; rien ne se devine.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::amont::{encoder, Source};
use crate::evenements::{date_seule, en_mots, origine, sans_parentheses, JOURS};
use crate::horloge::{jour, maintenant_ms};
use crate::releves::Maison;
use crate::sujets::registre::{self, Objet, Registre};
use crate::sujets::synthese::insecables;
use crate::sujets::{automatismes, eau, texte, Amonts};
use crate::synthese::{capitale, entier, heure, virgule};
use crate::web::{erreur, interne, Erreur};

const JOUR_MS: i64 = 86_400_000;
/// Une cause précède son effet d'au plus 10 s ; les deux horloges peuvent se croiser de 2 s.
const AVANT_MS: i64 = 10_000;
const APRES_MS: i64 = 2_000;

#[derive(Serialize, Debug, PartialEq)]
pub struct Etape {
    ts: Option<i64>,
    icone: &'static str,
    texte: String,
}
fn etape(ts: &Value, icone: &'static str, texte: impl Into<String>) -> Etape {
    Etape { ts: ts.as_i64(), icone, texte: texte.into() }
}

/// Réponse d'une famille : la fin de la question, les étapes, ce que la maison ne sait pas dire.
struct Reponse {
    question: String,
    etapes: Vec<Etape>,
    note: Option<String>,
}

// ── Climatiseurs et eau chaude ──────────────────────────────────────────────────────────

/// « créneau 00:00 on en relance (sous 16 °C, jusqu’à 18 °C) » → « créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C ».
fn raison_clim(t: &str) -> String {
    let t = t.split(" (").enumerate().fold(String::new(), |r, (i, m)| match (i, m.split_once(')')) {
        (0, _) => m.into(),
        (_, Some((dedans, apres))) if dedans.ends_with("-programme") => r + apres,
        _ => format!("{r} ({m}"),
    });
    let Some((creneau, suite)) = t.strip_prefix("créneau ").and_then(|t| t.split_once(' ')) else { return t };
    let (etat, plus) = suite.split_once(" ; ").map_or((suite, String::new()), |(e, p)| (e, format!(" ; {p}")));
    let dit = match etat {
        "off" => format!("arrêt prévu par le créneau de {creneau}"),
        "on" => format!("marche prévue par le créneau de {creneau}"),
        "on sans relance" => format!("créneau de {creneau}, pas de relance : la pièce est à la température voulue"),
        e => format!("créneau de {creneau}, {}", e.strip_prefix("on en relance (").and_then(|x| x.strip_suffix(')')).map_or_else(|| e.trim_start_matches("on ").to_string(), |x| format!("relance {x}"))),
    };
    dit + &plus
}

/// « chauffage Éco 50 %, 20 °C » : réglages d'une unité, nommés comme sur l'écran.
fn reglage(v: &Value) -> String {
    let mode = match texte(v, "mode") { "heat" => "chauffage", "cool" => "refroidissement", "dry" => "séchage", "fan_only" => "ventilation", "heat_cool" => "automatique", _ => "" };
    let preset = match texte(v, "preset") { "eco" => "Éco", "standard" => "Standard", "hi_power" => "Fort", "eight_deg" => "Hors gel", p => p };
    let niveau = v["power_level"].as_f64().or_else(|| v["pwr_level"].as_f64()).map(|n| format!("{} %", entier(n))).unwrap_or_default();
    let tete = [mode, preset, &niveau].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    let consigne = v["target_temp"].as_f64().map(|t| format!("{}{} °C", if tete.is_empty() { "consigne " } else { "" }, entier(t))).unwrap_or_default();
    [tete, consigne].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")
}

fn commande(c: &Value) -> Option<Etape> {
    let charge = &c["donnees"]["charge"];
    let dit = if charge["power"] == false { "arrêt".to_string() } else { reglage(charge) };
    let ou = c["donnees"]["origine"].as_str().and_then(|p| origine(p, texte(c, "source"), None)).map_or_else(String::new, |x| format!(" {}", x.0.depuis()));
    (!c.is_null()).then(|| etape(&c["ts"], "power", format!("Commande envoyée{ou}{}.", if dit.is_empty() { dit } else { format!(" : {dit}") })))
}

fn relecture(r: &Value, qui: &str) -> Option<Etape> {
    let s = r["donnees"]["delai_ms"].as_f64().map(|ms| virgule(ms / 1000.0));
    Some(match r["donnees"]["conforme"].as_bool()? {
        true => etape(&r["ts"], "check", s.map_or_else(|| format!("{qui} a confirmé."), |s| format!("{qui} a confirmé en {s} s."))),
        false => etape(&r["ts"], "triangle-alert", format!("{qui} n’a pas confirmé.")),
    })
}

/// Un réglage changé moins de 24 h avant.
fn changement(c: &Value, instant: i64) -> Option<Etape> {
    let (ts, x) = (c["ts"].as_i64()?, &c["changement"]);
    let ou = x["par"].as_str().and_then(|p| origine(p, texte(c, "source"), None)).map_or_else(String::new, |o| format!(" {}", o.0.depuis()));
    let diff = sans_parentheses(texte(x, "diff"), date_seule);
    (instant - ts < JOUR_MS && !diff.is_empty()).then(|| etape(&c["ts"], "hand", format!("Réglage changé{ou} : {}.", en_mots(&diff))))
}

/// D'après le contexte des traces du collecteur ; `regle` : mesure la plus proche de l'instant.
fn clim(x: &Value, instant: i64) -> Vec<Etape> {
    let (dr, er, dh) = (&x["decision_regle"], &x["etat_regle"], &x["decision_home_rules"]);
    let regle = if dr["donnees"]["room_temp_c"].is_number() { dr } else { er };
    let etat = if er["donnees"].is_object() { er } else { dr };
    let d = &regle["donnees"];
    let mut l = vec![];
    if let Some(t) = d["room_temp_c"].as_f64() {
        l.push(etape(&regle["ts"], "thermometer", format!("La pièce était à {} °C{}.", virgule(t), if d["room_src"] == "unité" { ", d’après l’unité" } else { "" })));
    }
    if let Some(r) = dh["donnees"]["raison"].as_str().filter(|r| !r.is_empty()) {
        l.push(etape(&dh["ts"], "workflow", format!("L’automatisme a décidé : {}.", raison_clim(r))));
        let v = &dh["donnees"]["valeur"];
        let voulu = if v["action"] == "off" { "arrêt".into() } else { reglage(v) };
        if !voulu.is_empty() {
            l.push(etape(&dh["ts"], "gauge", format!("Demandé : {voulu}.")));
        }
    }
    if let (Some(w), Some(b)) = (d["avg15_w"].as_f64(), d["budget_w"].as_f64()) {
        l.push(etape(&regle["ts"], "zap", format!("Unité extérieure : {} W en moyenne, pour {} W permis.", entier(w), entier(b))));
    }
    if etat["donnees"]["shed"] == true {
        l.push(etape(&etat["ts"], "pause", "Mise en attente : le budget était atteint."));
    }
    match etat["donnees"]["suspended"].as_str() {
        Some("manual") => l.push(etape(&etat["ts"], "hand", "Réglage manuel en cours, sans fin prévue.")),
        Some(_) => l.push(etape(&etat["ts"], "hand", etat["donnees"]["until"].as_str().map_or("Réglage manuel en cours, jusqu’au prochain créneau.".into(), |u| format!("Réglage manuel en cours, jusqu’au créneau de {u}.")))),
        None => {}
    }
    l.extend(commande(&x["commande"]));
    l.extend(relecture(&x["relecture"], "Le climatiseur"));
    l.extend(changement(&x["changement"], instant));
    l
}

/// `present` : document `eau`, seulement si la question porte sur maintenant.
fn chaude(x: &Value, present: Option<&Value>, instant: i64) -> Vec<Etape> {
    let dh = &x["decision_home_rules"];
    let mut l = vec![];
    match (dh["donnees"]["raison"].as_str().filter(|r| !r.is_empty()), present) {
        // La phrase du moment connaît les seuils et le prochain créneau.
        (r, Some(e)) if e["raison"].is_string() => l.push(Etape { ts: dh["ts"].as_i64().filter(|_| r.is_some()).or(e["lu_ts"].as_i64()), icone: "workflow", texte: texte(e, "raison").into() }),
        (Some(r), _) => l.push(etape(&dh["ts"], "workflow", eau::phrase(r, None, None, None))),
        _ => {}
    }
    let mode = match texte(&dh["donnees"], "valeur") { "VACATION" => "en veille", "HEAT_PUMP" => "pompe à chaleur", "TURBO" => "turbo", _ => "" };
    if !mode.is_empty() {
        l.push(etape(&dh["ts"], "gauge", format!("Demandé : {mode}.")));
    }
    l.extend(commande(&x["commande"]));
    l.extend(relecture(&x["relecture"], "Le chauffe-eau"));
    l.extend(changement(&x["changement"], instant));
    l
}

/// Micro-onduleurs : leur relais n'a pas de trace, son état et sa raison viennent du sujet `reseaux`.
fn micro(m: &Value) -> Vec<Etape> {
    let hz = |k: &str| m[k].as_f64().map(virgule);
    let texte = match (m["en_service"].as_bool(), m["coupee_par"].as_str()) {
        (Some(true), _) => hz("frequence_hz").map_or("En marche.".into(), |f| format!("En marche : fréquence normale ({f} Hz).")),
        (Some(false), Some("batterie pleine")) => "Coupés : la batterie est pleine.".into(),
        (Some(false), _) => format!("Coupés : fréquence trop haute{}.", match (hz("frequence_hz"), hz("seuil_hz")) { (Some(f), Some(s)) => format!(" ({f} Hz, seuil {s} Hz)"), _ => String::new() }),
        _ => return vec![],
    };
    vec![Etape { ts: None, icone: "zap", texte }]
}

// ── Lampes, prises, enceinte ────────────────────────────────────────────────────────────

/// Commande de ces écrans ou entrée du journal des automatismes qui a causé le changement.
struct Geste<'a> {
    commande: Option<&'a Value>,
    journal: Option<&'a Value>,
}

/// La plus proche avant `ts`, entre les commandes de ces écrans et les actions envoyées par les automatismes.
fn cause<'a>(objet: &str, ts: i64, commandes: &'a [Value], journal: &'a [Value]) -> Geste<'a> {
    let pres = |x: &&Value| x["ts"].as_i64().is_some_and(|t| t >= ts - AVANT_MS && t <= ts + APRES_MS);
    // Le changement se voit parfois avant que la commande soit close : seule une commande refusée ne l'a pas causé.
    let c = commandes.iter().filter(|c| c["etat"] != "refusee").filter(pres).max_by_key(|c| c["ts"].as_i64());
    let agit = |x: &&Value| x["actions"].as_array().is_some_and(|l| l.iter().any(|a| a["objet"] == objet && a["decision"] == "envoyee"));
    let j = journal.iter().filter(agit).filter(pres).max_by_key(|x| x["ts"].as_i64());
    // Home-rules note aussi une commande venue d'ici : l'écran est la vraie cause.
    match (c, j) {
        (Some(c), Some(j)) if j["ts"].as_i64() > c["ts"].as_i64() => Geste { commande: None, journal: Some(j) },
        (Some(c), _) => Geste { commande: Some(c), journal: None },
        (None, j) => Geste { commande: None, journal: j },
    }
}

/// Ce qui a déclenché un automatisme ; `None` : le programme a décidé seul.
fn declencheur(d: &Value, r: &Registre) -> Option<(&'static str, String)> {
    let o = r.objets.iter().find(|o| o.id == texte(d, "objet_id"));
    let nom = o.map_or("Un bouton", |o| o.court.as_str());
    let lieu = o.and_then(|o| r.zones.iter().find(|z| Some(&z.id) == o.lieu.as_ref())).map_or(nom, |z| z.court.as_str());
    Some(match (texte(d, "type"), texte(d, "geste"), texte(d, "cle")) {
        ("evenement", "appui", _) => ("hand", format!("{nom} : un appui.")),
        ("evenement", "double_appui", _) => ("hand", format!("{nom} : double appui.")),
        ("evenement", "appui_long", _) => ("hand", format!("{nom} : appui long.")),
        ("evenement", "rotation_horaire" | "rotation_antihoraire", _) => ("hand", format!("{nom} : tournée.")),
        ("evenement", ..) => ("hand", format!("{nom} : un geste.")),
        ("etat", _, "occupied") if d["valeur"] == true => ("footprints", format!("Quelqu’un est entré : {lieu}.")),
        ("etat", _, "occupied") => ("footprints", format!("Plus personne : {lieu}.")),
        ("etat", _, "motion") => ("door-closed", format!("{nom} a bougé.")),
        ("heure", ..) => ("clock-3", format!("Heure prévue : {}.", texte(d, "a"))),
        ("soleil", ..) => {
            let quoi = if texte(d, "evenement") == "lever" { "lever" } else { "coucher" };
            ("sun", match d["decalage_min"].as_i64().unwrap_or(0) {
                0 => format!("{} du soleil.", capitale(quoi)),
                n => format!("{} min {} le {quoi} du soleil.", n.abs(), if n < 0 { "avant" } else { "après" }),
            })
        }
        _ => return None,
    })
}

/// `change` : dernier changement d'état avant l'instant, et sa date.
fn geste(o: &Objet, change: Option<(bool, i64)>, g: &Geste, a: &Amonts, r: &Registre) -> (Vec<Etape>, Option<String>) {
    let Some((marche, ts)) = change else { return (vec![], Some("Aucun changement dans les 14 derniers jours.".into())) };
    let (qui, fait, icone) = match (o.genre.as_str(), marche) {
        ("lampe", true) => ("La lampe", "Allumée", "lightbulb"),
        ("lampe", false) => ("La lampe", "Éteinte", "lightbulb"),
        ("enceinte", true) => ("L’enceinte", "Lancée", "play"),
        ("enceinte", false) => ("L’enceinte", "Arrêtée", "pause"),
        (_, true) => ("La prise", "Mise en marche", "power"),
        (_, false) => ("La prise", "Coupée", "power"),
    };
    let fini = |depart: &Value| {
        let s = (ts - depart.as_i64().unwrap_or(ts)).max(0) as f64 / 1000.0;
        Etape { ts: Some(ts), icone: "check", texte: format!("{qui} a répondu{}.", if s >= 0.1 { format!(" en {} s", virgule(s)) } else { String::new() }) }
    };
    if let Some(c) = g.commande {
        let ou = origine(texte(c, "par"), "", Some(r)).map_or_else(String::new, |x| format!(" {}", x.0.depuis()));
        return (vec![etape(&c["ts"], "hand", format!("{fait}{ou}.")), fini(&c["ts"])], None);
    }
    if let Some(j) = g.journal {
        let id = texte(j, "automatisme");
        let nom = a.liste("automatismes", "/automatismes").iter().find(|x| x["id"] == id).map_or(id, |x| automatismes::nom_court(texte(x, "nom")));
        let depart = declencheur(&j["declencheur"], r);
        let genre = if depart.is_some() { "L’automatisme" } else { "Le programme" };
        let mut l: Vec<Etape> = depart.into_iter().map(|(icone, t)| etape(&j["ts"], icone, t)).collect();
        l.push(etape(&j["ts"], "workflow", format!("{genre} « {nom} » l’a demandé.")));
        l.push(fini(&j["ts"]));
        return (l, None);
    }
    let note = if o.genre == "enceinte" { "L’origine n’est pas enregistrée.".into() } else { format!("{fait} à la main ou par un appareil Matter. L’origine n’est pas enregistrée.") };
    (vec![Etape { ts: Some(ts), icone, texte: format!("{fait}.") }], Some(note))
}

// ── Question ────────────────────────────────────────────────────────────────────────────

/// Verbe de la question, au présent ou à l'imparfait. `mode` : celui d'un climatiseur.
fn question(genre: &str, marche: Option<bool>, mode: &str, passe: Option<&str>) -> String {
    let (present, imparfait) = match (genre, marche, mode) {
        (_, None, _) => return passe.map_or("Que s’est-il passé ?".into(), |t| format!("Que s’est-il passé vers {t} ?")),
        ("clim", Some(true), "heat") => ("chauffe-t-elle", "chauffait-elle"),
        ("clim", Some(true), "cool") => ("refroidit-elle", "refroidissait-elle"),
        ("clim", Some(true), "dry") => ("assèche-t-elle", "asséchait-elle"),
        ("clim", Some(false), _) => ("est-elle arrêtée", "était-elle arrêtée"),
        ("eau", Some(true), _) => ("l’eau chauffe-t-elle", "l’eau chauffait-elle"),
        ("eau", Some(false), _) => ("l’eau ne chauffe-t-elle pas", "l’eau ne chauffait-elle pas"),
        ("lampe", Some(true), _) => ("est-elle allumée", "était-elle allumée"),
        ("lampe", Some(false), _) => ("est-elle éteinte", "était-elle éteinte"),
        ("enceinte", Some(true), _) => ("joue-t-elle", "jouait-elle"),
        ("enceinte", Some(false), _) => ("ne joue-t-elle pas", "ne jouait-elle pas"),
        ("micro", Some(true), _) => ("sont-ils en marche", "étaient-ils en marche"),
        ("micro", Some(false), _) => ("sont-ils coupés", "étaient-ils coupés"),
        ("prise", Some(false), _) => ("est-elle coupée", "était-elle coupée"),
        _ => ("est-elle en marche", "était-elle en marche"),
    };
    match passe {
        Some(t) => format!("Pourquoi {imparfait} à {t} ?"),
        None => format!("Pourquoi {present} ?"),
    }
}

// ── Route ───────────────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct Demande {
    objet: String,
    instant: Option<i64>,
}

/// Valeur d'une série à cet instant.
async fn a_l_instant(m: &Maison, a: &Amonts, point: &str, instant: i64) -> Option<f64> {
    let serie = a.liste("registre", "/points").iter().find(|p| p["id"] == point)?["source"]["serie"].as_str()?;
    let r = m.amont.lire(Source::Daly, &format!("/api/v1/query?query={}&time={}", encoder(serie), instant / 1000)).await.ok()?;
    r["data"]["result"][0]["value"][1].as_str()?.parse().ok()
}

fn amont(e: &str) -> Erreur {
    tracing::warn!("pourquoi : {e}");
    erreur(StatusCode::BAD_GATEWAY, "Le journal ne répond pas.")
}

async fn contexte(m: &Maison, objet: &str, instant: i64) -> Result<Value, Erreur> {
    let r = m.amont.lire(Source::HomeRules, &format!("/api/v1/socle/traces?appareil={}&instant={instant}&avant_min=1&apres_min=1", encoder(objet))).await.map_err(|e| amont(&e))?;
    Ok(r["contexte"].clone())
}

/// Marche demandée d'un appareil commandé en direct : dernier changement avant l'instant, puis sa cause.
async fn direct(m: &Maison, a: &Amonts, r: &Registre, o: &Objet, instant: i64, passe: Option<&str>) -> Result<Reponse, Erreur> {
    let cle = if o.genre == "enceinte" { "lecture" } else { "on" };
    let h = m.amont.lire(Source::HomeRules, &format!("/api/historique?objet={}&cle={cle}&fin={instant}&limite=1", encoder(&o.id))).await.map_err(|e| amont(&e))?;
    let change = h["valeurs"].as_array().and_then(|l| l.iter().filter_map(|v| Some((v["valeur"].as_bool()?, v["ts"].as_i64()?))).max_by_key(|x| x.1));
    let ts = change.map_or(instant, |x| x.1);
    let (id, de, a_) = (o.id.clone(), ts - AVANT_MS, ts + APRES_MS);
    let commandes = m.base.faire(move |c| {
        let mut q = c.prepare("SELECT ts, par, etat FROM commande WHERE objet = ?1 AND ts BETWEEN ?2 AND ?3")?;
        let l = q.query_map(rusqlite::params![id, de, a_], |l| Ok(json!({"ts": l.get::<_, i64>(0)?, "par": l.get::<_, String>(1)?, "etat": l.get::<_, String>(2)?})))?;
        l.collect::<rusqlite::Result<Vec<_>>>()
    }).await.map_err(interne)?;
    let journal = m.amont.lire(Source::HomeRules, &format!("/api/journal?limite=200&debut={de}&fin={a_}")).await.map_err(|e| amont(&e))?;
    let g = cause(&o.id, ts, &commandes, journal.as_array().map_or(&[], Vec::as_slice));
    let (etapes, note) = geste(o, change, &g, a, r);
    Ok(Reponse { question: question(&o.genre, change.map(|x| x.0), "", passe), etapes, note })
}

pub async fn expliquer(State(m): State<Arc<Maison>>, Query(q): Query<Demande>) -> Result<Json<Value>, Erreur> {
    let maintenant = maintenant_ms();
    let instant = q.instant.unwrap_or(maintenant);
    if instant > maintenant + 60_000 || instant < maintenant - JOURS * JOUR_MS {
        return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, "Un moment des 30 derniers jours est attendu."));
    }
    let a = m.amonts();
    let r = registre::construire(&a, &m.config).ok_or_else(|| erreur(StatusCode::SERVICE_UNAVAILABLE, "Les appareils ne sont pas encore connus."))?;
    let o = r.objets.iter().find(|o| o.id == q.objet).ok_or_else(|| erreur(StatusCode::NOT_FOUND, "Cet appareil n’est plus dans la maison."))?;
    let ancien = maintenant - instant > 90_000;
    let quand = ancien.then(|| if jour(instant) == jour(maintenant) { heure(instant / 1000) } else { format!("{} le {}", heure(instant / 1000), crate::horloge::local(instant).format("%d/%m")) });
    let passe = quand.as_deref();
    let sujet = |s| crate::sujets::construire(s, &a, &m.config, maintenant).unwrap_or(Value::Null);
    let vide = || Some("La maison n’a pas gardé de trace pour ce moment.".to_string());
    let mut rep = match (o.id.as_str(), o.genre.as_str()) {
        ("deye:relais", _) => {
            let x = sujet("reseaux")["micro"].clone();
            let l = if ancien { vec![] } else { micro(&x) };
            Reponse { question: question("micro", x["en_service"].as_bool().filter(|_| !ancien), "", passe), note: l.is_empty().then(vide).flatten(), etapes: l }
        }
        (id, "clim") => {
            let x = contexte(&m, id, instant).await?;
            let present = sujet("clim")["unites"].as_array().and_then(|l| l.iter().find(|u| u["id"] == id)).cloned().unwrap_or(Value::Null);
            let (marche, mode) = if ancien {
                let voulu = &x["decision_home_rules"]["donnees"]["valeur"];
                (a_l_instant(&m, &a, &format!("{id}/power"), instant).await.map(|v| v >= 0.5), texte(voulu, "mode").to_string())
            } else {
                (present["marche"].as_bool(), texte(&present, "mode").to_string())
            };
            let l = clim(&x, instant);
            Reponse { question: question("clim", marche, &mode, passe), note: l.is_empty().then(vide).flatten(), etapes: l }
        }
        (eau::ID, _) => {
            let (x, e) = (contexte(&m, eau::ID, instant).await?, sujet("eau"));
            let w = if ancien { a_l_instant(&m, &a, &format!("{}/power_w", eau::ID), instant).await } else { e["puissance_w"].as_f64() };
            let l = chaude(&x, (!ancien).then_some(&e), instant);
            Reponse { question: question("eau", w.map(|w| w >= 150.0), "", passe), note: l.is_empty().then(vide).flatten(), etapes: l }
        }
        (_, "lampe" | "prise" | "enceinte") if o.id.starts_with("matter:") || o.genre == "enceinte" => direct(&m, &a, &r, o, instant, passe).await?,
        _ => return Err(erreur(StatusCode::UNPROCESSABLE_ENTITY, "Rien à expliquer pour cet appareil.")),
    };
    // Une chaîne se lit dans le temps ; à la même heure, l'ordre des causes reste.
    rep.etapes.sort_by_key(|e| e.ts.unwrap_or(i64::MAX));
    let mut d = json!({"objet": o.id, "instant": instant, "question": rep.question, "etapes": rep.etapes, "note": rep.note});
    insecables(&mut d);
    Ok(Json(d))
}

#[cfg(test)]
#[path = "pourquoi_essais.rs"]
mod tests;
