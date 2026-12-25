//! Bilan d'une période tiré du journal : `GET /api/bilan` (section « Automatismes » du rapport
//! du soir de daly-bms-server) et verdict d'observation des brouillons de l'IA (page
//! Automatismes). Lecture seule du journal.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

/// Une exécution du journal, résumée (`Journal::lignes_bilan`).
#[derive(Debug, Clone)]
pub struct Ligne {
    pub ts: i64,
    pub automatisme: String,
    pub mode: String,
    pub type_declencheur: Option<String>,
    /// `sortie.ecart` d'une table comparée à energy-manager.
    pub ecart: Option<bool>,
    pub actions: Value,
    pub erreur: Option<String>,
    pub note: Option<String>,
}

/// Compte d'un automatisme sur la période.
#[derive(Debug, Default, Clone, Serialize, PartialEq)]
pub struct Stats {
    /// Évaluations (hors décisions publiées et alertes).
    pub evaluations: u64,
    /// Changements de décision publiés (programmes prioritaires).
    pub decisions: u64,
    /// Évaluations comparées à energy-manager (`sortie.ecart` présent) et écarts parmi elles.
    pub comparaisons: u64,
    pub ecarts: u64,
    /// Commandes par décision : `envoyee`, `observation`, `deja` (déjà dans l'état demandé),
    /// `indisponible` (objet indisponible), `refusee`, `erreur`.
    pub actions: BTreeMap<String, u64>,
    /// Messages par décision (`envoyee`, `observation`, `erreur`).
    pub notifications: BTreeMap<String, u64>,
    pub erreurs: u64,
    /// Textes des alertes (décision non publiée, rétablie, erreur, suspension).
    pub alertes: Vec<String>,
    pub derniere_ms: Option<i64>,
}

impl Stats {
    fn n(m: &BTreeMap<String, u64>, k: &str) -> u64 {
        m.get(k).copied().unwrap_or(0)
    }
}

/// Clé d'une action ou d'un message : sa décision, `ignoree` précisée par sa raison.
fn cle(a: &Value) -> String {
    let d = a.get("decision").and_then(Value::as_str).unwrap_or("inconnue");
    if d == "ignoree" {
        let r = a.get("raison").and_then(Value::as_str).unwrap_or("");
        if r.contains("indisponible") {
            return "indisponible".into();
        }
        if r.contains("déjà") {
            return "deja".into();
        }
    }
    d.to_string()
}

/// Compte par automatisme.
pub fn stats(lignes: &[Ligne]) -> BTreeMap<String, Stats> {
    let mut m: BTreeMap<String, Stats> = BTreeMap::new();
    for l in lignes {
        let s = m.entry(l.automatisme.clone()).or_default();
        s.derniere_ms = Some(s.derniere_ms.map_or(l.ts, |t| t.max(l.ts)));
        match l.type_declencheur.as_deref() {
            Some("alerte") => {
                s.alertes.push(l.note.clone().unwrap_or_default());
                continue;
            }
            Some("decision") => {
                s.decisions += 1;
                continue;
            }
            _ => {}
        }
        s.evaluations += 1;
        if let Some(e) = l.ecart {
            s.comparaisons += 1;
            s.ecarts += u64::from(e);
        }
        s.erreurs += u64::from(l.erreur.is_some());
        for a in l.actions.as_array().into_iter().flatten() {
            let carte = if a.get("notification").is_some() { &mut s.notifications } else { &mut s.actions };
            *carte.entry(cle(a)).or_default() += 1;
        }
    }
    m
}

/// Verdict d'observation d'un brouillon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Évalué en observation, sans erreur, refus ni objet indisponible.
    Pret,
    /// Pas encore déclenché.
    AObserver,
    /// Erreur, refus ou objet indisponible pendant l'observation.
    ARevoir,
}

