//! Changements faits par home-rules, publiés comme événements natifs du socle sur
//! `santuario/socle/evenements/home-rules` (`docs/contrats-socle.md` § 5 et § 7) :
//! enregistrement, création, changement d'état, restauration et suppression d'un
//! automatisme, consigne d'un bloc de commande d'un programme, et modification des lieux.
//! Chaque événement porte l'auteur (page, adresse, navigateur), les versions, l'état après,
//! un diff lisible et la façon de revenir en arrière. Le collecteur les enregistre ; la page
//! Changements les affiche.
//!
//! Un événement qui ne respecte pas le contrat n'est pas publié ; une publication manquée
//! ne fait jamais échouer l'écriture.

use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use socle::evenement::{Auteur, Changement, DomaineChangement, EtatRegle, Evenement, Severite, TypeEvenement, SCHEMA};
use socle::Service;

use crate::automatisme::Etat;

pub const SUJET: &str = "santuario/socle/evenements/home-rules";

/// Lignes de diff au plus.
const LIGNES_DIFF: usize = 60;

static N: AtomicU64 = AtomicU64::new(0);

fn suivant() -> u64 {
    N.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn etat_regle(e: Etat) -> EtatRegle {
    match e {
        Etat::Inactif => EtatRegle::Inactif,
        Etat::Observation => EtatRegle::Observation,
        Etat::Actif => EtatRegle::Actif,
    }
}

/// Ce qui est arrivé à un automatisme.
#[derive(Debug, Clone, PartialEq)]
pub enum Quoi {
    Cree,
    Enregistre,
    /// Changement d'état seul (bouton de la liste).
    Etat,
    /// Version restaurée (identifiant de la version reprise).
    Restaure(i64),
    /// Mis à la corbeille (nom du fichier dans `corbeille/`).
    Supprime(String),
}

/// Un automatisme avant et après.
pub struct Automatisme<'a> {
    pub id: &'a str,
    pub nom: &'a str,
    pub avant: Option<&'a Value>,
    pub apres: Option<&'a Value>,
    pub version_avant: Option<i64>,
    pub version_apres: Option<i64>,
    pub etat_avant: Option<Etat>,
    pub etat_apres: Etat,
}

fn evenement(ts: i64, severite: Severite, message: String, changement: Changement) -> Evenement {
    Evenement {
        schema: SCHEMA.into(),
        id: format!("hr-{ts}-{}", suivant()),
        ts,
        source: Service::HomeRules,
        type_evenement: TypeEvenement::Changement,
        severite,
        appareil: None,
        point: None,
        message,
        trace: None,
        alarme: None,
        changement: Some(changement),
        donnees: None,
    }
}

fn version(v: Option<i64>) -> Option<String> {
    v.map(|v| format!("v{v}"))
}

/// Changement d'un automatisme.
pub fn automatisme(a: &Automatisme, quoi: &Quoi, qui: &str, ts: i64) -> Evenement {
    let etat = a.etat_apres.nom();
    let qui_nomme = format!("{} ({})", a.nom, a.id);
    let resume = match quoi {
        Quoi::Cree => format!("{qui_nomme} : créé, {etat}"),
        Quoi::Enregistre => match a.etat_avant {
            Some(e) if e != a.etat_apres => format!("{qui_nomme} : enregistré, {} → {etat}", e.nom()),
            _ => format!("{qui_nomme} : enregistré, {etat}"),
        },
        Quoi::Etat => match a.etat_avant {
            Some(e) => format!("{qui_nomme} : {} → {etat}", e.nom()),
            None => format!("{qui_nomme} : {etat}"),
        },
        Quoi::Restaure(v) => format!("{qui_nomme} : version v{v} restaurée, {etat}"),
        Quoi::Supprime(_) => format!("{qui_nomme} : supprimé (mis à la corbeille)"),
    };
    let retour = match (quoi, a.version_avant) {
        (Quoi::Supprime(f), _) => {
            format!("Remettre automatismes/corbeille/{f} dans le dossier des automatismes sous le nom {}.json, puis « Relire »", a.id)
        }
        (Quoi::Cree, _) => "Automatismes : supprimer l'automatisme (il va à la corbeille)".to_string(),
        (_, Some(v)) => format!("Automatismes › {} › Versions : restaurer la version v{v}", a.id),
        (_, None) => "Automatismes : rétablir les valeurs « avant » du diff".to_string(),
    };
    let diff = match (a.avant, a.apres) {
        (Some(x), Some(y)) => Some(socle::diff::diff_json(x, y, LIGNES_DIFF)).filter(|d| !d.is_empty()),
        _ => None,
    };
    let etat_apres = if matches!(quoi, Quoi::Supprime(_)) { EtatRegle::Inactif } else { etat_regle(a.etat_apres) };
    let version_apres = match quoi {
        Quoi::Supprime(f) => format!("corbeille/{f}"),
        _ => version(a.version_apres).unwrap_or_else(|| format!("hr-{ts}")),
    };
    let severite = if etat_apres == EtatRegle::Inactif { Severite::Avertissement } else { Severite::Info };
    evenement(
        ts,
        severite,
        format!("{resume} — {qui}"),
        Changement {
            domaine: DomaineChangement::Automatisme,
            cible: a.id.to_string(),
            auteur: Auteur::Utilisateur,
            par: Some(qui.to_string()),
            version_avant: version(a.version_avant),
            version_apres,
            resume,
            etat_apres: Some(etat_apres),
            diff,
            retour: Some(retour),
        },
    )
}

