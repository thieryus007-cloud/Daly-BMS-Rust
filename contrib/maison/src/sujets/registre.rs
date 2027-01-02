//! Sujet `registre` : étages, zones, objets et leurs points (docs/dashboards/02-donnees.md § 2 à 4).

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use serde_json::Value;

use super::{points, texte, Amonts};
use crate::amont::encoder;
use crate::config::Config;
use crate::preferences::liste;

#[derive(Serialize, Debug)]
pub struct Registre {
    pub etages: Vec<Etage>,
    pub zones: Vec<Zone>,
    pub objets: Vec<Objet>,
}
#[derive(Serialize, Debug)]
pub struct Etage {
    pub id: String,
    pub nom: String,
    pub niveau: i64,
}
#[derive(Serialize, Debug)]
pub struct Zone {
    pub id: String,
    pub nom: String,
    pub court: String,
    pub etage: Option<String>,
    pub exterieur: bool,
}
#[derive(Serialize, Debug)]
pub struct Objet {
    pub id: String,
    pub nom: String,
    pub court: String,
    pub lieu: Option<String>,
    pub genre: String,
    pub points: Vec<PointDef>,
    pub protege: bool,
    pub intermittent: bool,
    pub masque: bool,
    /// Posé dans une pièce sans en donner la température (sur un appareil, au soleil).
    pub hors_piece: bool,
    pub page: Option<String>,
}
#[derive(Serialize, Debug)]
pub struct PointDef {
    pub cle: String,
    pub nom: String,
    pub r#type: String,
    pub unite: Option<String>,
    pub libelles: Option<BTreeMap<String, String>>,
    pub actions: Vec<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub historique: Option<&'static str>,
}

const GENRES: &[&str] = &["lampe", "prise", "presence", "climat", "fumee", "fuite", "air", "bouton", "mouvement", "enceinte", "clim", "eau", "batterie", "solaire", "energie", "acces", "camera"];

/// Genre d'écran : configuration, puis famille de l'objet, puis genre de home-rules.
fn genre(id: &str, amont: &str, c: &Config) -> String {
    let g = c.maison.genres.get(id).map(String::as_str).unwrap_or(match (id.split(':').next().unwrap_or(""), amont) {
        ("ble", _) => "mouvement",
        ("lg", _) => "eau",
        ("musique", _) => "enceinte",
        ("toshiba", "climat") => "clim",
        ("tasmota" | "shelly", _) => "prise",
        ("bms", _) => "batterie",
        (_, "irradiance") => "solaire",
        (_, g) if GENRES.contains(&g) => g,
        _ => "energie",
    });
    g.to_string()
}

/// Coupe à 14 caractères, sur un mot entier si possible.
fn couper(nom: &str) -> String {
    if nom.chars().count() <= 14 {
        return nom.into();
    }
    let debut: String = nom.chars().take(14).collect();
    debut.rfind(' ').filter(|i| *i >= 5).map_or(debut.clone(), |i| debut[..i].to_string())
}

/// `None` : enregistré nulle part.
fn historique(id: &str, p: &Value) -> Option<&'static str> {
    if p["source"]["serie"].is_string() {
        return Some("serie");
    }
    let evenements = id.starts_with("matter:") || id.starts_with("ble:") || id.starts_with("radar:") || (id.starts_with("toshiba:") && id.ends_with("/temp_piece_c")) || id == "musique:enceinte/lecture";
    evenements.then_some("evenements")
}