pub fn verdict(s: &Stats) -> (Verdict, String) {
    let erreurs = s.erreurs + Stats::n(&s.actions, "erreur") + Stats::n(&s.notifications, "erreur");
    let refusees = Stats::n(&s.actions, "refusee");
    let indisponibles = Stats::n(&s.actions, "indisponible");
    let commandes: u64 = s.actions.values().sum();
    if erreurs > 0 {
        return (Verdict::ARevoir, format!("{erreurs} erreur(s) pendant l'observation"));
    }
    if refusees > 0 {
        return (Verdict::ARevoir, format!("{refusees} commande(s) refusée(s) par les garde-fous"));
    }
    if indisponibles > 0 {
        return (Verdict::ARevoir, format!("objet indisponible pour {indisponibles} commande(s) sur {commandes}"));
    }
    if s.evaluations == 0 {
        return (Verdict::AObserver, "pas encore déclenché : vérifié par ses cas de test seulement".into());
    }
    let notees = Stats::n(&s.actions, "observation") + Stats::n(&s.notifications, "observation");
    (
        Verdict::Pret,
        format!("{} évaluation(s) en observation, {notees} commande(s) ou message(s) notés, sans erreur, refus ni objet indisponible", s.evaluations),
    )
}

/// Automatisme vu par le bilan.
pub struct Fiche {
    pub id: String,
    pub etat: String,
    pub prioritaire: bool,
    /// Brouillon de l'IA : son verdict sur toute son observation.
    pub verdict: Option<(Verdict, String)>,
}

/// `&`, `<`, `>` échappés : le rapport part sur Telegram en HTML.
fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn court(id: &str) -> &str {
    id.strip_suffix("-programme").unwrap_or(id)
}

fn pluriel(n: u64, mot: &str) -> String {
    if n > 1 {
        format!("{n} {mot}s")
    } else {
        format!("{n} {mot}")
    }
}