/// Changement des lieux (étages, zones, lieu et nom des appareils) ; `None` sans différence.
pub fn lieux(avant: &Value, apres: &Value, qui: &str, ts: i64) -> Option<Evenement> {
    let diff = socle::diff::diff_json(avant, apres, LIGNES_DIFF);
    if diff.is_empty() {
        return None;
    }
    let n = diff.lines().filter(|l| !l.starts_with('…')).count();
    let resume = format!("Lieux : {n} modification(s)");
    Some(evenement(
        ts,
        Severite::Info,
        format!("{resume} — {qui}"),
        Changement {
            domaine: DomaineChangement::Lieux,
            cible: "lieux".into(),
            auteur: Auteur::Utilisateur,
            par: Some(qui.to_string()),
            version_avant: None,
            version_apres: format!("hr-{ts}"),
            resume,
            etat_apres: None,
            diff: Some(diff),
            retour: Some("Appareils › Lieux : rétablir les valeurs « avant » du diff".into()),
        },
    ))
}

/// Consigne donnée à un bloc de commande d'un programme en service (curseur, case, liste,
/// champ, table, bouton). `avant` : consigne en service avant le changement (sinon la valeur
/// de départ enregistrée), `None` pour un bouton.
pub struct Consigne<'a> {
    pub id: &'a str,
    pub nom: &'a str,
    pub bloc: &'a str,
    pub libelle: &'a str,
    pub genre: &'a str,
    pub avant: Option<&'a Value>,
    pub apres: &'a Value,
}

