//! Sujet `automatismes` (docs/dashboards/02-donnees.md § 8, ecrans/09-automatismes.md § 1).

use serde_json::{json, Value};

use super::registre::Registre;
use super::{texte, Amonts};
use crate::config::Config;

pub fn construire(a: &Amonts, c: &Config) -> Option<Value> {
    a.json("automatismes")?;
    // Sans le registre, le genre des appareils manque et le thème serait faux.
    let r = super::registre::construire(a, c)?;
    let un = |x: &Value| {
        let (id, simple) = (texte(x, "id"), c.maison.automatismes.get(texte(x, "id")));
        json!({
            "id": id, "nom": nom(x, c), "phrase": simple.map_or_else(|| premiere_phrase(texte(x, "description")), |s| s.phrase.clone()), "description": x["description"].as_str().unwrap_or(""),
            "theme": theme(&objets(x), &r), "genre": x["genre"], "etat": x["etat"],
            "prioritaire": x["prioritaire"] == true, "brouillon": brouillon(x), "suspendu": raison(&x["suspendu"]), "erreur": raison(&x["derniere_erreur"]),
            "dernier": x["dernier_ms"], "objets": objets(x), "reglages": c.commandes.reglables.iter().any(|r| r == id),
            "sans_geste": sans_geste(x), "pausable": pausable(x, c), "pause": simple.and_then(|s| s.pause.as_ref()).filter(|_| pausable(x, c)),
        })
    };
    Some(a.liste("automatismes", "/automatismes").iter().map(un).collect())
}

/// home-rules garde l'origine d'un brouillon après sa mise en service : seul celui qui observe encore en est un.
fn brouillon(x: &Value) -> bool {
    !x["brouillon"].is_null() && x["etat"] == "observation"
}

/// Un prioritaire ne se met jamais en pause d'ici, même si la configuration le nomme.
pub fn pausable(x: &Value, c: &Config) -> bool {
    x["prioritaire"] != true && c.commandes.pausables.iter().any(|r| x["id"] == r.as_str())
}

/// Au démarrage : la configuration ne doit nommer aucun prioritaire. `liste` : réponse de `/api/automatismes`.
pub fn controler(liste: &Value, c: &Config) -> anyhow::Result<()> {
    let fautif = liste["automatismes"].as_array().into_iter().flatten().find(|x| x["prioritaire"] == true && c.commandes.pausables.iter().any(|p| x["id"] == p.as_str()));
    match fautif {
        Some(x) => anyhow::bail!("[commandes] pausables : {} est prioritaire, il ne se met pas en pause depuis ces écrans", texte(x, "id")),
        None => Ok(()),
    }
}

/// Part d'une présence, d'une heure ou du soleil : l'appareil peut changer sans que personne n'y touche.
fn sans_geste(x: &Value) -> bool {
    x["declencheurs"].as_array().is_some_and(|l| l.iter().any(|d| matches!(d["type"].as_str(), Some("heure" | "soleil")) || matches!(d["cle"].as_str(), Some("occupied" | "motion"))))
}

/// Nom simple de la configuration, sinon celui de home-rules sans ses parenthèses.
pub fn nom(x: &Value, c: &Config) -> String {
    c.maison.automatismes.get(texte(x, "id")).map_or_else(|| texte(x, "nom").split(" (").next().unwrap_or("").trim().replace('\'', "’"), |s| s.nom.clone())
}

/// « A5. Présence détectée : allumer. Aucune… » → « Présence détectée : allumer. »
fn premiere_phrase(t: &str) -> String {
    let t = t.lines().next().unwrap_or("").trim();
    let numero = |m: &str| m.len() <= 3 && m.ends_with(|c: char| c.is_ascii_digit());
    let t = t.split_once(". ").filter(|(m, _)| numero(m)).map_or(t, |(_, s)| s);
    let p = t.split_once(". ").map_or(t.trim_end_matches('.'), |(p, _)| p).replace('\'', "’");
    if p.is_empty() { p } else { p + "." }
}

/// Première ligne vraie : ce que l'automatisme touche dit où le ranger.
fn theme(objets: &[&str], r: &Registre) -> &'static str {
    let genre = |g: &str| objets.iter().any(|o| r.objets.iter().any(|x| x.id == *o && x.genre == g));
    let famille = |l: &[&str]| objets.iter().any(|o| l.iter().any(|f| o.starts_with(f)));
    if famille(&["musique:"]) { "musique" }
    else if famille(&["toshiba:"]) { "climatisation" }
    else if famille(&["lg:"]) { "eau" }
    else if genre("lampe") { "lumieres" }
    else if famille(&["deye:", "victron:", "shelly:", "bms:"]) { "energie" }
    else if genre("prise") { "appareils" }
    else { "surveillance" }
}

