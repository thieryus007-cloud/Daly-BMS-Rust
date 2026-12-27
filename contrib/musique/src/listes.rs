//! Listes composées par l'utilisateur, et titres qui n'existent que chez YouTube Music. Une modification
//! donne le rang et le titre vus par la page : elle est refusée si la liste a changé entre-temps.

use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auto;
use crate::groupes::{plat, premier_artiste};
use crate::lecteur::AJOUT_MAX;
use crate::stockage::{Stockage, COLONNE_COEUR, PRINCIPAL};

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Modification {
    /// À la fin ; un titre déjà présent n'est pas ajouté une deuxième fois.
    Ajouter { titres: Vec<i64> },
    /// `rang` : à partir de 0.
    Retirer { rang: usize, titre: i64 },
    /// Le titre prend le rang `vers`.
    Deplacer { rang: usize, titre: i64, vers: usize },
    Renommer { nom: String },
    Supprimer,
}

/// Résultat d'une demande : `Err` est un refus à montrer, pas une panne.
type Reponse<T> = anyhow::Result<Result<T, String>>;

fn nom_correct(nom: &str) -> Result<String, String> {
    let nom = nom.trim().to_string();
    if nom.is_empty() || nom.chars().count() > 100 {
        return Err("nom de liste : de 1 à 100 caractères".into());
    }
    // Un automatisme désigne une liste par son nom : celui d'une liste automatique est déjà pris.
    let bas = nom.to_lowercase();
    match auto::LISTES.iter().find(|(cle, n, _)| *cle == bas || n.to_lowercase() == bas) {
        Some(_) => Err(format!("« {nom} » est le nom d'une liste automatique")),
        None => Ok(nom),
    }
}