/// Changement de consigne d'un programme (pas de nouvelle version : l'état du bloc, repris
/// après un redémarrage, porte la consigne).
pub fn consigne(c: &Consigne, etat: Etat, qui: &str, ts: i64) -> Evenement {
    let qui_nomme = format!("{} ({})", c.nom, c.id);
    let (resume, diff, retour) = if c.genre == "Button" {
        (format!("{qui_nomme} : bouton « {} » appuyé", c.libelle), None, None)
    } else {
        let avant = c.avant.map_or_else(|| "—".to_string(), Value::to_string);
        let cle = |v: Option<&Value>| serde_json::json!({ c.libelle: v.cloned().unwrap_or(Value::Null) });
        (
            format!("{qui_nomme} : « {} » {avant} → {}", c.libelle, c.apres),
            Some(socle::diff::diff_json(&cle(c.avant), &cle(Some(c.apres)), LIGNES_DIFF)).filter(|d| !d.is_empty()),
            Some(match c.avant {
                Some(v) => format!("Programmes › {} › « {} » : remettre {v}", c.id, c.libelle),
                None => format!("Programmes › {} › « {} » : remettre la valeur de départ", c.id, c.libelle),
            }),
        )
    };
    evenement(
        ts,
        Severite::Info,
        format!("{resume} — {qui}"),
        Changement {
            domaine: DomaineChangement::Automatisme,
            cible: c.id.to_string(),
            auteur: Auteur::Utilisateur,
            par: Some(qui.to_string()),
            version_avant: None,
            version_apres: format!("hr-{ts}-{}", c.bloc),
            resume,
            etat_apres: Some(etat_regle(etat)),
            diff,
            retour,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn evenements_conformes_au_contrat() {
        let avant = json!({"santuario": {"id": "bouilloire-arret", "etat": "observation"}, "nodes": [1]});
        let apres = json!({"santuario": {"id": "bouilloire-arret", "etat": "actif"}, "nodes": [1]});
        let a = Automatisme {
            id: "bouilloire-arret",
            nom: "Bouilloire",
            avant: Some(&avant),
            apres: Some(&apres),
            version_avant: Some(41),
            version_apres: Some(42),
            etat_avant: Some(Etat::Observation),
            etat_apres: Etat::Actif,
        };
        let qui = "page /#/automatismes, 192.0.2.10, Firefox (Windows)";
        let e = automatisme(&a, &Quoi::Etat, qui, 1_798_045_500_000);
        assert!(e.valider().is_empty(), "{:?}", e.valider());
        let c = e.changement.as_ref().unwrap();
        assert_eq!(c.resume, "Bouilloire (bouilloire-arret) : observation → actif");
        assert_eq!(c.diff.as_deref(), Some("/santuario/etat : \"observation\" → \"actif\""));
        assert_eq!((c.version_avant.as_deref(), c.version_apres.as_str()), (Some("v41"), "v42"));
        assert_eq!(c.retour.as_deref(), Some("Automatismes › bouilloire-arret › Versions : restaurer la version v41"));
        assert_eq!(e.source, Service::HomeRules);
        assert!(e.id.starts_with("hr-1798045500000-"));

        let s = automatisme(&a, &Quoi::Supprime("bouilloire-arret-1.json".into()), qui, 1);
        assert!(s.valider().is_empty());
        assert_eq!(s.changement.as_ref().unwrap().etat_apres, Some(EtatRegle::Inactif));
        assert_eq!(s.severite, Severite::Avertissement);
        let cree = Automatisme { avant: None, version_avant: None, etat_avant: None, ..a };
        let c = automatisme(&cree, &Quoi::Cree, qui, 2);
        assert!(c.valider().is_empty() && c.changement.as_ref().unwrap().diff.is_none());

        let l = lieux(&json!({"zones": ["salon"]}), &json!({"zones": ["salon", "cuisine"]}), qui, 3).unwrap();
        assert!(l.valider().is_empty(), "{:?}", l.valider());
        assert_eq!(l.changement.as_ref().unwrap().resume, "Lieux : 1 modification(s)");
        assert!(lieux(&json!({"a": 1}), &json!({"a": 1}), qui, 4).is_none());

        let (avant, apres) = (json!(22), json!(21.5));
        let mut c = Consigne {
            id: "shorai-31-programme",
            nom: "Shorai-31",
            bloc: "cc310000-0000-4000-8000-000000000010",
            libelle: "Consigne de préchauffage",
            genre: "Slider",
            avant: Some(&avant),
            apres: &apres,
        };
        let e = consigne(&c, Etat::Observation, qui, 5);
        assert!(e.valider().is_empty(), "{:?}", e.valider());
        let ch = e.changement.as_ref().unwrap();
        assert_eq!(ch.resume, "Shorai-31 (shorai-31-programme) : « Consigne de préchauffage » 22 → 21.5");
        assert_eq!(ch.diff.as_deref(), Some("/Consigne de préchauffage : 22 → 21.5"));
        assert_eq!(ch.retour.as_deref(), Some("Programmes › shorai-31-programme › « Consigne de préchauffage » : remettre 22"));
        assert_eq!(ch.etat_apres, Some(EtatRegle::Observation));
        c.genre = "Button";
        c.avant = None;
        let b = consigne(&c, Etat::Actif, qui, 6);
        assert!(b.valider().is_empty(), "{:?}", b.valider());
        assert_eq!(b.changement.as_ref().unwrap().resume, "Shorai-31 (shorai-31-programme) : bouton « Consigne de préchauffage » appuyé");
    }
}