/// Section « Automatismes » du rapport du soir (texte HTML de Telegram, une ligne par sujet).
pub fn texte(fiches: &[Fiche], st: &BTreeMap<String, Stats>) -> String {
    let actifs = fiches.iter().filter(|f| f.etat == "actif").count();
    let observation = fiches.iter().filter(|f| f.etat == "observation").count();
    let mut out = format!("🤖 Automatismes : {actifs} actifs, {observation} en observation\n");
    let vide = Stats::default();
    for f in fiches.iter().filter(|f| f.prioritaire && f.etat == "actif") {
        let s = st.get(&f.id).unwrap_or(&vide);
        let mut l = format!("· {} : {} publiée", html(court(&f.id)), pluriel(s.decisions, "décision"));
        if s.decisions > 1 {
            l.push('s');
        }
        if s.comparaisons > 0 {
            l.push_str(&format!(", {} sur {} comparaisons", pluriel(s.ecarts, "écart"), s.comparaisons));
        }
        if s.evaluations == 0 && s.decisions == 0 {
            l = format!("· ⚠️ {} : aucune évaluation", html(court(&f.id)));
        }
        out.push_str(&l);
        out.push('\n');
    }
    let actifs_ids: Vec<&str> = fiches.iter().filter(|f| f.etat == "actif").map(|f| f.id.as_str()).collect();
    let somme = |carte: fn(&Stats) -> &BTreeMap<String, u64>, k: &str| -> u64 {
        actifs_ids.iter().filter_map(|id| st.get(*id)).map(|s| Stats::n(carte(s), k)).sum()
    };
    let (envoyees, deja, indispo, refusees) =
        (somme(|s| &s.actions, "envoyee"), somme(|s| &s.actions, "deja"), somme(|s| &s.actions, "indisponible"), somme(|s| &s.actions, "refusee"));
    let mut l = format!("· Commandes : {} envoyée", envoyees);
    if envoyees > 1 {
        l.push('s');
    }
    if deja > 0 {
        l.push_str(&format!(", {deja} déjà dans l'état demandé"));
    }
    if indispo > 0 {
        l.push_str(&format!(", ⚠️ {indispo} objet indisponible"));
    }
    if refusees > 0 {
        l.push_str(&format!(", ⚠️ {} refusée{}", refusees, if refusees > 1 { "s" } else { "" }));
    }
    out.push_str(&l);
    out.push('\n');
    let messages = somme(|s| &s.notifications, "envoyee");
    out.push_str(&format!("· Messages : {} envoyé{}\n", messages, if messages > 1 { "s" } else { "" }));
    let erreurs: Vec<String> = fiches
        .iter()
        .filter(|f| f.etat != "inactif")
        .filter_map(|f| st.get(&f.id).filter(|s| s.erreurs > 0).map(|s| format!("{} ({})", html(court(&f.id)), s.erreurs)))
        .collect();
    if !erreurs.is_empty() {
        out.push_str(&format!("· ⚠️ Erreurs : {}\n", erreurs.join(", ")));
    }
    let alertes: Vec<String> = st.iter().flat_map(|(id, s)| s.alertes.iter().map(move |a| format!("{} : {}", court(id), a))).collect();
    if !alertes.is_empty() {
        let premieres: Vec<String> = alertes.iter().take(3).map(|a| html(a)).collect();
        let reste = if alertes.len() > 3 { format!(" (et {} autres)", alertes.len() - 3) } else { String::new() };
        out.push_str(&format!("· ⚠️ Alertes : {}{reste}\n", premieres.join(" ; ")));
    }
    let groupe = |v: Verdict| -> Vec<&Fiche> { fiches.iter().filter(|f| f.verdict.as_ref().is_some_and(|(x, _)| *x == v)).collect() };
    let (prets, a_revoir, a_observer) = (groupe(Verdict::Pret), groupe(Verdict::ARevoir), groupe(Verdict::AObserver));
    if !(prets.is_empty() && a_revoir.is_empty() && a_observer.is_empty()) {
        let mut parts = Vec::new();
        if !prets.is_empty() {
            parts.push(format!("prêts à activer : {}", prets.iter().map(|f| html(&f.id)).collect::<Vec<_>>().join(", ")));
        }
        if !a_revoir.is_empty() {
            parts.push(format!(
                "à revoir : {}",
                a_revoir.iter().map(|f| format!("{} ({})", html(&f.id), html(&f.verdict.as_ref().map(|v| v.1.clone()).unwrap_or_default()))).collect::<Vec<_>>().join(", ")
            ));
        }
        if !a_observer.is_empty() {
            parts.push(format!("pas encore déclenchés : {}", a_observer.iter().map(|f| html(&f.id)).collect::<Vec<_>>().join(", ")));
        }
        out.push_str(&format!("· Brouillons : {}\n", parts.join(" ; ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ligne(aut: &str, typ: &str, ecart: Option<bool>, actions: Value, erreur: Option<&str>) -> Ligne {
        Ligne {
            ts: 1,
            automatisme: aut.into(),
            mode: "actif".into(),
            type_declencheur: Some(typ.into()),
            ecart,
            actions,
            erreur: erreur.map(Into::into),
            note: Some("décision Shorai-32 non publiée depuis 8 min".into()),
        }
    }

    #[test]
    fn compte_par_automatisme() {
        let l = vec![
            ligne("ce", "table", Some(false), json!([]), None),
            ligne("ce", "table", Some(true), json!([]), None),
            ligne("ce", "decision", None, json!([]), None),
            ligne("ce", "alerte", None, json!([]), None),
            ligne("l", "etat", None, json!([
                {"action": "on", "decision": "envoyee"},
                {"action": "on", "decision": "ignoree", "raison": "déjà dans l'état demandé"},
                {"action": "on", "decision": "ignoree", "raison": "objet indisponible : commande non envoyée"},
                {"notification": "🧺", "decision": "envoyee"}
            ]), Some("x")),
        ];
        let s = stats(&l);
        let ce = &s["ce"];
        assert_eq!((ce.evaluations, ce.decisions, ce.comparaisons, ce.ecarts, ce.alertes.len()), (2, 1, 2, 1, 1));
        let la = &s["l"];
        assert_eq!(la.actions, BTreeMap::from([("deja".into(), 1), ("envoyee".into(), 1), ("indisponible".into(), 1)]));
        assert_eq!(la.notifications, BTreeMap::from([("envoyee".into(), 1)]));
        assert_eq!(la.erreurs, 1);
    }

    #[test]
    fn verdicts() {
        let s = |l: Vec<Ligne>| stats(&l).remove("b").unwrap_or_default();
        assert_eq!(verdict(&Stats::default()).0, Verdict::AObserver);
        let pret = s(vec![ligne("b", "etat", None, json!([{"action": "off", "decision": "observation"}]), None)]);
        assert_eq!(verdict(&pret).0, Verdict::Pret);
        let indispo = s(vec![
            ligne("b", "etat", None, json!([{"action": "on", "decision": "ignoree", "raison": "objet indisponible : commande non envoyée"}]), None),
            ligne("b", "etat", None, json!([{"action": "off", "decision": "observation"}]), None),
        ]);
        assert_eq!(verdict(&indispo), (Verdict::ARevoir, "objet indisponible pour 1 commande(s) sur 2".to_string()));
        let erreur = s(vec![ligne("b", "etat", None, json!([]), Some("e"))]);
        assert_eq!(verdict(&erreur).0, Verdict::ARevoir);
        let refus = s(vec![ligne("b", "etat", None, json!([{"action": "on", "decision": "refusee"}]), None)]);
        assert_eq!(verdict(&refus).0, Verdict::ARevoir);
        let deja = s(vec![ligne("b", "etat", None, json!([{"action": "on", "decision": "ignoree", "raison": "déjà dans l'état demandé"}]), None)]);
        assert_eq!(verdict(&deja).0, Verdict::Pret, "déjà dans l'état demandé n'est pas un défaut");
    }

    #[test]
    fn texte_du_rapport() {
        let l = vec![
            ligne("chauffe-eau-programme", "table", Some(false), json!([]), None),
            ligne("chauffe-eau-programme", "table", Some(true), json!([]), None),
            ligne("chauffe-eau-programme", "decision", None, json!([]), None),
            ligne("chauffe-eau-programme", "decision", None, json!([]), None),
            ligne("shorai-32-programme", "alerte", None, json!([]), None),
            ligne("presence-sdb2", "etat", None, json!([{"action": "on", "decision": "envoyee"}, {"action": "off", "decision": "envoyee"}]), None),
            ligne("lave-linge-programme", "programme", None, json!([{"notification": "🧺 <fin>", "decision": "envoyee"}]), None),
        ];
        let st = stats(&l);
        let f = |id: &str, etat: &str, prio: bool, v: Option<(Verdict, &str)>| Fiche {
            id: id.into(),
            etat: etat.into(),
            prioritaire: prio,
            verdict: v.map(|(a, b)| (a, b.to_string())),
        };
        let fiches = vec![
            f("chauffe-eau-programme", "actif", true, None),
            f("shorai-33-programme", "actif", true, None),
            f("presence-sdb2", "actif", false, None),
            f("lave-linge-programme", "actif", false, None),
            f("piles-faibles", "observation", false, Some((Verdict::Pret, "ok"))),
            f("presence-sdb3", "observation", false, Some((Verdict::ARevoir, "objet indisponible pour 4 commande(s) sur 5"))),
            f("veilleuse-nanoleaf", "observation", false, Some((Verdict::AObserver, "-"))),
            f("bouilloire-arret", "inactif", false, None),
        ];
        assert_eq!(
            texte(&fiches, &st),
            "🤖 Automatismes : 4 actifs, 3 en observation\n\
             · chauffe-eau : 2 décisions publiées, 1 écart sur 2 comparaisons\n\
             · ⚠️ shorai-33 : aucune évaluation\n\
             · Commandes : 2 envoyées\n\
             · Messages : 1 envoyé\n\
             · ⚠️ Alertes : shorai-32 : décision Shorai-32 non publiée depuis 8 min\n\
             · Brouillons : prêts à activer : piles-faibles ; à revoir : presence-sdb3 (objet indisponible pour 4 commande(s) sur 5) ; pas encore déclenchés : veilleuse-nanoleaf\n"
        );
        assert_eq!(html("a < b & c > d"), "a &lt; b &amp; c &gt; d");
    }
}
