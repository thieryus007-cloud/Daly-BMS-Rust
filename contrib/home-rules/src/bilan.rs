//! Bilan d'une période tiré du journal : `GET /api/bilan` (section « Automatismes » du rapport
//! du soir de daly-bms-server) et verdict d'observation des brouillons de l'IA (page
//! Automatismes). Lecture seule du journal.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

/// Un écart suivi, dans ce délai, d'une comparaison identique du même bloc est bref : délai
/// d'application d'une nouvelle décision par energy-manager, seuil franchi entre deux relevés.
pub const ECART_BREF_MS: i64 = 5 * 60_000;

/// Une exécution du journal, résumée (`Journal::lignes_bilan`).
#[derive(Debug, Clone)]
pub struct Ligne {
    pub ts: i64,
    pub automatisme: String,
    pub type_declencheur: Option<String>,
    /// Bloc d'un programme qui a écrit la ligne (évaluation d'une table).
    pub bloc: Option<String>,
    /// `sortie.ecart` d'une table comparée à energy-manager.
    pub ecart: Option<bool>,
    pub actions: Value,
    pub erreur: Option<String>,
    pub note: Option<String>,
}

/// Blocs `DecisionTable` d'un programme qui ne comparent pas à energy-manager : `ecart` ni
/// parmi leurs sorties ni parmi leurs clés suivies. Le journal garde la sortie entière de la
/// table : l'`ecart` qu'y calcule un tel bloc (bande d'un créneau, évaluée sans les entrées du
/// plan) n'est pas une comparaison.
pub fn blocs_sans_comparaison(programme: &Value) -> HashSet<String> {
    let declare = |b: &Value, broche: &str| {
        b.pointer(&format!("/inputs/{broche}/value"))
            .and_then(Value::as_str)
            .is_some_and(|l| l.split(',').any(|c| c.trim() == "ecart"))
    };
    programme
        .get("blocks")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, b)| b.get("name").and_then(Value::as_str) == Some("DecisionTable"))
        .filter(|(_, b)| !declare(b, "sorties") && !declare(b, "journal"))
        .map(|(id, _)| id.clone())
        .collect()
}