impl Stockage {
    /// Le nom est-il libre, à la casse près ? `sauf` : la liste qu'on renomme.
    fn nom_libre(&self, nom: &str, sauf: i64) -> Reponse<String> {
        let nom = match nom_correct(nom) {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        let bas = nom.to_lowercase();
        let pris = self.listes()?.iter().any(|l| l["id"] != sauf && l["nom"].as_str().is_some_and(|n| n.to_lowercase() == bas));
        Ok(if pris { Err(format!("une liste « {nom} » existe déjà")) } else { Ok(nom) })
    }

    pub fn creer_liste(&mut self, nom: &str, titres: Vec<i64>, ts: i64) -> Reponse<Value> {
        let nom = match self.nom_libre(nom, 0)? {
            Ok(n) => n,
            Err(e) => return Ok(Err(e)),
        };
        self.c.execute("INSERT INTO listes (nom, maj_ts) VALUES (?1, ?2)", params![nom, ts])?;
        let id = self.c.last_insert_rowid();
        if titres.is_empty() {
            return Ok(Ok(json!({"id": id, "nom": nom, "titres": 0, "ajoutes": 0})));
        }
        Ok(self.modifier_liste(id, Modification::Ajouter { titres }, ts)?.map(|mut v| {
            v["nom"] = json!(nom);
            v
        }))
    }

    pub fn modifier_liste(&mut self, id: i64, m: Modification, ts: i64) -> Reponse<Value> {
        let connue = self.c.query_row("SELECT 1 FROM listes WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some();
        if !connue {
            return Ok(Err("cette liste n'existe plus".into()));
        }
        let lue: Vec<i64> = {
            let mut s = self.c.prepare("SELECT titre FROM liste_titres WHERE liste = ?1 ORDER BY position")?;
            let r = s.query_map([id], |r| r.get(0))?;
            r.collect::<Result<_, _>>()?
        };
        let mut v = lue.clone();
        let change = || Ok(Err("la liste a changé : elle est à relire".to_string()));
        match m {
            Modification::Supprimer => {
                self.c.execute("DELETE FROM listes WHERE id = ?1", [id])?;
                return Ok(Ok(json!({"id": id, "supprimee": true})));
            }
            Modification::Renommer { nom } => {
                return Ok(match self.nom_libre(&nom, id)? {
                    Ok(nom) => {
                        self.c.execute("UPDATE listes SET nom = ?2, maj_ts = ?3 WHERE id = ?1", params![id, nom, ts])?;
                        Ok(json!({"id": id, "nom": nom}))
                    }
                    Err(e) => Err(e),
                });
            }
            Modification::Ajouter { titres } => {
                for t in titres {
                    if !v.contains(&t) && self.un(t)?.is_some() {
                        v.push(t);
                    }
                }
                if v.len() > lue.len() && v.len() > AJOUT_MAX {
                    return Ok(Err(format!("{AJOUT_MAX} titres au plus dans une liste")));
                }
            }
            Modification::Retirer { rang, titre } => {
                if v.get(rang) != Some(&titre) {
                    return change();
                }
                v.remove(rang);
            }
            Modification::Deplacer { rang, titre, vers } => {
                if v.get(rang) != Some(&titre) || vers >= v.len() {
                    return change();
                }
                v.remove(rang);
                v.insert(vers, titre);
            }
        }
        if v != lue {
            let tx = self.c.transaction()?;
            tx.execute("DELETE FROM liste_titres WHERE liste = ?1", [id])?;
            {
                let mut s = tx.prepare("INSERT INTO liste_titres VALUES (?1, ?2, ?3)")?;
                for (i, t) in v.iter().enumerate() {
                    s.execute(params![id, i as i64, t])?;
                }
            }
            tx.execute("UPDATE listes SET maj_ts = ?2 WHERE id = ?1", [id, ts])?;
            tx.commit()?;
        }
        Ok(Ok(json!({"id": id, "titres": v.len(), "ajoutes": v.len().saturating_sub(lue.len())})))
    }

    /// Titres YouTube Music sans fichier local, réunis par album. Les favoris d'abord, puis les plus
    /// écoutés, puis les albums dont le plus de titres sont dans la bibliothèque.
    pub fn sans_copie_locale(&self) -> anyhow::Result<Vec<Value>> {
        struct Album {
            artiste: Option<String>,
            album: Option<String>,
            pochette_de: i64,
            favoris: i64,
            ecoutes: i64,
            titres: Vec<Value>,
        }
        let ecoutes = self.ecoutes_par_morceau()?;
        let mut s = self.c.prepare(&format!(
            "SELECT t.id, t.titre, t.artiste, t.album, {COLONNE_COEUR} IS NOT NULL, coalesce(t.groupe, t.id) FROM titres t
             WHERE t.source = 'youtube' AND t.disponible AND {PRINCIPAL} ORDER BY t.album, t.titre, t.id"
        ))?;
        let lus = s.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, bool>(4)?, r.get::<_, i64>(5)?))
        })?;
        let mut rangs = std::collections::HashMap::new();
        let mut v: Vec<Album> = vec![];
        for l in lus {
            let (id, titre, artiste, album, favori, groupe) = l?;
            let cle = match &album {
                Some(a) => format!("{}|{}", premier_artiste(artiste.as_deref().unwrap_or("")), plat(a)),
                None => format!("titre {id}"),
            };
            let i = *rangs.entry(cle).or_insert(v.len());
            if i == v.len() {
                v.push(Album { artiste, album, pochette_de: id, favoris: 0, ecoutes: 0, titres: vec![] });
            }
            let n = ecoutes.get(&groupe).copied().unwrap_or(0);
            v[i].favoris += i64::from(favori);
            v[i].ecoutes += n;
            v[i].titres.push(json!({"id": id, "titre": titre, "favori": favori, "ecoutes": n}));
        }
        v.sort_by_key(|a| std::cmp::Reverse((a.favoris, a.ecoutes, a.titres.len())));
        Ok(v.into_iter()
            .map(|a| {
                json!({"artiste": a.artiste, "album": a.album, "pochette_de": a.pochette_de, "favoris": a.favoris,
                    "ecoutes": a.ecoutes, "titres": a.titres})
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sonos::TitreService;
    use crate::stockage::Demande;

    fn base(titres: &[(&str, &str, Option<&str>)]) -> Stockage {
        let mut s = Stockage::memoire();
        let v: Vec<_> = titres
            .iter()
            .map(|(t, a, al)| TitreService {
                id: format!("yt{t}"),
                adresse: format!("x-sonosapi-hls-static:yt{t}?sid=284&flags=8&sn=3"),
                titre: t.to_string(),
                artiste: Some(a.to_string()),
                album: al.map(Into::into),
                duree_ms: 180_000,
            })
            .collect();
        s.poser_liste("Import", &v, 1).unwrap();
        s
    }

    fn contenu(s: &Stockage, id: i64) -> Vec<i64> {
        s.chercher(&Demande { liste: Some(id), limite: 50, ..Default::default() }).unwrap().0.iter().map(|t| t.id).collect()
    }

    #[test]
    fn liste_composee_a_la_main() {
        let mut s = base(&[("Un", "A", None), ("Deux", "B", None), ("Trois", "C", None)]);
        let l = s.creer_liste(" Soirée ", vec![1, 2, 999], 5).unwrap().unwrap();
        assert_eq!((&l["nom"], &l["titres"]), (&json!("Soirée"), &json!(2)), "titre inconnu laissé de côté");
        let id = l["id"].as_i64().unwrap();
        let r = s.modifier_liste(id, Modification::Ajouter { titres: vec![2, 3] }, 6).unwrap().unwrap();
        assert_eq!((&r["titres"], &r["ajoutes"]), (&json!(3), &json!(1)), "pas de doublon");
        s.modifier_liste(id, Modification::Deplacer { rang: 2, titre: 3, vers: 0 }, 7).unwrap().unwrap();
        assert_eq!(contenu(&s, id), [3, 1, 2]);
        s.modifier_liste(id, Modification::Retirer { rang: 1, titre: 1 }, 8).unwrap().unwrap();
        assert_eq!(contenu(&s, id), [3, 2]);
        // Vue périmée : rien n'est touché.
        assert!(s.modifier_liste(id, Modification::Retirer { rang: 1, titre: 1 }, 9).unwrap().is_err());
        assert!(s.modifier_liste(id, Modification::Deplacer { rang: 0, titre: 3, vers: 2 }, 9).unwrap().is_err());
        assert_eq!(contenu(&s, id), [3, 2]);
        assert_eq!(s.titres_de_liste("soirée", 9).unwrap(), [3, 2]);
    }

    #[test]
    fn noms_uniques_et_suppression() {
        let mut s = base(&[("Un", "A", None)]);
        let id = s.creer_liste("Soirée", vec![1], 5).unwrap().unwrap()["id"].as_i64().unwrap();
        for nom in ["", "SOIRÉE", "mix", "Mes favoris", "import"] {
            assert!(s.creer_liste(nom, vec![], 5).unwrap().is_err(), "{nom}");
        }
        let r = |s: &mut Stockage, nom: &str| s.modifier_liste(id, Modification::Renommer { nom: nom.into() }, 6).unwrap();
        assert!(r(&mut s, "Import").is_err() && r(&mut s, "soirée").is_ok());
        s.modifier_liste(id, Modification::Supprimer, 7).unwrap().unwrap();
        assert!(s.modifier_liste(id, Modification::Supprimer, 7).unwrap().is_err());
        assert_eq!((s.listes().unwrap().len(), s.un(1).unwrap().is_some()), (1, true), "les titres restent");
    }

    #[test]
    fn titres_sans_fichier_local_par_album() {
        let mut s = base(&[("Un", "A", Some("X")), ("Deux", "A", Some("X")), ("Trois", "C", Some("Y")), ("Quatre", "D", None)]);
        s.marquer_favori(4, true, 1).unwrap();
        let v = s.sans_copie_locale().unwrap();
        let noms: Vec<_> = v.iter().map(|a| (a["artiste"].as_str().unwrap(), a["titres"].as_array().unwrap().len())).collect();
        assert_eq!(noms, [("D", 1), ("A", 2), ("C", 1)], "favori d'abord, puis l'album le plus fourni");
        // Le fichier arrive : le titre n'est plus à acheter.
        s.fichier_essai("Trois", "C", 180_000);
        assert_eq!(s.sans_copie_locale().unwrap().len(), 2);
    }
}
