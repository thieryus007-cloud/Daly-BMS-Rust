//! Diff lisible entre deux documents JSON (champ `diff` d'un changement) : une ligne par
//! feuille ajoutée, retirée ou modifiée, repérée par son pointeur JSON.

use serde_json::Value;

use crate::evenement::DIFF_MAX;

/// Longueur maximale d'une valeur affichée.
const VALEUR_MAX: usize = 120;

fn court(v: &Value) -> String {
    let t = v.to_string();
    if t.chars().count() > VALEUR_MAX {
        format!("{}…", t.chars().take(VALEUR_MAX).collect::<String>())
    } else {
        t
    }
}

fn echapper(cle: &str) -> String {
    cle.replace('~', "~0").replace('/', "~1")
}

fn parcourir(chemin: &str, avant: Option<&Value>, apres: Option<&Value>, lignes: &mut Vec<String>) {
    match (avant, apres) {
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            let mut cles: Vec<&String> = a.keys().chain(b.keys()).collect();
            cles.sort();
            cles.dedup();
            for k in cles {
                parcourir(&format!("{chemin}/{}", echapper(k)), a.get(k), b.get(k), lignes);
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            for i in 0..a.len().max(b.len()) {
                parcourir(&format!("{chemin}/{i}"), a.get(i), b.get(i), lignes);
            }
        }
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => lignes.push(format!("{} : {} → {}", nom(chemin), court(a), court(b))),
        (None, Some(b)) => lignes.push(format!("{} : ajouté {}", nom(chemin), court(b))),
        (Some(a), None) => lignes.push(format!("{} : retiré {}", nom(chemin), court(a))),
        (None, None) => {}
    }
}

fn nom(chemin: &str) -> &str {
    if chemin.is_empty() {
        "/"
    } else {
        chemin
    }
}

/// Différences de `avant` à `apres`, au plus `max_lignes` lignes et [`DIFF_MAX`] octets ;
/// chaîne vide si les deux sont égaux.
pub fn diff_json(avant: &Value, apres: &Value, max_lignes: usize) -> String {
    let mut lignes = Vec::new();
    parcourir("", Some(avant), Some(apres), &mut lignes);
    let total = lignes.len();
    let mut texte = String::new();
    let mut n = 0;
    for l in &lignes {
        if n >= max_lignes || texte.len() + l.len() + 64 > DIFF_MAX {
            break;
        }
        texte.push_str(l);
        texte.push('\n');
        n += 1;
    }
    if n < total {
        texte.push_str(&format!("… et {} autre(s) différence(s)\n", total - n));
    }
    texte.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn diff_par_feuille() {
        let a = json!({"santuario": {"etat": "observation", "nom": "Bouilloire"}, "regles": [1, 2], "x/y": 1});
        let b = json!({"santuario": {"etat": "actif", "nom": "Bouilloire"}, "regles": [1], "neuf": true, "x/y": 1});
        let d = diff_json(&a, &b, 50);
        assert_eq!(d, "/neuf : ajouté true\n/regles/1 : retiré 2\n/santuario/etat : \"observation\" → \"actif\"");
        assert_eq!(diff_json(&a, &a, 50), "");
        let grand_a = json!((0..100).collect::<Vec<_>>());
        let grand_b = json!((0..100).map(|i| i + 1).collect::<Vec<_>>());
        let d = diff_json(&grand_a, &grand_b, 10);
        assert_eq!(d.lines().count(), 11);
        assert!(d.ends_with("… et 90 autre(s) différence(s)"), "{d}");
        assert_eq!(diff_json(&json!(1), &json!(2), 5), "/ : 1 → 2");
    }
}