/// `ecart` retiré des lignes écrites par ces blocs.
pub fn sans_ecarts_de(lignes: &mut [Ligne], blocs: &HashSet<String>) {
    for l in lignes.iter_mut().filter(|l| l.bloc.as_ref().is_some_and(|b| blocs.contains(b))) {
        l.ecart = None;
    }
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
    /// Écarts suivis d'une comparaison identique du même bloc en moins de `ECART_BREF_MS`.
    pub ecarts_brefs: u64,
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

/// Compte par automatisme (lignes dans l'ordre du journal).
pub fn stats(lignes: &[Ligne]) -> BTreeMap<String, Stats> {
    let mut m: BTreeMap<String, Stats> = BTreeMap::new();
    // Écarts pas encore suivis d'une comparaison identique, par automatisme et par bloc.
    let mut en_cours: HashMap<(&str, Option<&str>), Vec<i64>> = HashMap::new();
    for l in lignes {
        if let Some(e) = l.ecart.filter(|_| !matches!(l.type_declencheur.as_deref(), Some("alerte" | "decision"))) {
            let attente = en_cours.entry((l.automatisme.as_str(), l.bloc.as_deref())).or_default();
            if e {
                attente.push(l.ts);
            } else {
                let brefs = attente.drain(..).filter(|t| l.ts - t <= ECART_BREF_MS).count() as u64;
                m.entry(l.automatisme.clone()).or_default().ecarts_brefs += brefs;
            }
        }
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
    /// Programme qui publie des décisions (bloc `Decision`).
    pub publie: bool,
    /// Dernière publication de l'une de ses décisions depuis le démarrage du service : le
    /// journal n'en garde que les changements.
    pub publiee_ms: Option<i64>,
}

/// Décision publiée depuis moins de ce délai à la fin de la période : publiée en continu
/// (republiée à chaque période du bloc `Decision`, une minute par défaut).
const PUBLICATION_RECENTE_MS: i64 = 5 * 60_000;

fn heure_locale(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map_or_else(|| ms.to_string(), |t| t.format("%d/%m %H:%M").to_string())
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

/// Section « Automatismes » du rapport du soir (texte HTML de Telegram, une ligne par sujet),
/// pour une période qui finit à `fin`.
pub fn texte(fiches: &[Fiche], st: &BTreeMap<String, Stats>, fin: i64) -> String {
    let actifs = fiches.iter().filter(|f| f.etat == "actif").count();
    let observation = fiches.iter().filter(|f| f.etat == "observation").count();
    let mut out = format!("🤖 Automatismes : {actifs} actifs, {observation} en observation\n");
    let vide = Stats::default();
    for f in fiches.iter().filter(|f| f.prioritaire && f.etat == "actif") {
        let s = st.get(&f.id).unwrap_or(&vide);
        let nom = html(court(&f.id));
        let mut l = if s.decisions > 0 {
            format!("· {nom} : {} publiée{}", pluriel(s.decisions, "décision"), if s.decisions > 1 { "s" } else { "" })
        } else if !f.publie {
            if s.evaluations == 0 { format!("· ⚠️ {nom} : aucune évaluation") } else { format!("· {nom} : {}", pluriel(s.evaluations, "évaluation")) }
        } else {
            match f.publiee_ms {
                Some(t) if t >= fin - PUBLICATION_RECENTE_MS => format!("· {nom} : décision inchangée"),
                Some(t) => format!("· ⚠️ {nom} : décision non publiée depuis le {}", heure_locale(t)),
                None => format!("· ⚠️ {nom} : aucune décision publiée"),
            }
        };
        if s.comparaisons > 0 {
            let brefs = s.ecarts_brefs.min(s.ecarts);
            let durables = s.ecarts - brefs;
            l.push_str(&format!(", {} sur {}", pluriel(s.ecarts, "écart"), pluriel(s.comparaisons, "comparaison")));
            if s.ecarts > 0 && durables == 0 {
                l.push_str(if brefs > 1 { ", brefs (moins de 5 min)" } else { ", bref (moins de 5 min)" });
            } else if durables > 0 {
                if !l.starts_with("· ⚠️") {
                    l = l.replacen("· ", "· ⚠️ ", 1);
                }
                if durables == s.ecarts {
                    l.push_str(if durables > 1 { ", durables" } else { ", durable" });
                } else {
                    l.push_str(&format!(", dont {}", pluriel(durables, "durable")));
                }
            }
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
            type_declencheur: Some(typ.into()),
            bloc: None,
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

    fn table(aut: &str, bloc: &str, ts: i64, ecart: bool) -> Ligne {
        Ligne { ts, bloc: Some(bloc.into()), ..ligne(aut, "table", Some(ecart), json!([]), None) }
    }

    #[test]
    fn ecarts_brefs_par_bloc() {
        let m = 60_000;
        let l = vec![
            // Délai d'application : écart puis identique 1 min après.
            table("p", "b3", 0, true),
            table("p", "b3", m, false),
            // Écart de l'autre bloc, jamais suivi d'une comparaison identique de ce bloc.
            table("p", "b1", 2 * m, true),
            // Identique de b3 : ne résout pas l'écart de b1.
            table("p", "b3", 3 * m, false),
            // Écart résolu après plus de 5 min : durable.
            table("p", "b3", 10 * m, true),
            table("p", "b3", 16 * m, false),
        ];
        let s = &stats(&l)["p"];
        assert_eq!((s.comparaisons, s.ecarts, s.ecarts_brefs), (6, 3, 1));
    }

    #[test]
    fn blocs_qui_ne_comparent_pas() {
        let p = json!({"blocks": {
            "bande": {"lib": "santuario", "name": "DecisionTable", "inputs": {"sorties": {"value": "bande_bas, seuil_haut"}, "journal": {"value": "regule, action"}}},
            "decision": {"lib": "santuario", "name": "DecisionTable", "inputs": {"sorties": {"value": "decision, ecart"}, "journal": {"value": "consigne"}}},
            "suivi": {"lib": "santuario", "name": "DecisionTable", "inputs": {"sorties": {"value": "decision"}, "journal": {"value": "ecart , consigne"}}},
            "autre": {"lib": "santuario", "name": "Decision", "inputs": {}}
        }});
        assert_eq!(blocs_sans_comparaison(&p), HashSet::from(["bande".to_string()]));
        let mut l = vec![table("p", "bande", 0, true), table("p", "decision", 0, true)];
        sans_ecarts_de(&mut l, &blocs_sans_comparaison(&p));
        assert_eq!(l.iter().map(|x| x.ecart).collect::<Vec<_>>(), vec![None, Some(true)]);
    }

    #[test]
    fn texte_du_rapport() {
        let fin = 100 * 60_000;
        let l = vec![
            table("chauffe-eau-programme", "t", 1, true),
            table("chauffe-eau-programme", "t", 2, false),
            ligne("chauffe-eau-programme", "decision", None, json!([]), None),
            ligne("chauffe-eau-programme", "decision", None, json!([]), None),
            table("shorai-31-programme", "t", 1, true),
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
            publie: prio,
            publiee_ms: None,
        };
        let fiches = vec![
            f("chauffe-eau-programme", "actif", true, None),
            Fiche { publiee_ms: Some(fin - 60_000), ..f("shorai-31-programme", "actif", true, None) },
            Fiche { publiee_ms: Some(fin - 30_000), ..f("shorai-32-programme", "actif", true, None) },
            f("shorai-33-programme", "actif", true, None),
            f("presence-sdb2", "actif", false, None),
            f("lave-linge-programme", "actif", false, None),
            f("piles-faibles", "observation", false, Some((Verdict::Pret, "ok"))),
            f("presence-sdb3", "observation", false, Some((Verdict::ARevoir, "objet indisponible pour 4 commande(s) sur 5"))),
            f("veilleuse-nanoleaf", "observation", false, Some((Verdict::AObserver, "-"))),
            f("bouilloire-arret", "inactif", false, None),
        ];
        assert_eq!(
            texte(&fiches, &st, fin),
            "🤖 Automatismes : 6 actifs, 3 en observation\n\
             · chauffe-eau : 2 décisions publiées, 1 écart sur 2 comparaisons, bref (moins de 5 min)\n\
             · ⚠️ shorai-31 : décision inchangée, 1 écart sur 1 comparaison, durable\n\
             · shorai-32 : décision inchangée\n\
             · ⚠️ shorai-33 : aucune décision publiée\n\
             · Commandes : 2 envoyées\n\
             · Messages : 1 envoyé\n\
             · ⚠️ Alertes : shorai-32 : décision Shorai-32 non publiée depuis 8 min\n\
             · Brouillons : prêts à activer : piles-faibles ; à revoir : presence-sdb3 (objet indisponible pour 4 commande(s) sur 5) ; pas encore déclenchés : veilleuse-nanoleaf\n"
        );
        let muette = Fiche { publiee_ms: Some(fin - 10 * 60_000), ..f("toshiba-budget-programme", "actif", true, None) };
        assert!(texte(&[muette], &st, fin).contains("· ⚠️ toshiba-budget : décision non publiée depuis le "));
        let sans_decision = f("deye-reglages-programme", "actif", true, None);
        assert!(texte(&[Fiche { publie: false, ..sans_decision }], &st, fin).contains("· ⚠️ deye-reglages : aucune évaluation"));
        assert_eq!(html("a < b & c > d"), "a &lt; b &amp; c &gt; d");
    }
}
