//! Suppression d'un morceau : ses fichiers passent dans `.corbeille/`, à la racine de leur dossier (même
//! disque, donc sans copie), et ses lignes de la base sont gardées avec eux. « Remettre » rend tout, cœur et
//! listes compris. Rien n'est effacé pour de bon avant le délai de la configuration, ou un ordre exprès.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{params, params_from_iter, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::scan::{maintenant, Coeur};
use crate::stockage::Stockage;

/// Nom caché : ni lu par le passage, ni montré par le partage Windows.
const DOSSIER: &str = ".corbeille";

/// `Err` est un refus à montrer, pas une panne.
type Reponse<T> = anyhow::Result<Result<T, String>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Fichier {
    source: String,
    cle: String,
    /// Nom dans la corbeille.
    garde: String,
    octets: i64,
}

/// Tout ce qu'il faut pour remettre un morceau.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Fiche {
    fichiers: Vec<Fichier>,
    /// Lignes de `titres`, une par copie.
    titres: Vec<Map<String, Value>>,
    /// (titre, date du cœur)
    favoris: Vec<(i64, i64)>,
    /// (liste, rang, titre)
    listes: Vec<(i64, i64, i64)>,
}

/// (numéro, date, titre, artiste, fiche)
type Jete = (i64, i64, String, Option<String>, Fiche);

#[derive(Debug, Clone)]
pub struct Copie {
    pub id: i64,
    pub source: String,
    pub cle: String,
    pub octets: i64,
}

fn nom_garde(id: i64, cle: &str) -> String {
    let nom = cle.rsplit('/').next().unwrap_or(cle);
    // 255 octets au plus pour un nom de fichier : un nom trop long ne garde que son extension.
    if nom.len() <= 200 { format!("{id}-{nom}") } else { format!("{id}.{}", nom.rsplit('.').next().unwrap_or("audio")) }
}

fn json_de(v: ValueRef) -> Value {
    match v {
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(x) => json!(x),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
    }
}

fn sql_de(v: &Value) -> Sql {
    match v {
        Value::Number(n) => n.as_i64().map(Sql::Integer).or(n.as_f64().map(Sql::Real)).unwrap_or(Sql::Null),
        Value::String(t) => Sql::Text(t.clone()),
        _ => Sql::Null,
    }
}