/// Raison d'une pause ou d'une erreur, `null` s'il n'y en a pas.
pub fn raison(v: &Value) -> Option<String> {
    match v {
        Value::Null | Value::Bool(false) => None,
        Value::String(t) => Some(t.clone()),
        Value::Bool(true) => Some(String::new()),
        v => Some(v["raison"].as_str().map_or_else(|| v.to_string(), str::to_string)),
    }
}

/// Objets d'un automatisme, sans doublon.
pub fn objets(x: &Value) -> Vec<&str> {
    let mut l: Vec<&str> = x["objets"].as_object().into_iter().flat_map(|o| o.values()).filter_map(Value::as_str).collect();
    l.sort_unstable();
    l.dedup();
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calme() -> Vec<Value> {
        let (a, _) = crate::sujets::contrat::jeu("calme");
        construire(&a, &crate::config::essai()).unwrap().as_array().unwrap().clone()
    }

    #[test]
    fn ce_qui_part_sans_geste() {
        let l = calme();
        let oui: Vec<_> = l.iter().filter(|x| x["etat"] == "actif" && x["sans_geste"] == true && x["objets"].as_array().unwrap().iter().any(|o| ["matter:2", "matter:7", "matter:18", "matter:26"].iter().any(|n| o == n))).map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(oui, ["presence-sdb2", "presence-sdb3", "veilleuse-nanoleaf"], "un bouton ou une molette est un geste");
    }

    #[test]
    fn themes_noms_et_pauses() {
        let (l, c) = (calme(), crate::config::essai());
        assert_eq!((l.len(), l.iter().filter(|x| x["etat"] == "actif").count()), (35, 24));
        let rang = |t: &str| l.iter().filter(|x| x["theme"] == t && x["etat"] == "actif").map(|x| x["id"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(rang("musique"), ["annonce-batterie", "annonce-lave-linge", "molette-b2-musique", "reveil-musique-semaine"]);
        assert_eq!(rang("climatisation").len(), 5);
        assert_eq!((rang("eau"), rang("energie")), (vec!["chauffe-eau-programme"], vec!["deye-reglages-programme"]));
        assert_eq!(rang("lumieres"), ["bouton-chambre", "molette-b1-canal1", "molette-b2-canal1", "molette-b3-canal1", "presence-sdb2", "presence-sdb3", "veilleuse-nanoleaf"]);
        assert_eq!(rang("appareils"), ["bouilloire-programme", "lave-linge-fin", "lave-linge-programme", "surveillance-froid"]);
        assert_eq!(rang("surveillance"), ["chambre2-froid-nuit", "piles-faibles"]);
        // Tout ce qui est en service a un nom simple, assez court pour une ligne.
        for x in l.iter().filter(|x| x["etat"] == "actif") {
            assert!(c.maison.automatismes.contains_key(x["id"].as_str().unwrap()) && x["nom"].as_str().unwrap().chars().count() <= 27, "{}", x["nom"]);
        }
        let p: Vec<_> = l.iter().filter(|x| x["pausable"] == true).collect();
        assert_eq!(p.len(), 13);
        assert!(p.iter().all(|x| x["prioritaire"] == false && x["genre"] == "graphe" && x["pause"].as_str().unwrap().starts_with("En pause, ")));
        assert!(l.iter().all(|x| x["brouillon"] == false));
        assert!(brouillon(&json!({"etat": "observation", "brouillon": {"auteur": "ia"}})));
        // Un prioritaire que la configuration nommerait quand même : démarrage refusé, et jamais de pause.
        let mut c = c;
        let amont = json!({"automatismes": [{"id": "shorai-decision", "prioritaire": true}, {"id": "presence-sdb2", "prioritaire": false}]});
        assert!(controler(&amont, &c).is_ok());
        c.commandes.pausables.extend(["chauffe-eau-programme".into(), "shorai-decision".into()]);
        assert!(controler(&amont, &c).unwrap_err().to_string().contains("shorai-decision"));
        assert!(!pausable(&json!({"id": "chauffe-eau-programme", "prioritaire": true}), &c));
    }

    #[test]
    fn premieres_phrases() {
        assert_eq!(premiere_phrase("A5. Présence détectée et moins de 30 lx : allumer l'éclairage. Aucune présence."), "Présence détectée et moins de 30 lx : allumer l’éclairage.");
        assert_eq!((premiere_phrase("Une seule."), premiere_phrase("")), ("Une seule.".into(), String::new()));
    }
}