pub fn construire(a: &Amonts, c: &Config) -> Option<Registre> {
    let (lieux, affectations) = (a.json("lieux")?, &a.json("lieux")?["affectations"]);
    a.json("registre")?;
    let objets = a.json("objets")?.as_array()?;
    let nom_zone = |z: &Value| c.maison.zones.get(texte(z, "id")).cloned().unwrap_or_else(|| couper(texte(z, "nom")));
    let vide = vec![];
    let zones: Vec<Zone> = lieux["zones"].as_array().unwrap_or(&vide).iter().map(|z| {
        let id = texte(z, "id");
        let exterieur = texte(z, "genre") == "exterieur";
        Zone {
            id: id.into(),
            nom: texte(z, "nom").into(),
            court: nom_zone(z),
            etage: z["etage"].as_str().map(str::to_string).or_else(|| c.maison.exterieurs.get(id).cloned()),
            exterieur,
        }
    }).collect();
    let etages = lieux["etages"].as_array().unwrap_or(&vide).iter().map(|e| Etage { id: texte(e, "id").into(), nom: texte(e, "nom").into(), niveau: e["niveau"].as_i64().unwrap_or(0) }).collect();

    let mut par_objet: HashMap<&str, Vec<&Value>> = HashMap::new();
    for p in a.liste("registre", "/points") {
        par_objet.entry(texte(p, "objet")).or_default().push(p);
    }
    let volume_max = a.liste("valeurs", "/valeurs").iter().find(|v| texte(v, "point") == "musique:enceinte/volume_max").and_then(|v| v["valeur"].as_f64());
    let teinte = |id: &str| {
        let n: i64 = id.strip_prefix("matter:")?.parse().ok()?;
        let v = &a.liste("matter", "/nodes").iter().find(|x| x["node_id"].as_i64() == Some(n))?["values"];
        let k = |cle: &str| v[cle].as_f64().filter(|m| *m > 0.0).map(|m| (1e6 / m).round());
        Some((k("ct_max_mireds")?, k("ct_min_mireds")?))
    };
    let point = |p: &&Value| {
        let (id, cle, r#type) = (texte(p, "id"), texte(p, "cle"), texte(p, "type"));
        if points::ecarte(cle, r#type) {
            return None;
        }
        let bornes = match cle {
            "brightness_pct" => Some((1.0, 100.0)),
            "color_temp_k" => Some(teinte(texte(p, "objet")).unwrap_or((2200.0, 6500.0))),
            "target_temp" => Some((17.0, 30.0)),
            "volume" => volume_max.map(|m| (0.0, m)),
            _ => None,
        };
        let nom = texte(p, "nom");
        Some(PointDef {
            cle: cle.into(),
            nom: nom.split_once(" · ").map_or(nom, |x| x.1).into(),
            r#type: points::type_affiche(cle, r#type).into(),
            unite: p["unite"].as_str().map(str::to_string),
            libelles: p["valeurs"].as_array().map(|l| l.iter().map(|x| (x["valeur"].to_string().trim_matches('"').to_string(), texte(x, "libelle").to_string())).collect()),
            actions: p["commande"]["actions"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            min: bornes.map(|b| b.0),
            max: bornes.map(|b| b.1),
            historique: historique(id, p),
        })
    };

    let courts = a.preferences.get("courts").map(|p| &p.valeur);
    let habituels = liste(&a.preferences, "intermittents");
    let masques = liste(&a.preferences, "masques");
    let contient = |l: &[String], id: &str| l.iter().any(|x| x == id);
    // Le mode de la maison a sa carte : ses points sont servis, ce n'est pas un appareil.
    let objets = objets.iter().filter(|o| texte(o, "genre") != "mode").map(|o| {
        let (id, nom) = (texte(o, "id"), texte(o, "nom"));
        let lieu = affectations[id].as_str().map(str::to_string);
        let genre = genre(id, texte(o, "genre"), c);
        let de_zone = || zones.iter().find(|z| Some(&z.id) == lieu.as_ref()).filter(|_| matches!(genre.as_str(), "lampe" | "clim" | "presence" | "climat" | "mouvement")).map(|z| z.court.clone());
        let court = courts.and_then(|x| x[id].as_str()).map(str::to_string)
            .or_else(|| c.maison.courts.get(id).or_else(|| c.maison.courts.get(nom)).cloned())
            .or_else(de_zone)
            .unwrap_or_else(|| couper(nom));
        Objet {
            court,
            lieu: lieu.clone(),
            points: par_objet.get(id).map(|l| l.iter().filter_map(point).collect()).unwrap_or_default(),
            // Un départ protégé ne l'est que des automatismes : ici, on le coupe après confirmation.
            protege: contient(&c.commandes.proteges, id) || (o["protege"] == true && !matches!(id.split(':').next(), Some("tasmota" | "shelly"))),
            intermittent: contient(&c.maison.intermittents, id) || habituels.contains(&id),
            masque: contient(&c.maison.masques, id) || masques.contains(&id),
            hors_piece: contient(&c.maison.hors_piece, id),
            page: Some(format!(":8092/#/appareils?appareil={}", encoder(id))),
            genre,
            id: id.into(),
            nom: nom.into(),
        }
    }).collect();
    Some(Registre { etages, zones, objets })
}

#[cfg(test)]
mod tests {
    use super::super::essai::maison;
    use super::*;
    use crate::config::essai;
    use crate::preferences::Preference;
    use serde_json::json;

    #[test]
    fn objets_genres_et_noms_courts() {
        let mut a = maison();
        a.preferences.insert("courts".into(), Preference { version: 1, valeur: json!({"matter:40": "Radiateur"}) });
        a.preferences.insert("masques".into(), Preference { version: 1, valeur: json!(["matter:16"]) });
        let r = construire(&a, &essai()).unwrap();
        let o = |id: &str| r.objets.iter().find(|o| o.id == id).unwrap();
        let vus: Vec<_> = r.objets.iter().map(|o| (o.genre.as_str(), o.court.as_str())).collect();
        assert_eq!(vus, [
            ("lampe", "Chambre 1"), ("climat", "Entrée"), ("prise", "Frigo 3"), ("presence", "Bain 3"), ("mouvement", "Porte séjour 1"), ("clim", "Shorai-31"),
            ("batterie", "Batterie"), ("energie", "Commutateur"), ("prise", "Radiateur"), ("energie", "Inconnu"),
        ]);
        assert!(o("matter:8").protege && !o("matter:2").protege && o("matter:16").masque && o("matter:8").points.is_empty());
        assert_eq!(o("matter:2").page.as_deref(), Some(":8092/#/appareils?appareil=matter%3A2"));
        assert_eq!(couper("Un nouvel appareil au nom très long"), "Un nouvel");
        assert_eq!(couper("Anticonstitutionnellement"), "Anticonstituti");
        let e = r.zones.iter().find(|z| z.id == "escalier-3").unwrap();
        assert_eq!((e.exterieur, e.etage.as_deref()), (true, Some("etage-3")));
    }

    #[test]
    fn definitions_de_points() {
        let r = construire(&maison(), &essai()).unwrap();
        let p = |id: &str| &r.objets.iter().find(|o| o.id == id).unwrap().points;
        let l = p("matter:2");
        assert_eq!(l.iter().map(|p| p.cle.as_str()).collect::<Vec<_>>(), ["on", "color_temp_k"], "bruit écarté");
        assert_eq!((l[1].min, l[1].max, l[1].historique, l[0].nom.as_str()), (Some(2203.0), Some(6536.0), Some("evenements"), "on"));
        assert_eq!(p("ble:000000000001")[0].r#type, "booleen");
        assert_eq!(p("ats:chint")[0].libelles.as_ref().unwrap()["1"], "automatique");
        assert_eq!(p("victron:smartshunt")[0].historique, Some("serie"));
        assert!(p("toshiba:Shorai-31").is_empty(), "les points de type objet restent dans le service");
    }
}
