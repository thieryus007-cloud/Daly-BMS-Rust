//! Les exemples de `exemples/` respectent les contrats, et les schémas de `schemas/` sont à
//! jour. Régénérer les schémas : `SOCLE_ECRIRE_SCHEMAS=1 cargo test -p socle`.

use std::fs;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;
use socle::arbitrage::{Arbitrage, DecisionHomeRules};
use socle::evenement::Evenement;
use socle::qualite::{qualifier, ReleveValeurs};
use socle::registre::Registre;
use socle::trace::{self, Anomalie, Trace};
use socle::{schemas, Probleme};

/// Instant de référence des exemples de trace (23/12/2026 18:02:00 UTC).
const MAINTENANT: i64 = 1_798_048_920_000;

fn racine() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Lit un exemple et vérifie l'aller-retour : un champ inconnu ou mal orthographié, perdu à
/// la lecture, fait échouer la comparaison.
fn lire<T: DeserializeOwned + Serialize>(nom: &str) -> T {
    let texte = fs::read_to_string(racine().join("exemples").join(nom)).unwrap_or_else(|e| panic!("{nom} : {e}"));
    let brut: serde_json::Value = serde_json::from_str(&texte).unwrap_or_else(|e| panic!("{nom} : JSON invalide : {e}"));
    let t: T = serde_json::from_value(brut.clone()).unwrap_or_else(|e| panic!("{nom} : hors contrat : {e}"));
    assert_eq!(serde_json::to_value(&t).unwrap(), brut, "{nom} : l'aller-retour diffère (champ inconnu ?)");
    t
}

fn sans_probleme(nom: &str, problemes: Vec<Probleme>) {
    let textes: Vec<String> = problemes.iter().map(ToString::to_string).collect();
    assert!(textes.is_empty(), "{nom} :\n{}", textes.join("\n"));
}

#[test]
fn schemas_a_jour() {
    let ecrire = std::env::var_os("SOCLE_ECRIRE_SCHEMAS").is_some();
    let dossier = racine().join("schemas");
    for (nom, schema) in schemas::tous() {
        let chemin = dossier.join(format!("{nom}.schema.json"));
        let attendu = schemas::texte(&schema);
        if ecrire {
            fs::create_dir_all(&dossier).unwrap();
            fs::write(&chemin, &attendu).unwrap();
            continue;
        }
        let lu = fs::read_to_string(&chemin).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(lu, attendu, "schemas/{nom}.schema.json périmé : SOCLE_ECRIRE_SCHEMAS=1 cargo test -p socle");
    }
}

#[test]
fn registre() {
    let r: Registre = lire("registre.json");
    sans_probleme("registre.json", r.valider());
    for protege in ["matter:8/on", "matter:25/on"] {
        let c = r.point(protege).and_then(|p| p.commande.as_ref()).expect(protege);
        assert!(c.protege, "{protege} doit être protégé (Frigo 3, P3)");
    }
    let pv: Vec<&str> = r.par_etiquettes(&["pv", "power"]).map(|p| p.id.as_str()).collect();
    assert_eq!(pv, ["victron:mppt/pv_w", "planificateur:pv/prevu_w"]);
}

#[test]
fn valeurs_qualifiees_selon_le_registre() {
    let r: Registre = lire("registre.json");
    let v: ReleveValeurs = lire("valeurs.json");
    sans_probleme("valeurs.json", v.valider());
    for val in &v.valeurs {
        let point = r.point(&val.point).unwrap_or_else(|| panic!("{} absent du registre", val.point));
        let age = val.ts.map(|ts| (v.ts - ts) as f64 / 1000.0);
        assert_eq!(val.age_s, age, "{} : age_s", val.point);
        assert_eq!(qualifier(point.nature, age, point.fraicheur_s), val.qualite, "{} : qualité", val.point);
    }
}

#[test]
fn decision_et_arbitrage() {
    let d: DecisionHomeRules = lire("decision-home-rules-shorai-31.json");
    let a: Arbitrage = lire("arbitrage-shorai-31.json");
    sans_probleme("arbitrage-shorai-31.json", a.valider());
    assert_eq!(d.appareil, a.appareil);
    assert!(a.propositions.contains(&d.en_proposition()), "la décision de home-rules devient la proposition automatisme");
    assert_eq!(a.retenue.as_ref().map(|p| p.auteur.as_str()), Some("energy-manager"));
    assert!(!a.ecart, "home-rules et energy-manager décident la même chose");
}

#[test]
fn evenements() {
    let evts: Vec<Evenement> = lire("evenements.json");
    for (i, e) in evts.iter().enumerate() {
        sans_probleme(&format!("evenements.json[{i}] ({})", e.id), e.valider());
    }
}

#[test]
fn traces() {
    let evts: Vec<Evenement> = lire("evenements.json");
    let assemblees = trace::assembler(&evts, MAINTENANT);
    assert_eq!(assemblees.len(), 2);
    let apres: Trace = lire("trace-shorai-31.json");
    let avant: Trace = lire("trace-shorai-31-avant-correctif.json");
    sans_probleme("trace-shorai-31.json", apres.valider(MAINTENANT));
    sans_probleme("trace-shorai-31-avant-correctif.json", avant.valider(MAINTENANT));
    assert!(assemblees.contains(&apres));
    assert!(assemblees.contains(&avant));
    assert!(apres.anomalies.is_empty());
    assert_eq!(avant.anomalies, vec![Anomalie::RelectureAbsente], "le défaut de relecture d'avant le 23/12 est visible");
}

#[test]
fn ecarts_detectes() {
    let mut r: Registre = lire("registre.json");
    r.points[0].etiquettes.push("inconnue".into());
    r.points.push(r.points[1].clone());
    let p = r.valider();
    assert!(p.iter().any(|x| x.message.contains("hors vocabulaire")));
    assert!(p.iter().any(|x| x.message.contains("en double")));

    let mut a: Arbitrage = lire("arbitrage-shorai-31.json");
    a.ecart = true;
    assert!(a.valider().iter().any(|x| x.chemin == "retenue"));

    let mut evts: Vec<Evenement> = lire("evenements.json");
    let ia = evts.iter_mut().find(|e| e.source == socle::Service::SantuarioMcp).unwrap();
    ia.changement.as_mut().unwrap().etat_apres = Some(socle::evenement::EtatRegle::Actif);
    assert!(ia.valider().iter().any(|x| x.message.contains("activation refusée")));
}