impl Stockage {
    /// Toutes les copies du morceau, celle demandée d'abord.
    pub fn copies(&self, id: i64) -> anyhow::Result<Vec<Copie>> {
        let mut s = self.c.prepare(
            "SELECT d.id, d.source, d.cle, coalesce(d.taille, 0) FROM titres t JOIN titres d ON d.id = t.id OR d.groupe = t.groupe
             WHERE t.id = ?1 ORDER BY d.id <> t.id, d.source, d.cle",
        )?;
        let r = s.query_map([id], |r| Ok(Copie { id: r.get(0)?, source: r.get(1)?, cle: r.get(2)?, octets: r.get(3)? }))?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    fn jeter(&mut self, copies: &[Copie], fichiers: Vec<Fichier>, titre: &str, artiste: Option<&str>, ts: i64) -> anyhow::Result<i64> {
        let mut f = Fiche { fichiers, ..Default::default() };
        let tx = self.c.transaction()?;
        for c in copies {
            {
                let mut s = tx.prepare("SELECT * FROM titres WHERE id = ?1")?;
                let noms: Vec<String> = s.column_names().iter().map(|n| n.to_string()).collect();
                let ligne = s.query_row([c.id], |r| {
                    noms.iter().enumerate().map(|(i, n)| Ok((n.clone(), json_de(r.get_ref(i)?)))).collect::<rusqlite::Result<Map<_, _>>>()
                })?;
                f.titres.push(ligne);
                f.favoris.extend(tx.query_row("SELECT titre, ts FROM favoris WHERE titre = ?1", [c.id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?);
                let mut s = tx.prepare(
                    "SELECT liste, (SELECT count(*) FROM liste_titres a WHERE a.liste = l.liste AND a.position < l.position), titre
                     FROM liste_titres l WHERE titre = ?1 ORDER BY liste, position",
                )?;
                let rangs = s.query_map([c.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
                f.listes.extend(rangs);
            }
        }
        // Les cœurs, les places dans les listes et les paroles partent avec les lignes.
        for c in copies {
            tx.execute("DELETE FROM titres WHERE id = ?1", [c.id])?;
        }
        tx.execute("INSERT INTO corbeille (ts, titre, artiste, fiche) VALUES (?1, ?2, ?3, ?4)", params![ts, titre, artiste, serde_json::to_string(&f)?])?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    fn fiche(&self, id: i64) -> anyhow::Result<Option<Fiche>> {
        let lue: Option<String> = self.c.query_row("SELECT fiche FROM corbeille WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(lue.map(|t| serde_json::from_str(&t)).transpose()?)
    }

    pub fn a_la_corbeille(&self) -> anyhow::Result<i64> {
        Ok(self.c.query_row("SELECT count(*) FROM corbeille", [], |r| r.get(0))?)
    }

    fn oublier_fiche(&self, id: i64) -> anyhow::Result<()> {
        self.c.execute("DELETE FROM corbeille WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Remet les lignes d'une fiche. Un titre relu entre-temps garde sa nouvelle ligne et retrouve cœur et listes.
    fn reposer(&mut self, id: i64, f: &Fiche, ts: i64) -> anyhow::Result<()> {
        let tx = self.c.transaction()?;
        let colonnes: Vec<String> = tx.prepare("SELECT * FROM titres LIMIT 0")?.column_names().iter().map(|n| n.to_string()).collect();
        let mut places = std::collections::HashMap::new();
        for t in &f.titres {
            let ancien = t["id"].as_i64().unwrap_or(0);
            let deja: Option<i64> = tx
                .query_row("SELECT id FROM titres WHERE source = ?1 AND cle = ?2", params![sql_de(&t["source"]), sql_de(&t["cle"])], |r| r.get(0))
                .optional()?;
            if deja.is_none() {
                let ici: Vec<&String> = colonnes.iter().filter(|c| t.contains_key(*c)).collect();
                let noms: Vec<&str> = ici.iter().map(|c| c.as_str()).collect();
                let points = vec!["?"; ici.len()].join(",");
                tx.execute(
                    &format!("INSERT INTO titres ({}) VALUES ({points})", noms.join(",")),
                    params_from_iter(ici.iter().map(|c| sql_de(&t[c.as_str()]))),
                )?;
            }
            places.insert(ancien, deja.unwrap_or(ancien));
        }
        for (t, quand) in &f.favoris {
            tx.execute("INSERT OR IGNORE INTO favoris (titre, ts) VALUES (?1, ?2)", params![places.get(t), quand])?;
        }
        let mut faites = std::collections::BTreeMap::<i64, Vec<i64>>::new();
        for (liste, rang, t) in &f.listes {
            let connue = tx.query_row("SELECT 1 FROM listes WHERE id = ?1", [liste], |_| Ok(())).optional()?.is_some();
            let Some(t) = places.get(t).filter(|_| connue) else { continue };
            if let std::collections::btree_map::Entry::Vacant(e) = faites.entry(*liste) {
                let mut s = tx.prepare("SELECT titre FROM liste_titres WHERE liste = ?1 ORDER BY position")?;
                let v = s.query_map([liste], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
                e.insert(v);
            }
            let v = faites.get_mut(liste).expect("lue");
            v.insert((*rang as usize).min(v.len()), *t);
        }
        for (liste, v) in &faites {
            tx.execute("DELETE FROM liste_titres WHERE liste = ?1", [liste])?;
            for (i, t) in v.iter().enumerate() {
                tx.execute("INSERT INTO liste_titres VALUES (?1, ?2, ?3)", params![liste, i as i64, t])?;
            }
            tx.execute("UPDATE listes SET maj_ts = ?2 WHERE id = ?1", [liste, &ts])?;
        }
        tx.execute("DELETE FROM corbeille WHERE id = ?1", [id])?;
        tx.commit()?;
        self.regrouper()
    }

    /// Le dernier supprimé d'abord.
    fn fiches(&self) -> anyhow::Result<Vec<Jete>> {
        let mut s = self.c.prepare("SELECT id, ts, titre, artiste, fiche FROM corbeille ORDER BY id DESC")?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get::<_, String>(4)?)))?;
        r.map(|l| l.map_err(anyhow::Error::from).and_then(|(a, b, c, d, f)| Ok((a, b, c, d, serde_json::from_str(&f)?)))).collect()
    }
}

/// Phrase pour un déplacement refusé par le disque.
fn dire(e: &std::io::Error, source: &str) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => format!("le service musique n'a pas le droit d'écrire dans « {source} »"),
        _ => format!("« {source} » : {e}"),
    }
}

fn deplacer(de: &Path, vers: &Path) -> std::io::Result<()> {
    if let Some(d) = vers.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::rename(de, vers)
}

impl Coeur {
    fn racine(&self, source: &str) -> Option<PathBuf> {
        self.config.dossiers.iter().find(|d| d.nom == source).map(|d| d.chemin.clone()).filter(|c| std::fs::read_dir(c).is_ok())
    }

    /// Ce que `supprimer` emporterait.
    pub fn copies(&self, id: i64) -> anyhow::Result<Option<Value>> {
        let b = self.base();
        let Some(t) = b.un(id)? else { return Ok(None) };
        let copies: Vec<_> = b.copies(id)?.iter().map(|c| json!({"source": c.source, "fichier": (c.source != "youtube").then_some(&c.cle), "octets": c.octets})).collect();
        Ok(Some(json!({"titre": t.titre, "artiste": t.artiste, "copies": copies, "jours": self.config.corbeille.jours})))
    }

    /// Met un morceau à la corbeille, toutes copies réunies : tout ou rien. Bloquant.
    pub fn supprimer(&self, id: i64) -> Reponse<Value> {
        let mut b = self.base();
        let Some(t) = b.un(id)? else { return Ok(Err("ce titre n'est plus dans la bibliothèque".into())) };
        let copies = b.copies(id)?;
        let mut deplaces: Vec<(PathBuf, PathBuf)> = vec![];
        let mut fichiers = vec![];
        let mut echec = None;
        for c in copies.iter().filter(|c| c.source != "youtube") {
            let Some(r) = self.racine(&c.source) else {
                echec = Some(format!("le dossier « {} » n'est pas joignable", c.source));
                break;
            };
            let garde = nom_garde(c.id, &c.cle);
            let (de, vers) = (r.join(&c.cle), r.join(DOSSIER).join(&garde));
            match deplacer(&de, &vers) {
                Ok(()) => {
                    deplaces.push((de, vers));
                    fichiers.push(Fichier { source: c.source.clone(), cle: c.cle.clone(), garde, octets: c.octets });
                }
                // Déjà effacé à la main : il ne reste que sa ligne.
                Err(e) if e.kind() == ErrorKind::NotFound && !de.exists() => {}
                Err(e) => {
                    echec = Some(dire(&e, &c.source));
                    break;
                }
            }
        }
        let n = fichiers.len();
        let fait = match echec {
            None => b.jeter(&copies, fichiers, &t.titre, t.artiste.as_deref(), maintenant()).map(Ok),
            Some(e) => Ok(Err(format!("{e} : rien n'est supprimé"))),
        };
        if !matches!(fait, Ok(Ok(_))) {
            for (de, vers) in deplaces {
                if let Err(e) = std::fs::rename(&vers, &de) {
                    tracing::error!("{} non remis à sa place : {e}", vers.display());
                }
            }
        }
        Ok(fait?.map(|corbeille| {
            tracing::info!("corbeille : « {} », {n} fichiers", t.titre);
            json!({"corbeille": corbeille, "titre": t.titre, "copies": copies.len(), "fichiers": n, "jours": self.config.corbeille.jours})
        }))
    }

    /// Bloquant.
    pub fn remettre(&self, id: i64) -> Reponse<Value> {
        let mut b = self.base();
        let Some(f) = b.fiche(id)? else { return Ok(Err("ce morceau n'est plus dans la corbeille".into())) };
        let mut voulus = vec![];
        for x in &f.fichiers {
            let Some(r) = self.racine(&x.source) else { return Ok(Err(format!("le dossier « {} » n'est pas joignable", x.source))) };
            let (de, vers) = (r.join(DOSSIER).join(&x.garde), r.join(&x.cle));
            if vers.exists() {
                return Ok(Err(format!("un fichier du même nom est revenu dans « {} » : {}", x.source, x.cle)));
            }
            voulus.push((de, vers, &x.source));
        }
        let mut faits: Vec<(&PathBuf, &PathBuf)> = vec![];
        for (de, vers, source) in &voulus {
            if let Err(e) = deplacer(de, vers) {
                for (de, vers) in faits {
                    let _ = std::fs::rename(vers, de);
                }
                return Ok(Err(if e.kind() == ErrorKind::NotFound { "le fichier n'est plus dans la corbeille".into() } else { dire(&e, source) }));
            }
            faits.push((de, vers));
        }
        b.reposer(id, &f, maintenant())?;
        tracing::info!("corbeille : morceau {id} remis, {} fichiers", f.fichiers.len());
        Ok(Ok(json!({"remis": id, "fichiers": f.fichiers.len()})))
    }

    pub fn corbeille(&self) -> anyhow::Result<Value> {
        let jours = self.config.corbeille.jours;
        let l: Vec<_> = self.base().fiches()?.into_iter().map(|(id, ts, titre, artiste, f)| {
            let octets: i64 = f.fichiers.iter().map(|x| x.octets).sum();
            json!({"id": id, "titre": titre, "artiste": artiste, "ts": ts, "fin_ts": ts + jours * 86_400, "octets": octets, "fichiers": f.fichiers.len()})
        }).collect();
        Ok(json!({"jours": jours, "octets": l.iter().filter_map(|x| x["octets"].as_i64()).sum::<i64>(), "morceaux": l}))
    }

    /// Efface pour de bon les morceaux supprimés avant cette date. Un disque absent garde les siens. Bloquant.
    pub fn vider(&self, avant_ts: i64) -> anyhow::Result<Value> {
        let b = self.base();
        let (mut effaces, mut restes, mut octets) = (0, 0, 0);
        for (id, ts, _, _, f) in b.fiches()? {
            if ts >= avant_ts {
                continue;
            }
            let mut tout = true;
            for x in &f.fichiers {
                match self.racine(&x.source).map(|r| std::fs::remove_file(r.join(DOSSIER).join(&x.garde))) {
                    Some(Ok(())) => octets += x.octets,
                    Some(Err(e)) if e.kind() == ErrorKind::NotFound => {}
                    Some(Err(e)) => {
                        tracing::warn!("corbeille : {}", dire(&e, &x.source));
                        tout = false;
                    }
                    None => tout = false,
                }
            }
            if tout {
                b.oublier_fiche(id)?;
                effaces += 1;
            } else {
                restes += 1;
            }
        }
        if effaces > 0 {
            tracing::info!("corbeille : {effaces} morceaux effacés, {} Mo", octets / 1_000_000);
        }
        Ok(json!({"effaces": effaces, "restes": restes, "octets": octets}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio;
    use crate::config::Config;
    use crate::listes::Modification;
    use crate::sonos::TitreService;
    use crate::stockage::Demande;

    fn bibliotheque(nom: &str) -> (Coeur, PathBuf) {
        let d = crate::essai::dossier(nom);
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::create_dir_all(a.join("sous")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        audio::tests::wav(&a.join("sous/un.wav"), 0.5, 1, "a");
        audio::tests::wav(&b.join("un.wav"), 0.5, 1, "a");
        audio::tests::wav(&a.join("deux.wav"), 0.25, 1, "b");
        let c = Config::analyser(&format!(
            "[stockage]\nbase='{}'\n[[dossiers]]\nnom='a'\nchemin='{}'\n[[dossiers]]\nnom='b'\nchemin='{}'\n",
            d.join("m.db").display(), a.display(), b.display()
        ))
        .unwrap();
        let base = Stockage::ouvrir(&c.stockage.base).unwrap();
        let c = Coeur::nouveau(c, base);
        assert!(c.passer());
        (c, d)
    }
    fn titres(c: &Coeur) -> Vec<(i64, String, i64)> {
        c.base().chercher(&Demande { limite: 50, ..Default::default() }).unwrap().0.into_iter().map(|t| (t.id, t.titre, t.copies)).collect()
    }

    #[test]
    fn supprimer_puis_remettre() {
        let (c, d) = bibliotheque("corbeille-remettre");
        let avant = titres(&c);
        let id = avant.iter().find(|t| t.1 == "un").expect("les deux copies sont réunies").0;
        let autre = avant.iter().find(|t| t.1 == "deux").unwrap().0;
        let liste = c.base().creer_liste("Soir", vec![id, autre], 1).unwrap().unwrap()["id"].as_i64().unwrap();
        c.base().marquer_favori(id, true, 5).unwrap();
        let vues = c.copies(id).unwrap().unwrap();
        assert_eq!((vues["copies"].as_array().unwrap().len(), vues["jours"].as_i64()), (2, Some(30)));

        let r = c.supprimer(id).unwrap().unwrap();
        assert_eq!((r["copies"].as_i64(), r["fichiers"].as_i64()), (Some(2), Some(2)));
        assert!(!d.join("a/sous/un.wav").exists() && !d.join("b/un.wav").exists() && d.join("a/deux.wav").exists());
        assert_eq!(std::fs::read_dir(d.join("a/.corbeille")).unwrap().count() + std::fs::read_dir(d.join("b/.corbeille")).unwrap().count(), 2);
        assert_eq!(titres(&c).iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["deux"]);
        // Le passage ne lit pas la corbeille.
        assert!(c.passer());
        assert_eq!((titres(&c).len(), c.corbeille().unwrap()["morceaux"].as_array().unwrap().len()), (1, 1));
        assert!(c.supprimer(id).unwrap().is_err(), "déjà supprimé");

        let n = r["corbeille"].as_i64().unwrap();
        c.remettre(n).unwrap().unwrap();
        assert!(d.join("a/sous/un.wav").exists() && d.join("b/un.wav").exists());
        assert_eq!(titres(&c), avant, "mêmes titres, mêmes numéros");
        let (l, _) = c.base().chercher(&Demande { liste: Some(liste), limite: 9, ..Default::default() }).unwrap();
        assert_eq!((l.iter().map(|t| t.id).collect::<Vec<_>>(), l[0].favori), (vec![id, autre], true), "cœur et place dans la liste");
        assert!(c.passer());
        assert_eq!((titres(&c), c.corbeille().unwrap()["morceaux"].as_array().unwrap().len()), (avant, 0));
        assert!(c.remettre(n).unwrap().is_err());
    }

    #[test]
    fn rien_n_est_fait_a_moitie() {
        let (c, d) = bibliotheque("corbeille-moitie");
        let id = titres(&c).iter().find(|t| t.1 == "un").unwrap().0;
        // Un des deux dossiers est absent : l'autre fichier reste à sa place.
        std::fs::rename(d.join("b"), d.join("parti")).unwrap();
        let e = c.supprimer(id).unwrap().unwrap_err();
        assert!(e.contains("« b »") && e.contains("rien n'est supprimé"), "{e}");
        assert!(d.join("a/sous/un.wav").exists());
        std::fs::rename(d.join("parti"), d.join("b")).unwrap();
        let n = c.supprimer(id).unwrap().unwrap()["corbeille"].as_i64().unwrap();
        // Un fichier du même nom est revenu : la remise est refusée, la corbeille est gardée.
        audio::tests::wav(&d.join("b/un.wav"), 0.4, 1, "c");
        assert!(c.remettre(n).unwrap().unwrap_err().contains("du même nom"));
        assert!(!d.join("a/sous/un.wav").exists());
        // Vider : rien avant l'échéance, tout ensuite.
        assert_eq!(c.vider(maintenant() - 86_400).unwrap()["effaces"], 0);
        std::fs::rename(d.join("b"), d.join("parti")).unwrap();
        assert_eq!((c.vider(i64::MAX).unwrap()["effaces"].as_i64(), c.corbeille().unwrap()["morceaux"].as_array().unwrap().len()), (Some(0), 1), "disque absent");
        std::fs::rename(d.join("parti"), d.join("b")).unwrap();
        assert_eq!(c.vider(i64::MAX).unwrap()["effaces"], 1);
        assert_eq!(std::fs::read_dir(d.join("a/.corbeille")).unwrap().count() + std::fs::read_dir(d.join("b/.corbeille")).unwrap().count(), 0);
        assert!(d.join("b/un.wav").exists(), "le fichier revenu n'est pas touché");
    }

    #[test]
    fn titre_youtube_et_numeros() {
        let mut b = Stockage::memoire();
        let t = |id: &str| TitreService { id: id.into(), adresse: format!("x:{id}?sid=284"), titre: id.into(), artiste: None, album: None, duree_ms: 1000 };
        b.poser_liste("L", &[t("A"), t("B")], 1).unwrap();
        let c = Coeur::nouveau(Config::analyser("[stockage]\nbase='x.db'\n").unwrap(), b);
        let id = c.base().id_de("youtube", "B").unwrap().unwrap();
        let n = c.supprimer(id).unwrap().unwrap()["corbeille"].as_i64().unwrap();
        // L'enceinte peut encore avoir l'ancien numéro dans sa file : il ne doit jamais désigner un autre titre.
        c.base().poser_liste("M", &[t("C")], 2).unwrap();
        let neuf = c.base().id_de("youtube", "C").unwrap().unwrap();
        assert!(neuf > id, "{neuf} n'est pas l'ancien {id}");
        c.remettre(n).unwrap().unwrap();
        assert_eq!(c.base().id_de("youtube", "B").unwrap(), Some(id));
        let l = c.base().listes().unwrap();
        assert_eq!(l.iter().find(|l| l["nom"] == "L").unwrap()["titres"], 2);
        // Revenu entre-temps sous un autre numéro : sa nouvelle ligne est gardée.
        let n = c.supprimer(id).unwrap().unwrap()["corbeille"].as_i64().unwrap();
        c.base().poser_liste("N", &[t("B")], 3).unwrap();
        c.remettre(n).unwrap().unwrap();
        let ici = c.base().id_de("youtube", "B").unwrap().unwrap();
        assert!(ici > neuf);
        let m = c.base().modifier_liste(1, Modification::Retirer { rang: 1, titre: ici }, 4).unwrap();
        assert!(m.is_ok(), "remis à son rang : {m:?}");
    }

    #[test]
    fn noms_gardes() {
        assert_eq!(nom_garde(7, "a/b/Un air.flac"), "7-Un air.flac");
        assert_eq!(nom_garde(7, &format!("{}.mp3", "é".repeat(150))), "7.mp3");
    }
}
