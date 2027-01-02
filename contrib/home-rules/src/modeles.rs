//! Modèles des besoins de la pré-liste (`exemples/modele-*.json`, vérifiés par les tests),
//! embarqués dans le binaire : `GET /api/modeles` (résumé) et `GET /api/modeles/{id}`
//! (contenu complet), pour un client qui part d'un besoin (outil MCP `lire_modele`). Les deux
//! modèles construits par la page (bouton → lampe, molette → lampe) renvoient à l'exemple en
//! service dont ils reprennent la logique.

use serde_json::{json, Value};

const MODELES: &[(&str, &str)] = &[
    ("absence-mouvement", include_str!("../exemples/modele-absence-mouvement.json")),
    ("alarme-fuite", include_str!("../exemples/modele-alarme-fuite.json")),
    ("alarme-fumee", include_str!("../exemples/modele-alarme-fumee.json")),
    ("bouton-lampe", include_str!("../exemples/bouton-chambre.json")),
    ("delestage", include_str!("../exemples/modele-delestage.json")),
    ("extinction", include_str!("../exemples/modele-extinction.json")),
    ("fin-cycle", include_str!("../exemples/modele-fin-cycle.json")),
    ("froid-nuit", include_str!("../exemples/modele-froid-nuit.json")),
    ("humidite", include_str!("../exemples/modele-humidite.json")),
    ("injoignable", include_str!("../exemples/modele-injoignable.json")),
    ("maison-vide", include_str!("../exemples/modele-maison-vide.json")),
    ("molette-lampe", include_str!("../exemples/molette-b1-canal1.json")),
    ("muet", include_str!("../exemples/modele-muet.json")),
    ("musique-ambiance", include_str!("../exemples/modele-musique-ambiance.json")),
    ("musique-annonce", include_str!("../exemples/modele-musique-annonce.json")),
    ("musique-arret", include_str!("../exemples/modele-musique-arret.json")),
    ("musique-montee", include_str!("../exemples/modele-musique-montee.json")),
    ("musique-pause", include_str!("../exemples/modele-musique-pause.json")),
    ("musique-reveil", include_str!("../exemples/modele-musique-reveil.json")),
    ("musique-sommeil", include_str!("../exemples/modele-musique-sommeil.json")),
    ("musique-telecommande", include_str!("../exemples/modele-musique-telecommande.json")),
    ("musique-volume", include_str!("../exemples/modele-musique-volume.json")),
    ("passage", include_str!("../exemples/modele-passage.json")),
    ("pile-faible", include_str!("../exemples/modele-pile-faible.json")),
    ("presence-lampe", include_str!("../exemples/modele-presence-lampe.json")),
    ("surplus", include_str!("../exemples/modele-surplus.json")),
    ("veilleuse", include_str!("../exemples/modele-veilleuse.json")),
];

fn analyser(texte: &str) -> Value {
    serde_json::from_str(texte).unwrap_or(Value::Null)
}

/// Résumé de chaque modèle : genre, nom, description, rôles et déclencheurs de l'exemple,
/// nombre de cas de test.
pub fn liste() -> Value {
    Value::Array(
        MODELES
            .iter()
            .map(|(id, texte)| {
                let c = analyser(texte);
                let m = &c["santuario"];
                let roles: Vec<&String> = m["objets"].as_object().map(|o| o.keys().collect()).unwrap_or_default();
                json!({
                    "id": id,
                    "genre": if c.get("programme").is_some() { "programme" } else { "graphe" },
                    "nom": m["nom"],
                    "description": m["description"],
                    "roles": roles,
                    "declencheurs": m["declencheurs"],
                    "tests": m["tests"].as_array().map_or(0, Vec::len),
                })
            })
            .collect(),
    )
}

/// Contenu complet d'un modèle (fichier d'automatisme, cas de test compris).
pub fn contenu(id: &str) -> Option<Value> {
    MODELES.iter().find(|(i, _)| *i == id).map(|(_, texte)| analyser(texte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_fichier_modele_est_embarque_et_lisible() {
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let mut fichiers: Vec<String> = std::fs::read_dir(dossier)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|n| Some(n.strip_prefix("modele-")?.strip_suffix(".json")?.to_string()))
            .collect();
        fichiers.sort();
        for f in &fichiers {
            let c = contenu(f).unwrap_or_else(|| panic!("exemples/modele-{f}.json absent de MODELES"));
            assert_eq!(c["santuario"]["id"], format!("modele-{f}"));
        }
        for (id, _) in MODELES {
            assert!(contenu(id).is_some_and(|c| c["santuario"].is_object()), "{id} illisible");
        }
        assert_eq!(liste().as_array().unwrap().len(), MODELES.len());
    }
}
