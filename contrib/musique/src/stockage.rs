//! SQLite de la bibliothèque : titres (fichiers et YouTube Music), pochettes, listes, recherche
//! plein texte sans accents.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use serde_json::{json, Value};

use crate::audio::{Etiquettes, Son};
use crate::auto::{self, Moment, Trace};
use crate::groupes::{grouper, Morceau};
use crate::historique::{Ecoute, Fiche, REPRISE_S};
use crate::paroles::Gardees;
use crate::sonos::TitreService;

pub struct Stockage {
    pub(crate) c: Connection,
}

#[derive(Debug, Serialize)]
pub struct Titre {
    pub id: i64,
    pub source: String,
    pub titre: String,
    pub artiste: Option<String>,
    pub album: Option<String>,
    pub piste: Option<i64>,
    pub annee: Option<i64>,
    pub genre: Option<String>,
    pub duree_ms: i64,
    pub format: String,
    pub hz: Option<i64>,
    pub bits: Option<i64>,
    pub debit_kbps: Option<i64>,
    pub lufs: Option<f64>,
    pub pic_db: Option<f64>,
    pub pochette: bool,
    pub disponible: bool,
    pub analyse: bool,
    pub erreur: Option<String>,
    /// Nombre de copies du même son dans la bibliothèque (1 = pas de doublon).
    pub copies: i64,
    /// Autres sources disponibles du même morceau.
    pub aussi: Vec<String>,
    /// Titre joué à la place de celui-ci : la meilleure copie du morceau (lui-même si c'est lui).
    pub joue: i64,
    /// Morceau marqué d'un cœur, sur n'importe laquelle de ses copies.
    pub favori: bool,
}

/// Meilleure copie du morceau `t` : jouable, sans défaut, puis fichier local, sans perte, débit.
macro_rules! meilleur {
    () => {
        "coalesce((SELECT d.id FROM titres d WHERE d.groupe = t.groupe \
         ORDER BY d.disponible DESC, d.source = 'youtube' OR (d.lufs IS NOT NULL AND d.erreur IS NULL) DESC, \
         d.source <> 'youtube' DESC, d.bits IS NOT NULL DESC, d.debit_kbps DESC, length(d.titre), d.id LIMIT 1), t.id)"
    };
}

/// Date du cœur posé sur le morceau `t` ; NULL s'il n'en a pas.
macro_rules! coeur {
    () => {
        "(SELECT max(f.ts) FROM favoris f JOIN titres d ON d.id = f.titre WHERE d.id = t.id OR d.groupe = t.groupe)"
    };
}

/// L'artiste et la pochette manquants viennent d'une autre copie du morceau.
const COLONNES: &str = concat!(
    "t.id, t.source, t.titre, \
     coalesce(t.artiste, (SELECT d.artiste FROM titres d WHERE d.groupe = t.groupe AND d.artiste IS NOT NULL ORDER BY d.id LIMIT 1)), \
     t.album, t.piste, t.annee, t.genre, t.duree_ms, t.format, t.hz, t.bits, t.debit_kbps, t.lufs, t.pic_db, \
     t.pochette IS NOT NULL OR t.source = 'youtube' \
       OR EXISTS (SELECT 1 FROM titres d WHERE d.groupe = t.groupe AND (d.pochette IS NOT NULL OR d.source = 'youtube')), \
     t.disponible, t.analyse_ts IS NOT NULL, t.erreur, \
     CASE WHEN t.empreinte IS NULL THEN 1 ELSE (SELECT count(*) FROM titres d WHERE d.empreinte = t.empreinte) END, \
     (SELECT json_group_array(DISTINCT d.source) FROM titres d WHERE d.groupe = t.groupe AND d.source <> t.source AND d.disponible), ",
    meilleur!(),
    ", ",
    coeur!(),
    " IS NOT NULL"
);
/// Date du cœur du morceau `t`, ou NULL.
pub(crate) const COLONNE_COEUR: &str = coeur!();
/// Une ligne par morceau.
pub(crate) const PRINCIPAL: &str = concat!("t.id = ", meilleur!());

/// Copie retenue parmi celles du même son : disponible d'abord, puis la plus ancienne en base.
const RETENU: &str = "(t.empreinte IS NULL OR t.id = (SELECT d.id FROM titres d WHERE d.empreinte = t.empreinte \
     ORDER BY d.disponible DESC, d.id LIMIT 1))";

fn titre(r: &Row) -> rusqlite::Result<Titre> {
    Ok(Titre {
        id: r.get(0)?,
        source: r.get(1)?,
        titre: r.get(2)?,
        artiste: r.get(3)?,
        album: r.get(4)?,
        piste: r.get(5)?,
        annee: r.get(6)?,
        genre: r.get(7)?,
        duree_ms: r.get(8)?,
        format: r.get(9)?,
        hz: r.get(10)?,
        bits: r.get(11)?,
        debit_kbps: r.get(12)?,
        lufs: r.get(13)?,
        pic_db: r.get(14)?,
        pochette: r.get(15)?,
        disponible: r.get(16)?,
        analyse: r.get(17)?,
        erreur: r.get(18)?,
        copies: r.get(19)?,
        aussi: serde_json::from_str(&r.get::<_, String>(20)?).unwrap_or_default(),
        joue: r.get(21)?,
        favori: r.get(22)?,
    })
}

#[derive(Debug, Default, Clone)]
pub struct Demande {
    pub texte: String,
    pub source: Option<String>,
    pub liste: Option<i64>,
    /// Un titre de l'album voulu.
    pub album: Option<i64>,
    pub doublons: bool,
    pub limite: i64,
    pub decalage: i64,
}

/// Numéro d'un nouveau titre.
macro_rules! numero {
    () => {
        "(SELECT 1 + max((SELECT coalesce(max(id), 0) FROM titres), (SELECT coalesce(max(retire), 0) FROM numeros)))"
    };
}

/// Écoute retenue dans les statistiques : la moitié du titre ou 4 minutes.
const VRAIE: &str = "(ecoute_ms >= 240000 OR (duree_ms > 0 AND ecoute_ms * 2 >= duree_ms))";
/// Titre actuel de la bibliothèque pour ce son, où que soit le fichier aujourd'hui.
const TITRE_DU_SON: &str = "CASE WHEN son = '' THEN NULL WHEN son LIKE 'yt:%'
     THEN (SELECT id FROM titres t WHERE t.source = 'youtube' AND t.cle = substr(son, 4))
     ELSE (SELECT id FROM titres t WHERE t.empreinte = son ORDER BY t.disponible DESC, t.id LIMIT 1) END";

/// Morceau écouté, toutes copies réunies.
const MORCEAU: &str = "CASE WHEN son = '' THEN titre ELSE coalesce((SELECT 'g' || g.groupe FROM titres g WHERE g.id =
     (CASE WHEN son LIKE 'yt:%' THEN (SELECT id FROM titres t WHERE t.source = 'youtube' AND t.cle = substr(son, 4))
      ELSE (SELECT id FROM titres t WHERE t.empreinte = son ORDER BY t.disponible DESC, t.id LIMIT 1) END)), son) END";

const ORDRE_ALBUM: &str = "t.disque, t.piste, t.cle";

/// Piste d'un album, avec ce qu'il faut pour l'enchaîner aux autres.
#[derive(Debug, Clone, PartialEq)]
pub struct Piste {
    pub id: i64,
    pub source: String,
    pub cle: String,
    pub empreinte: Option<String>,
    pub lufs: Option<f64>,
    pub pic_db: Option<f64>,
    pub hz: Option<i64>,
    pub voies: Option<i64>,
    pub trames: Option<i64>,
}

/// Même source, même dossier et même nom d'album ; les dossiers « CD 1 », « Disque 2 » d'un
/// coffret comptent pour leur dossier parent.
fn cle_album(source: &str, cle: &str, album: &str) -> String {
    let mut d = cle.rsplit_once('/').map_or("", |x| x.0);
    let (parent, dernier) = d.rsplit_once('/').unwrap_or(("", d));
    let mot = dernier.trim_end_matches(|c: char| c.is_ascii_digit() || " -_.".contains(c)).to_lowercase();
    if matches!(mot.as_str(), "cd" | "disc" | "disk" | "disque") {
        d = parent;
    }
    format!("{source}\u{1f}{d}\u{1f}{album}")
}

/// Requête FTS5 : chaque mot en préfixe, entre guillemets pour neutraliser la syntaxe.
fn requete_fts(texte: &str) -> Option<String> {
    let mots: Vec<String> = texte
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .map(|m| format!("\"{m}\"*"))
        .collect();
    (!mots.is_empty()).then(|| mots.join(" "))
}

impl Stockage {
    pub fn ouvrir(chemin: &Path) -> anyhow::Result<Self> {
        if let Some(d) = chemin.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d)?;
        }
        Self::preparer(Connection::open(chemin)?)
    }

    /// Fichier local analysé, pour les essais.
    #[cfg(test)]
    pub fn fichier_essai(&mut self, titre: &str, artiste: &str, duree_ms: i64) {
        let e = Etiquettes { titre: titre.into(), artiste: Some(artiste.into()), duree_ms, ..Default::default() };
        self.poser_fichier("x", titre, 10, 1, "flac", &e, None, 1).unwrap();
        let id = self.id_de("x", titre).unwrap().unwrap();
        let s = Son { lufs: Some(-9.0), pic_db: Some(0.1), empreinte: titre.into(), duree_ms, trames: 48_000, erreurs: 0 };
        self.poser_son(id, &Ok(s), 1).unwrap();
        self.regrouper().unwrap();
    }

    #[cfg(test)]
    pub fn memoire() -> Self {
        Self::preparer(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn preparer(c: Connection) -> anyhow::Result<Self> {
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS pochettes (hache TEXT PRIMARY KEY, mime TEXT NOT NULL, image BLOB NOT NULL);
             CREATE TABLE IF NOT EXISTS titres (
               id INTEGER PRIMARY KEY,
               source TEXT NOT NULL, cle TEXT NOT NULL,
               adresse TEXT, taille INTEGER, modifie INTEGER,
               titre TEXT NOT NULL, artiste TEXT, artiste_album TEXT, album TEXT,
               piste INTEGER, disque INTEGER, annee INTEGER, genre TEXT,
               duree_ms INTEGER NOT NULL DEFAULT 0, format TEXT NOT NULL,
               hz INTEGER, bits INTEGER, voies INTEGER, debit_kbps INTEGER,
               pochette TEXT REFERENCES pochettes(hache),
               lufs REAL, pic_db REAL, empreinte TEXT, analyse_ts INTEGER, erreur TEXT,
               disponible INTEGER NOT NULL DEFAULT 1, ajoute_ts INTEGER NOT NULL,
               UNIQUE (source, cle));
             CREATE INDEX IF NOT EXISTS titres_empreinte ON titres(empreinte);
             CREATE TABLE IF NOT EXISTS listes (id INTEGER PRIMARY KEY, nom TEXT NOT NULL UNIQUE, maj_ts INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS liste_titres (
               liste INTEGER NOT NULL REFERENCES listes(id) ON DELETE CASCADE, position INTEGER NOT NULL,
               titre INTEGER NOT NULL REFERENCES titres(id) ON DELETE CASCADE,
               PRIMARY KEY (liste, position)) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS ecoutes (
               id INTEGER PRIMARY KEY, debut_ts INTEGER NOT NULL, fin_ts INTEGER NOT NULL,
               ecoute_ms INTEGER NOT NULL, duree_ms INTEGER NOT NULL,
               son TEXT NOT NULL, titre TEXT NOT NULL, artiste TEXT, album TEXT, source TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS ecoutes_debut ON ecoutes(debut_ts);
             CREATE TABLE IF NOT EXISTS paroles (
               titre INTEGER PRIMARY KEY REFERENCES titres(id) ON DELETE CASCADE, demande TEXT NOT NULL,
               synchro TEXT, texte TEXT, instrumental INTEGER NOT NULL, decalage_ms INTEGER NOT NULL, ts INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS favoris (titre INTEGER PRIMARY KEY REFERENCES titres(id) ON DELETE CASCADE, ts INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS corbeille (
               id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, titre TEXT NOT NULL, artiste TEXT, fiche TEXT NOT NULL);
             -- Plus grand numéro retiré : il n'est jamais redonné, la file de l'enceinte peut encore le porter.
             CREATE TABLE IF NOT EXISTS numeros (retire INTEGER PRIMARY KEY);
             CREATE TRIGGER IF NOT EXISTS titres_numero AFTER DELETE ON titres BEGIN
               INSERT OR IGNORE INTO numeros VALUES (old.id);
               DELETE FROM numeros WHERE retire < (SELECT max(retire) FROM numeros); END;
             CREATE VIRTUAL TABLE IF NOT EXISTS recherche USING fts5(
               titre, artiste, album, content='titres', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
             CREATE TRIGGER IF NOT EXISTS titres_ai AFTER INSERT ON titres BEGIN
               INSERT INTO recherche(rowid, titre, artiste, album) VALUES (new.id, new.titre, new.artiste, new.album); END;
             CREATE TRIGGER IF NOT EXISTS titres_ad AFTER DELETE ON titres BEGIN
               INSERT INTO recherche(recherche, rowid, titre, artiste, album) VALUES ('delete', old.id, old.titre, old.artiste, old.album); END;
             CREATE TRIGGER IF NOT EXISTS titres_au AFTER UPDATE OF titre, artiste, album ON titres BEGIN
               INSERT INTO recherche(recherche, rowid, titre, artiste, album) VALUES ('delete', old.id, old.titre, old.artiste, old.album);
               INSERT INTO recherche(rowid, titre, artiste, album) VALUES (new.id, new.titre, new.artiste, new.album); END;",
        )?;
        let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            // Album et longueur exacte : les fichiers déjà connus sont relus au passage suivant.
            c.execute_batch(
                "BEGIN;
                 ALTER TABLE titres ADD COLUMN trames INTEGER;
                 ALTER TABLE titres ADD COLUMN cle_album TEXT;
                 CREATE INDEX titres_album ON titres(cle_album);
                 UPDATE titres SET taille = -1 WHERE source <> 'youtube';
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            c.execute_batch(
                "BEGIN;
                 ALTER TABLE titres ADD COLUMN groupe INTEGER;
                 CREATE INDEX titres_groupe ON titres(groupe);
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        let mut s = Self { c };
        s.regrouper()?;
        Ok(s)
    }

    /// Réunit les copies d'un même morceau ; à refaire après tout ajout. Seuls les titres dont le
    /// groupe change sont écrits.
    pub fn regrouper(&mut self) -> anyhow::Result<()> {
        let tx = self.c.transaction()?;
        {
            let mut s = tx.prepare("SELECT id, titre, artiste, duree_ms, empreinte, groupe FROM titres ORDER BY id")?;
            let lus: Vec<(Morceau, Option<i64>)> = s
                .query_map([], |r| {
                    let m = Morceau { id: r.get(0)?, titre: r.get(1)?, artiste: r.get(2)?, duree_ms: r.get(3)?, empreinte: r.get(4)? };
                    Ok((m, r.get(5)?))
                })?
                .collect::<Result<_, _>>()?;
            let (titres, avant): (Vec<_>, Vec<_>) = lus.into_iter().unzip();
            let mut ecrire = tx.prepare("UPDATE titres SET groupe = ?2 WHERE id = ?1")?;
            for ((id, g), a) in grouper(&titres).into_iter().zip(avant) {
                if a != Some(g) {
                    ecrire.execute([id, g])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Copie complète de la base dans `dossier`, une par jour au plus ; les `garde` dernières restent.
    pub fn sauvegarder(&self, dossier: &Path, ts: i64, garde: usize) -> anyhow::Result<bool> {
        std::fs::create_dir_all(dossier)?;
        let copies = || -> anyhow::Result<Vec<std::path::PathBuf>> {
            let mut v: Vec<_> = std::fs::read_dir(dossier)?.collect::<Result<Vec<_>, _>>()?.into_iter().map(|e| e.path()).collect();
            v.retain(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("musique-") && n.ends_with(".db")));
            v.sort();
            Ok(v)
        };
        let fichier = dossier.join(format!("musique-{:06}.db", ts / 86_400));
        if fichier.exists() {
            return Ok(false);
        }
        // Une copie interrompue ne doit pas passer pour la copie du jour.
        let partiel = dossier.join("en-cours.tmp");
        let _ = std::fs::remove_file(&partiel);
        self.c.execute("VACUUM INTO ?1", [partiel.to_string_lossy()])?;
        std::fs::rename(&partiel, &fichier)?;
        let v = copies()?;
        for p in &v[..v.len().saturating_sub(garde)] {
            std::fs::remove_file(p)?;
        }
        Ok(true)
    }

    /// Fichiers connus d'une source : clé → (taille, date de modification).
    pub fn connus(&self, source: &str) -> anyhow::Result<HashMap<String, (i64, i64)>> {
        let mut s = self.c.prepare("SELECT cle, taille, modifie FROM titres WHERE source = ?1")?;
        let r = s.query_map([source], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    #[allow(clippy::too_many_arguments)]
    /// Enregistre un fichier nouveau ou modifié ; l'analyse du son est à refaire.
    pub fn poser_fichier(
        &mut self, source: &str, cle: &str, taille: i64, modifie: i64, format: &str,
        e: &Etiquettes, erreur: Option<&str>, ts: i64,
    ) -> anyhow::Result<()> {
        let tx = self.c.transaction()?;
        let hache = match &e.pochette {
            Some((mime, image)) => {
                let h = blake3::hash(image).to_hex().to_string();
                tx.execute("INSERT OR IGNORE INTO pochettes VALUES (?1, ?2, ?3)", params![h, mime, image])?;
                Some(h)
            }
            None => None,
        };
        tx.execute(
            concat!("INSERT INTO titres (id, source, cle, taille, modifie, format, titre, artiste, artiste_album, album, piste, disque,
               annee, genre, duree_ms, hz, bits, voies, debit_kbps, pochette, erreur, ajoute_ts, cle_album)
             VALUES (", numero!(), ",?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)
             ON CONFLICT (source, cle) DO UPDATE SET taille=excluded.taille, modifie=excluded.modifie, format=excluded.format,
               titre=excluded.titre, artiste=excluded.artiste, artiste_album=excluded.artiste_album, album=excluded.album,
               piste=excluded.piste, disque=excluded.disque, annee=excluded.annee, genre=excluded.genre,
               duree_ms=excluded.duree_ms, hz=excluded.hz, bits=excluded.bits, voies=excluded.voies,
               debit_kbps=excluded.debit_kbps, pochette=excluded.pochette, erreur=excluded.erreur, disponible=1,
               cle_album=excluded.cle_album, groupe=NULL, lufs=NULL, pic_db=NULL, empreinte=NULL, trames=NULL, analyse_ts=NULL"),
            params![
                source, cle, taille, modifie, format, e.titre, e.artiste, e.artiste_album, e.album, e.piste, e.disque,
                e.annee, e.genre, e.duree_ms, e.hz, e.bits, e.voies, e.debit_kbps, hache, erreur, ts,
                e.album.as_ref().map(|a| cle_album(source, cle, a))
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Un fichier absent d'un dossier lu en entier reste en base, marqué indisponible.
    pub fn marquer(&mut self, source: &str, cles: &[String], disponible: bool) -> anyhow::Result<()> {
        let tx = self.c.transaction()?;
        for k in cles {
            tx.execute(
                "UPDATE titres SET disponible=?3 WHERE source=?1 AND cle=?2 AND disponible<>?3",
                params![source, k, disponible],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Oublie les titres des dossiers qui ne sont plus dans la configuration.
    pub fn oublier_sauf(&mut self, dossiers: &[String]) -> anyhow::Result<usize> {
        let garde = serde_json::to_string(dossiers)?;
        Ok(self.c.execute(
            "DELETE FROM titres WHERE source <> 'youtube' AND source NOT IN (SELECT value FROM json_each(?1))",
            [garde],
        )?)
    }

    pub fn poser_pochette(&mut self, id: i64, mime: &str, image: &[u8]) -> anyhow::Result<()> {
        let h = blake3::hash(image).to_hex().to_string();
        let tx = self.c.transaction()?;
        tx.execute("INSERT OR IGNORE INTO pochettes VALUES (?1, ?2, ?3)", params![h, mime, image])?;
        tx.execute("UPDATE titres SET pochette = ?2 WHERE id = ?1", params![id, h])?;
        tx.commit()?;
        Ok(())
    }

    pub fn marquer_source(&self, source: &str, disponible: bool) -> anyhow::Result<()> {
        self.c.execute("UPDATE titres SET disponible=?2 WHERE source=?1", params![source, disponible])?;
        Ok(())
    }

    /// Fichiers dont le son reste à analyser : (id, source, clé).
    pub fn a_analyser(&self) -> anyhow::Result<Vec<(i64, String, String)>> {
        let mut s = self.c.prepare(
            "SELECT id, source, cle FROM titres WHERE source <> 'youtube' AND disponible AND analyse_ts IS NULL ORDER BY duree_ms",
        )?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    pub fn poser_son(&self, id: i64, son: &Result<Son, String>, ts: i64) -> anyhow::Result<()> {
        match son {
            Ok(s) => {
                let e = (s.erreurs > 0).then(|| format!("{} paquets illisibles", s.erreurs));
                self.c.execute(
                    "UPDATE titres SET lufs=?2, pic_db=?3, empreinte=?4, duree_ms=?5, erreur=?6, analyse_ts=?7, trames=?8 WHERE id=?1",
                    params![id, s.lufs, s.pic_db, s.empreinte, s.duree_ms, e, ts, s.trames],
                )?
            }
            Err(e) => self.c.execute("UPDATE titres SET erreur=?2, analyse_ts=?3 WHERE id=?1", params![id, e, ts])?,
        };
        Ok(())
    }

    /// Remplace la liste `nom` par ces titres du service ; renvoie le nombre de titres distincts.
    pub fn poser_liste(&mut self, nom: &str, titres: &[TitreService], ts: i64) -> anyhow::Result<usize> {
        let tx = self.c.transaction()?;
        tx.execute(
            "INSERT INTO listes (nom, maj_ts) VALUES (?1, ?2) ON CONFLICT (nom) DO UPDATE SET maj_ts=excluded.maj_ts",
            params![nom, ts],
        )?;
        let liste: i64 = tx.query_row("SELECT id FROM listes WHERE nom=?1", [nom], |r| r.get(0))?;
        tx.execute("DELETE FROM liste_titres WHERE liste=?1", [liste])?;
        let mut distincts = std::collections::HashSet::new();
        for (i, t) in titres.iter().enumerate() {
            let id: i64 = tx.query_row(
                concat!("INSERT INTO titres (id, source, cle, adresse, titre, artiste, album, duree_ms, format, ajoute_ts)
                 VALUES (", numero!(), ", 'youtube', ?1, ?2, ?3, ?4, ?5, ?6, 'youtube', ?7)
                 ON CONFLICT (source, cle) DO UPDATE SET adresse=excluded.adresse, titre=excluded.titre,
                   artiste=excluded.artiste, album=excluded.album, duree_ms=excluded.duree_ms, disponible=1
                 RETURNING id"),
                params![t.id, t.adresse, t.titre, t.artiste, t.album, t.duree_ms, ts],
                |r| r.get(0),
            )?;
            tx.execute("INSERT INTO liste_titres VALUES (?1, ?2, ?3)", params![liste, i as i64, id])?;
            distincts.insert(id);
        }
        tx.commit()?;
        self.regrouper()?;
        Ok(distincts.len())
    }

    /// Titres trouvés et nombre total de résultats.
    pub fn chercher(&self, d: &Demande) -> anyhow::Result<(Vec<Titre>, i64)> {
        let fts = requete_fts(&d.texte);
        let (mut avec, mut depuis) = ("", String::from("titres t"));
        let mut ou = vec!["1".to_string()];
        let mut p: Vec<&dyn rusqlite::ToSql> = Vec::new();
        let mut ordre = "t.titre COLLATE NOCASE, t.id";
        // Une ligne par morceau : trouvé par n'importe laquelle de ses copies.
        let reunis = !d.doublons && d.liste.is_none() && d.source.is_none() && d.album.is_none();
        if let (Some(f), true) = (&fts, reunis) {
            avec = "WITH touches AS MATERIALIZED (SELECT rowid AS id, bm25(recherche, 10.0, 5.0, 3.0) AS rang FROM recherche WHERE recherche MATCH ?),
                    morceaux AS (SELECT coalesce(m.groupe, m.id) AS groupe, min(rang) AS rang FROM touches JOIN titres m USING (id) GROUP BY 1) ";
            depuis.push_str(" JOIN morceaux ON morceaux.groupe = coalesce(t.groupe, t.id)");
            p.push(f);
            ordre = "morceaux.rang, t.id";
        } else if let Some(f) = &fts {
            depuis.push_str(" JOIN recherche ON recherche.rowid = t.id");
            ou.push("recherche MATCH ?".into());
            p.push(f);
            ordre = "bm25(recherche, 10.0, 5.0, 3.0), t.id";
        } else if !d.texte.trim().is_empty() {
            return Ok((vec![], 0));
        }
        if let Some(s) = &d.source {
            ou.push("t.source = ?".into());
            p.push(s);
        }
        if let Some(a) = &d.album {
            ou.push("t.cle_album = (SELECT cle_album FROM titres WHERE id = ?)".into());
            p.push(a);
            if fts.is_none() {
                ordre = ORDRE_ALBUM;
            }
        }
        if let Some(l) = &d.liste {
            // L'ordre et les répétitions de la liste sont gardés.
            depuis.push_str(" JOIN liste_titres lt ON lt.titre = t.id");
            ou.push("lt.liste = ?".into());
            p.push(l);
            if fts.is_none() {
                ordre = "lt.position";
            }
        }
        if reunis {
            ou.push(PRINCIPAL.into());
        }
        let ou = ou.join(" AND ");
        let total = self.c.query_row(&format!("{avec}SELECT count(*) FROM {depuis} WHERE {ou}"), &p[..], |r| r.get(0))?;
        p.push(&d.limite);
        p.push(&d.decalage);
        let mut s = self
            .c
            .prepare(&format!("{avec}SELECT {COLONNES} FROM {depuis} WHERE {ou} ORDER BY {ordre} LIMIT ? OFFSET ?"))?;
        let r = s.query_map(&p[..], titre)?;
        Ok((r.collect::<Result<_, _>>()?, total))
    }

    pub fn un(&self, id: i64) -> anyhow::Result<Option<Titre>> {
        let sql = format!("SELECT {COLONNES} FROM titres t WHERE t.id = ?1");
        Ok(self.c.query_row(&sql, [id], titre).optional()?)
    }

    /// Pose ou retire le cœur d'un morceau, toutes copies réunies. Faux si le titre est inconnu.
    pub fn marquer_favori(&self, id: i64, favori: bool, ts: i64) -> anyhow::Result<bool> {
        if self.un(id)?.is_none() {
            return Ok(false);
        }
        if favori {
            self.c.execute("INSERT OR IGNORE INTO favoris (titre, ts) VALUES (?1, ?2)", [id, ts])?;
        } else {
            let sql = "DELETE FROM favoris WHERE titre = ?1 OR titre IN (SELECT id FROM titres WHERE groupe = (SELECT groupe FROM titres WHERE id = ?1))";
            self.c.execute(sql, [id])?;
        }
        Ok(true)
    }

    /// Morceaux disponibles marqués d'un cœur, le dernier d'abord.
    fn favoris(&self) -> anyhow::Result<Vec<i64>> {
        let sql = concat!("SELECT id FROM (SELECT t.id, ", coeur!(), " AS coeur FROM titres t WHERE t.disponible AND t.id = ", meilleur!(), ") WHERE coeur IS NOT NULL ORDER BY coeur DESC, id");
        let mut s = self.c.prepare(sql)?;
        let r = s.query_map([], |r| r.get(0))?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    pub fn paroles(&self, id: i64) -> anyhow::Result<Option<Gardees>> {
        let sql = "SELECT demande, synchro, texte, instrumental, decalage_ms, ts FROM paroles WHERE titre = ?1";
        let lire = |r: &Row| {
            Ok(Gardees {
                demande: r.get(0)?, synchro: r.get(1)?, texte: r.get(2)?, instrumental: r.get(3)?, decalage_ms: r.get(4)?,
                ts: r.get(5)?,
            })
        };
        Ok(self.c.query_row(sql, [id], lire).optional()?)
    }

    pub fn poser_paroles(&self, id: i64, g: &Gardees) -> anyhow::Result<()> {
        self.c.execute(
            "INSERT OR REPLACE INTO paroles (titre, demande, synchro, texte, instrumental, decalage_ms, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, g.demande, g.synchro, g.texte, g.instrumental, g.decalage_ms, g.ts],
        )?;
        Ok(())
    }

    pub fn decaler_paroles(&self, id: i64, ms: i64) -> anyhow::Result<bool> {
        Ok(self.c.execute("UPDATE paroles SET decalage_ms = ?2 WHERE titre = ?1", [id, ms])? > 0)
    }

    #[cfg(test)]
    pub fn essai_titre(&mut self, titre: &str, artiste: Option<&str>, duree_ms: i64) -> i64 {
        let sql = "INSERT INTO titres (source, cle, titre, artiste, duree_ms, format, ajoute_ts)
             VALUES ('essai', (SELECT count(*) FROM titres), ?1, ?2, ?3, 'flac', 0)";
        self.c.execute(sql, params![titre, artiste, duree_ms]).unwrap();
        self.c.last_insert_rowid()
    }

    /// Pistes disponibles de l'album de ce titre, dans l'ordre (vide : titre sans album).
    pub fn pistes_album(&self, id: i64) -> anyhow::Result<Vec<Piste>> {
        let mut s = self.c.prepare(&format!(
            "SELECT id, source, cle, empreinte, lufs, pic_db, hz, voies, trames FROM titres t
             WHERE disponible AND cle_album = (SELECT cle_album FROM titres WHERE id = ?1) ORDER BY {ORDRE_ALBUM}"
        ))?;
        let r = s.query_map([id], |r| {
            Ok(Piste {
                id: r.get(0)?, source: r.get(1)?, cle: r.get(2)?, empreinte: r.get(3)?, lufs: r.get(4)?,
                pic_db: r.get(5)?, hz: r.get(6)?, voies: r.get(7)?, trames: r.get(8)?,
            })
        })?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    /// (source, clé, adresse dans le service) d'un titre.
    pub fn adresse(&self, id: i64) -> anyhow::Result<Option<(String, String, Option<String>)>> {
        let sql = "SELECT source, cle, adresse FROM titres WHERE id = ?1";
        Ok(self.c.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
    }

    pub fn id_de(&self, source: &str, cle: &str) -> anyhow::Result<Option<i64>> {
        let sql = "SELECT id FROM titres WHERE source = ?1 AND cle = ?2";
        Ok(self.c.query_row(sql, [source, cle], |r| r.get(0)).optional()?)
    }

    /// Copie YouTube Music du même morceau, dont l'enceinte connaît la pochette.
    pub fn copie_youtube(&self, id: i64) -> anyhow::Result<Option<i64>> {
        let sql = "SELECT d.id FROM titres t JOIN titres d ON d.id = t.id OR d.groupe = t.groupe
             WHERE t.id = ?1 AND d.source = 'youtube' ORDER BY d.id = t.id DESC, d.id LIMIT 1";
        Ok(self.c.query_row(sql, [id], |r| r.get(0)).optional()?)
    }

    /// (source, clé, empreinte) d'un titre.
    pub fn emplacement(&self, id: i64) -> anyhow::Result<Option<(String, String, Option<String>)>> {
        let sql = "SELECT source, cle, empreinte FROM titres WHERE id = ?1 AND source <> 'youtube'";
        Ok(self.c.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?)
    }

    pub fn pochette(&self, id: i64) -> anyhow::Result<Option<(String, Vec<u8>)>> {
        Ok(self
            .c
            .query_row(
                "SELECT p.mime, p.image FROM titres t JOIN titres d ON d.id = t.id OR d.groupe = t.groupe
                 JOIN pochettes p ON p.hache = d.pochette WHERE t.id = ?1 ORDER BY d.id = t.id DESC, d.id LIMIT 1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    fn valeurs(&self, sql: &str, f: impl FnMut(&Row) -> rusqlite::Result<Value>) -> anyhow::Result<Vec<Value>> {
        let mut s = self.c.prepare(sql)?;
        let r = s.query_map([], f)?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    pub fn albums(&self) -> anyhow::Result<Vec<Value>> {
        self.valeurs(
            &format!(
                "SELECT t.album, max(coalesce(t.artiste_album, t.artiste)), count(*), sum(t.duree_ms), max(t.annee),
                        max(CASE WHEN t.pochette IS NOT NULL THEN t.id END), min(t.id)
                 FROM titres t WHERE t.cle_album IS NOT NULL AND t.disponible AND {RETENU} GROUP BY t.cle_album ORDER BY t.album COLLATE NOCASE"
            ),
            |r| {
                Ok(json!({"album": r.get::<_, String>(0)?, "artiste": r.get::<_, Option<String>>(1)?,
                    "titres": r.get::<_, i64>(2)?, "duree_ms": r.get::<_, i64>(3)?, "annee": r.get::<_, Option<i64>>(4)?,
                    "pochette_de": r.get::<_, Option<i64>>(5)?, "id": r.get::<_, i64>(6)?}))
            },
        )
    }

    pub fn listes(&self) -> anyhow::Result<Vec<Value>> {
        self.valeurs(
            "SELECT l.id, l.nom, l.maj_ts, count(lt.titre) FROM listes l LEFT JOIN liste_titres lt ON lt.liste = l.id
             GROUP BY l.id ORDER BY l.nom COLLATE NOCASE",
            |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "nom": r.get::<_, String>(1)?, "maj_ts": r.get::<_, i64>(2)?,
                    "titres": r.get::<_, i64>(3)?}))
            },
        )
    }

    /// Sons présents plusieurs fois, avec la place prise par les copies en trop.
    pub fn doublons(&self) -> anyhow::Result<Vec<Value>> {
        self.valeurs(
            "SELECT min(titre), count(*), sum(taille) - max(taille), json_group_array(json_object('source', source, 'fichier', cle))
             FROM titres WHERE empreinte IS NOT NULL GROUP BY empreinte HAVING count(*) > 1 ORDER BY 3 DESC",
            |r| {
                let f: String = r.get(3)?;
                Ok(json!({"titre": r.get::<_, String>(0)?, "copies": r.get::<_, i64>(1)?, "octets_en_trop": r.get::<_, i64>(2)?,
                    "fichiers": serde_json::from_str::<Value>(&f).unwrap_or_default()}))
            },
        )
    }

    /// Clé du son d'un titre dans l'historique.
    pub fn son_de(&self, id: i64) -> anyhow::Result<Option<String>> {
        let sql = "SELECT CASE WHEN source = 'youtube' THEN 'yt:' || cle ELSE coalesce(empreinte, '') END FROM titres WHERE id = ?1";
        Ok(self.c.query_row(sql, [id], |r| r.get(0)).optional()?)
    }

    /// Note une écoute, ou met à jour sa ligne.
    pub fn noter_ecoute(&self, e: &Ecoute, ts: i64) -> anyhow::Result<i64> {
        if let Some(id) = e.id {
            self.c.execute(
                "UPDATE ecoutes SET fin_ts=?2, ecoute_ms=?3, duree_ms=?4 WHERE id=?1",
                params![id, ts, e.ecoute_ms, e.duree_ms],
            )?;
            return Ok(id);
        }
        let f = &e.fiche;
        self.c.execute(
            "INSERT INTO ecoutes (debut_ts, fin_ts, ecoute_ms, duree_ms, son, titre, artiste, album, source)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![e.debut_ts, ts, e.ecoute_ms, e.duree_ms, f.son, f.titre, f.artiste, f.album, f.source],
        )?;
        Ok(self.c.last_insert_rowid())
    }

    /// Dernière écoute, si c'est le même titre et qu'elle vient de s'interrompre :
    /// (ligne, début, temps écouté).
    pub fn reprendre_ecoute(&self, f: &Fiche, ts: i64) -> anyhow::Result<Option<(i64, i64, i64)>> {
        let sql = "SELECT id, debut_ts, ecoute_ms FROM (SELECT * FROM ecoutes ORDER BY id DESC LIMIT 1)
             WHERE son = ?1 AND titre = ?2 AND fin_ts >= ?3";
        let r = self.c.query_row(sql, params![f.son, f.titre, ts - REPRISE_S], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        Ok(r.optional()?)
    }

    pub fn oublier_ecoute(&self, id: i64) -> anyhow::Result<bool> {
        Ok(self.c.execute("DELETE FROM ecoutes WHERE id = ?1", [id])? > 0)
    }

    pub fn ecoutes(&self, limite: i64, decalage: i64) -> anyhow::Result<(Vec<Value>, i64)> {
        let total = self.c.query_row("SELECT count(*) FROM ecoutes", [], |r| r.get(0))?;
        let v = self.valeurs(
            &format!(
                "SELECT id, debut_ts, ecoute_ms, duree_ms, titre, artiste, album, source, {VRAIE}, {TITRE_DU_SON}
                 FROM ecoutes ORDER BY debut_ts DESC, id DESC LIMIT {limite} OFFSET {decalage}"
            ),
            |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "debut_ts": r.get::<_, i64>(1)?, "ecoute_ms": r.get::<_, i64>(2)?,
                    "duree_ms": r.get::<_, i64>(3)?, "titre": r.get::<_, String>(4)?, "artiste": r.get::<_, Option<String>>(5)?,
                    "album": r.get::<_, Option<String>>(6)?, "source": r.get::<_, String>(7)?, "comptee": r.get::<_, bool>(8)?,
                    "titre_id": r.get::<_, Option<i64>>(9)?}))
            },
        )?;
        Ok((v, total))
    }

    /// Statistiques de `depuis` (compris) à `fin` : temps, écoutes, titres et artistes les plus écoutés.
    pub fn bilan_ecoutes(&self, depuis: i64, fin: i64) -> anyhow::Result<Value> {
        let (ms, comptees) = self.temps_ecoute(depuis, fin)?;
        let titres = self.valeurs(
            &format!(
                "SELECT titre, artiste, count(*), sum(ecoute_ms), {TITRE_DU_SON} FROM ecoutes
                 WHERE debut_ts >= {depuis} AND debut_ts < {fin} AND source <> 'autre' AND {VRAIE}
                 GROUP BY {MORCEAU} ORDER BY 3 DESC, 4 DESC, 1 LIMIT 10"
            ),
            |r| {
                Ok(json!({"titre": r.get::<_, String>(0)?, "artiste": r.get::<_, Option<String>>(1)?, "ecoutes": r.get::<_, i64>(2)?,
                    "ecoute_ms": r.get::<_, i64>(3)?, "titre_id": r.get::<_, Option<i64>>(4)?}))
            },
        )?;
        let artistes = self.valeurs(
            &format!(
                "SELECT artiste, sum({VRAIE}), sum(ecoute_ms) FROM ecoutes WHERE debut_ts >= {depuis} AND debut_ts < {fin} AND artiste IS NOT NULL
                 GROUP BY artiste HAVING sum({VRAIE}) > 0 ORDER BY 3 DESC, 1 LIMIT 10"
            ),
            |r| Ok(json!({"artiste": r.get::<_, String>(0)?, "ecoutes": r.get::<_, i64>(1)?, "ecoute_ms": r.get::<_, i64>(2)?})),
        )?;
        Ok(json!({"depuis_ts": depuis, "ecoute_ms": ms, "ecoutes": comptees, "titres": titres, "artistes": artistes}))
    }

    /// Nombre d'écoutes retenues de chaque morceau (numéro de groupe).
    pub(crate) fn ecoutes_par_morceau(&self) -> anyhow::Result<HashMap<i64, i64>> {
        let mut s = self.c.prepare(&format!(
            "SELECT (SELECT coalesce(g.groupe, g.id) FROM titres g WHERE g.id = e.titre_id), count(*)
             FROM (SELECT {TITRE_DU_SON} AS titre_id FROM ecoutes WHERE {VRAIE}) e WHERE titre_id IS NOT NULL GROUP BY 1"
        ))?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(r.collect::<Result<_, _>>()?)
    }

    /// Morceaux disponibles et leurs écoutes, et le moment présent, pour les listes automatiques.
    fn morceaux_ecoutes(&self, ts: i64) -> anyhow::Result<(Vec<auto::Morceau>, Moment)> {
        let mut par_groupe: HashMap<i64, Vec<Trace>> = HashMap::new();
        let mut s = self.c.prepare(&format!(
            "SELECT (SELECT coalesce(g.groupe, g.id) FROM titres g WHERE g.id = e.titre_id), debut_ts,
                    CAST(strftime('%H', debut_ts, 'unixepoch', 'localtime') AS INTEGER), vraie, duree_ms > 0 AND ecoute_ms * 3 < duree_ms AND NOT vraie
             FROM (SELECT *, {VRAIE} AS vraie, {TITRE_DU_SON} AS titre_id FROM ecoutes) e WHERE titre_id IS NOT NULL"
        ))?;
        let lues = s.query_map([], |r| Ok((r.get(0)?, Trace { ts: r.get(1)?, heure: r.get(2)?, vraie: r.get(3)?, passee: r.get(4)? })))?;
        for l in lues {
            let (g, t) = l?;
            par_groupe.entry(g).or_default().push(t);
        }
        let mut s = self.c.prepare(&format!(
            "SELECT t.id, coalesce(t.groupe, t.id), coalesce(t.artiste, ''), t.duree_ms FROM titres t WHERE t.disponible AND {PRINCIPAL} ORDER BY t.id"
        ))?;
        let titres = s.query_map([], |r| {
            Ok(auto::Morceau { id: r.get(0)?, artiste: r.get(2)?, duree_ms: r.get(3)?, ecoutes: par_groupe.remove(&r.get(1)?).unwrap_or_default() })
        })?;
        let sql = "SELECT CAST(strftime('%H', ?1, 'unixepoch', 'localtime') AS INTEGER), CAST(strftime('%Y%j', ?1, 'unixepoch', 'localtime') AS INTEGER)";
        let (heure, jour) = self.c.query_row(sql, [ts], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok((titres.collect::<Result<_, _>>()?, Moment { ts, heure, jour }))
    }

    /// Titres d'une liste automatique, dans l'ordre. `None` : liste inconnue.
    pub fn liste_auto(&self, cle: &str, ts: i64) -> anyhow::Result<Option<Vec<i64>>> {
        if cle == auto::COEUR {
            return Ok(Some(self.favoris()?));
        }
        let (titres, m) = self.morceaux_ecoutes(ts)?;
        Ok(auto::calculer(cle, &titres, m))
    }

    /// Titres disponibles d'une liste désignée par son nom, ou par la clé ou le nom d'une liste
    /// automatique. Une liste automatique encore vide laisse la place au mix du jour.
    pub fn titres_de_liste(&self, nom: &str, ts: i64) -> anyhow::Result<Vec<i64>> {
        let nom = nom.trim().to_lowercase();
        if let Some((cle, ..)) = auto::LISTES.iter().find(|(cle, n, _)| *cle == nom || n.to_lowercase() == nom) {
            let ids = self.liste_auto(cle, ts)?.unwrap_or_default();
            return if ids.is_empty() { Ok(self.liste_auto("mix", ts)?.unwrap_or_default()) } else { Ok(ids) };
        }
        let listes = self.listes()?;
        let Some(id) = listes.iter().find(|l| l["nom"].as_str().is_some_and(|n| n.to_lowercase() == nom)).and_then(|l| l["id"].as_i64())
        else {
            return Ok(vec![]);
        };
        let d = Demande { liste: Some(id), limite: crate::lecteur::AJOUT_MAX as i64, ..Default::default() };
        Ok(self.chercher(&d)?.0.into_iter().filter(|t| t.disponible).map(|t| t.id).collect())
    }

    /// Listes automatiques qui ont au moins un titre.
    pub fn listes_auto(&self, ts: i64) -> anyhow::Result<Vec<Value>> {
        let (titres, m) = self.morceaux_ecoutes(ts)?;
        let coeurs = self.favoris()?.len();
        let compte = |cle| if cle == auto::COEUR { coeurs } else { auto::calculer(cle, &titres, m).map_or(0, |v| v.len()) };
        let v = auto::LISTES.iter().map(|(cle, nom, contenu)| json!({"cle": cle, "nom": nom, "contenu": contenu, "titres": compte(cle)}));
        Ok(v.filter(|l| l["titres"] != 0).collect())
    }

    /// (temps écouté, écoutes retenues) de `depuis` (compris) à `fin`.
    fn temps_ecoute(&self, depuis: i64, fin: i64) -> anyhow::Result<(i64, i64)> {
        let sql = format!("SELECT coalesce(sum(ecoute_ms), 0), coalesce(sum({VRAIE}), 0) FROM ecoutes WHERE debut_ts >= ?1 AND debut_ts < ?2");
        Ok(self.c.query_row(&sql, [depuis, fin], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    /// Bilan d'un mois (« AAAA-MM », heure locale) ; `None` si ce n'est pas un mois. Le mois en cours
    /// est comparé à la même durée du mois précédent.
    pub fn bilan_mois(&self, mois: &str, ts: i64) -> anyhow::Result<Option<Value>> {
        let forme = mois.len() == 7 && mois.bytes().enumerate().all(|(i, c)| if i == 4 { c == b'-' } else { c.is_ascii_digit() });
        let sql = "SELECT CAST(strftime('%s', ?1, '-1 month', 'utc') AS INTEGER), CAST(strftime('%s', ?1, 'utc') AS INTEGER),
             CAST(strftime('%s', ?1, '+1 month', 'utc') AS INTEGER), CAST(strftime('%d', ?1, '+1 month', '-1 day') AS INTEGER)";
        type Bornes = (Option<i64>, Option<i64>, Option<i64>, Option<i64>);
        let bornes: Bornes = self.c.query_row(sql, [format!("{mois}-01")], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        let ((Some(avant), Some(debut), Some(fin), Some(jours)), true) = (bornes, forme) else { return Ok(None) };
        let mut b = self.bilan_ecoutes(debut, fin)?;
        let en_cours = (debut..fin).contains(&ts);
        let (ms, n) = self.temps_ecoute(avant, if en_cours { debut.min(avant + ts - debut) } else { debut })?;
        let repartir = |format: &str, taille: i64, base: i64| -> anyhow::Result<Vec<i64>> {
            let mut v = vec![0; taille as usize];
            let mut s = self.c.prepare(
                "SELECT CAST(strftime(?3, debut_ts, 'unixepoch', 'localtime') AS INTEGER), sum(ecoute_ms) FROM ecoutes WHERE debut_ts >= ?1 AND debut_ts < ?2 GROUP BY 1",
            )?;
            for l in s.query_map(params![debut, fin, format], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
                let (i, ms) = l?;
                if let Some(x) = v.get_mut((i - base) as usize) {
                    *x = ms;
                }
            }
            Ok(v)
        };
        let decouvertes: i64 = self.c.query_row(
            &format!("SELECT count(*) FROM (SELECT min(debut_ts) AS premiere FROM ecoutes WHERE source <> 'autre' AND {VRAIE} GROUP BY {MORCEAU}) WHERE premiere >= ?1 AND premiere < ?2"),
            [debut, fin],
            |r| r.get(0),
        )?;
        let premier: Option<String> =
            self.c.query_row("SELECT strftime('%Y-%m', min(debut_ts), 'unixepoch', 'localtime') FROM ecoutes", [], |r| r.get(0))?;
        b["mois"] = json!(mois);
        b["en_cours"] = json!(en_cours);
        b["premier_mois"] = json!(premier);
        b["precedent"] = json!({"ecoute_ms": ms, "ecoutes": n});
        b["decouvertes"] = json!(decouvertes);
        b["jours"] = json!(repartir("%d", jours, 1)?);
        b["heures"] = json!(repartir("%H", 24, 0)?);
        Ok(Some(b))
    }

    pub fn bilan(&self) -> anyhow::Result<Vec<Value>> {
        self.valeurs(
            "SELECT source, count(*), sum(disponible), sum(duree_ms), sum(coalesce(taille, 0)),
                    sum(source <> 'youtube' AND disponible AND analyse_ts IS NULL), sum(erreur IS NOT NULL)
             FROM titres GROUP BY source ORDER BY source",
            |r| {
                Ok(json!({"source": r.get::<_, String>(0)?, "titres": r.get::<_, i64>(1)?, "disponibles": r.get::<_, i64>(2)?,
                    "duree_ms": r.get::<_, i64>(3)?, "octets": r.get::<_, i64>(4)?, "a_analyser": r.get::<_, i64>(5)?,
                    "erreurs": r.get::<_, i64>(6)?}))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poser(s: &mut Stockage, source: &str, cle: &str, titre: &str, artiste: &str) -> i64 {
        let e = Etiquettes { titre: titre.into(), artiste: Some(artiste.into()), ..Default::default() };
        s.poser_fichier(source, cle, 10, 1, "flac", &e, None, 1).unwrap();
        s.c.query_row("SELECT id FROM titres WHERE source=?1 AND cle=?2", [source, cle], |r| r.get(0)).unwrap()
    }

    fn son(empreinte: &str) -> Result<Son, String> {
        Ok(Son { lufs: Some(-9.0), pic_db: Some(0.1), empreinte: empreinte.into(), duree_ms: 1000, trames: 48_000, erreurs: 0 })
    }

    fn q(texte: &str) -> Demande {
        Demande { texte: texte.into(), limite: 50, ..Default::default() }
    }

    #[test]
    fn recherche_sans_accents_par_prefixe_et_syntaxe_neutre() {
        let mut s = Stockage::memoire();
        poser(&mut s, "pc", "a", "1er rôle", "Hélène");
        poser(&mut s, "pc", "b", "Bad Liar", "Imagine Dragons");
        let n = |t: &str| s.chercher(&q(t)).unwrap().1;
        assert_eq!((n("role"), n("hel"), n("RÔLE hélène"), n("drag bad"), n("zzz"), n("")), (1, 1, 1, 1, 0, 2));
        assert_eq!((n("\"OR* ("), n("titre:x"), n("***")), (0, 0, 0));
    }

    #[test]
    fn doublon_montre_une_fois_et_copie_disponible_preferee() {
        let mut s = Stockage::memoire();
        let a = poser(&mut s, "pc", "a", "X", "Y");
        let b = poser(&mut s, "mac", "a", "X", "Y");
        s.poser_son(a, &son("h"), 1).unwrap();
        s.poser_son(b, &son("h"), 1).unwrap();
        s.regrouper().unwrap();
        let (t, n) = s.chercher(&q("")).unwrap();
        assert_eq!((n, t[0].id, t[0].copies), (1, a, 2));
        s.marquer_source("pc", false).unwrap();
        assert_eq!(s.chercher(&q("x")).unwrap().0[0].id, b);
        assert_eq!(s.chercher(&Demande { doublons: true, ..q("") }).unwrap().1, 2);
        assert_eq!(s.doublons().unwrap()[0]["octets_en_trop"], 10);
    }

    #[test]
    fn fichier_et_youtube_en_une_ligne_jouee_en_local() {
        let mut s = Stockage::memoire();
        let y = |id: &str, titre: &str| TitreService {
            id: id.into(), adresse: format!("x:{id}"), titre: titre.into(), artiste: Some("Adele".into()), album: Some("25".into()), duree_ms: 2000,
        };
        s.poser_liste("L", &[y("1", "Hello"), y("2", "Autre")], 1).unwrap();
        let a = poser(&mut s, "pc", "a", "Hello (Official Audio)", "Adele");
        s.poser_son(a, &Err("illisible".into()), 1).unwrap();
        s.c.execute("UPDATE titres SET duree_ms = 1000 WHERE id = ?1", [a]).unwrap();
        s.regrouper().unwrap();
        // Un fichier illisible ne prend pas la place de la version YouTube Music.
        assert_eq!(s.un(a).unwrap().unwrap().joue, 1);
        s.c.execute("UPDATE titres SET erreur = NULL WHERE id = ?1", [a]).unwrap();
        s.poser_son(a, &son("h"), 1).unwrap();
        s.regrouper().unwrap();
        // « 25 » n'est que dans la copie YouTube Music : le fichier est trouvé quand même.
        let (t, n) = s.chercher(&q("hello 25")).unwrap();
        assert_eq!((n, t[0].id, t[0].aussi.as_slice()), (1, a, &["youtube".to_string()][..]));
        assert_eq!(s.chercher(&q("")).unwrap().1, 2);
        assert_eq!(s.chercher(&Demande { doublons: true, ..q("hello") }).unwrap().1, 2);
        // La liste garde son titre, joué depuis le fichier.
        let l = s.chercher(&Demande { liste: Some(1), ..q("") }).unwrap().0;
        assert_eq!((l.len(), l[0].id, l[0].joue, l[1].joue), (2, 1, a, 2));
        s.poser_pochette(1, "image/png", b"xx").unwrap();
        assert!(s.pochette(a).unwrap().is_some() && s.pochette(2).unwrap().is_none());
        assert_eq!((s.copie_youtube(a).unwrap(), s.copie_youtube(2).unwrap()), (Some(1), Some(2)));
        s.marquer_source("pc", false).unwrap();
        assert_eq!(s.chercher(&q("hello")).unwrap().0[0].id, 1);
    }

    #[test]
    fn fichier_modifie_a_reanalyser_et_recherche_a_jour() {
        let mut s = Stockage::memoire();
        let a = poser(&mut s, "pc", "a", "Ancien", "Y");
        s.poser_son(a, &son("h"), 1).unwrap();
        assert!(s.a_analyser().unwrap().is_empty());
        assert_eq!(poser(&mut s, "pc", "a", "Nouveau", "Y"), a);
        assert_eq!(s.a_analyser().unwrap().len(), 1);
        assert_eq!((s.chercher(&q("ancien")).unwrap().1, s.chercher(&q("nouveau")).unwrap().1), (0, 1));
    }

    #[test]
    fn albums_de_meme_nom_separes_et_coffret_reuni() {
        assert_ne!(cle_album("pc", "A/1.flac", "Best of"), cle_album("pc", "B/1.flac", "Best of"));
        assert_eq!(cle_album("pc", "A/CD 1/1.flac", "X"), cle_album("pc", "A/CD2/1.flac", "X"));
        assert_eq!(cle_album("pc", "CD1/1.flac", "X"), cle_album("pc", "1.flac", "X"));
        assert_ne!(cle_album("pc", "A/Cdt/1.flac", "X"), cle_album("pc", "A/1.flac", "X"));
    }

    #[test]
    fn dossier_retire_de_la_configuration_oublie() {
        let mut s = Stockage::memoire();
        poser(&mut s, "pc", "a", "Un", "Y");
        poser(&mut s, "essai", "a", "Deux", "Y");
        let y = TitreService { id: "y".into(), adresse: "x:y".into(), titre: "Trois".into(), artiste: None, album: None, duree_ms: 1 };
        s.poser_liste("L", &[y], 1).unwrap();
        assert_eq!(s.oublier_sauf(&["pc".into()]).unwrap(), 1);
        assert_eq!((s.chercher(&q("")).unwrap().1, s.chercher(&q("deux")).unwrap().1), (2, 0));
    }

    #[test]
    fn historique_suit_le_son_quand_le_fichier_demenage() {
        let mut s = Stockage::memoire();
        let a = poser(&mut s, "pc", "a", "X", "Y");
        s.poser_son(a, &son("h"), 1).unwrap();
        let fiche = Fiche { son: s.son_de(a).unwrap().unwrap(), titre: "X".into(), artiste: Some("Y".into()), album: None, source: "pc".into() };
        let mut e = Ecoute { id: None, adresse: "u".into(), fiche: fiche.clone(), debut_ts: 100, ecoute_ms: 20_000, duree_ms: 60_000 };
        e.id = Some(s.noter_ecoute(&e, 120).unwrap());
        assert_eq!(s.bilan_ecoutes(0, i64::MAX).unwrap()["ecoutes"], 0);
        e.ecoute_ms = 30_000;
        s.noter_ecoute(&e, 130).unwrap();
        assert_eq!(s.reprendre_ecoute(&fiche, 200).unwrap(), Some((1, 100, 30_000)));
        assert_eq!(s.reprendre_ecoute(&fiche, 130 + REPRISE_S + 1).unwrap(), None);

        s.oublier_sauf(&["nvme".into()]).unwrap();
        assert_eq!(s.ecoutes(10, 0).unwrap().0[0]["titre_id"], Value::Null);
        let b = poser(&mut s, "nvme", "z/a", "X", "Y");
        s.poser_son(b, &son("h"), 1).unwrap();
        let bilan = s.bilan_ecoutes(0, i64::MAX).unwrap();
        assert_eq!((&bilan["ecoutes"], &bilan["titres"][0]["titre_id"], &bilan["artistes"][0]["artiste"]), (&json!(1), &json!(b), &json!("Y")));
        assert_eq!(s.bilan_ecoutes(101, i64::MAX).unwrap()["ecoutes"], 0);
        assert!(s.oublier_ecoute(1).unwrap() && s.ecoutes(10, 0).unwrap().1 == 0);
    }

    #[test]
    fn bilan_du_mois_et_comparaison_a_duree_egale() {
        let s = Stockage::memoire();
        let local = |t: &str| -> i64 { s.c.query_row("SELECT CAST(strftime('%s', ?1, 'utc') AS INTEGER)", [t], |r| r.get(0)).unwrap() };
        let noter = |t: &str, titre: &str| {
            let sql = "INSERT INTO ecoutes (debut_ts, fin_ts, ecoute_ms, duree_ms, son, titre, artiste, source) VALUES (?1, ?1, 1000, 1000, '', ?2, 'A', 'x')";
            s.c.execute(sql, params![local(t), titre]).unwrap();
        };
        for (t, titre) in [("2026-01-31 23:59:59", "a"), ("2026-02-01 00:00:00", "a"), ("2026-02-20 21:00:00", "a"), ("2026-02-28 23:59:59", "b"), ("2026-03-01 00:00:00", "c")] {
            noter(t, titre);
        }
        let b = s.bilan_mois("2026-02", local("2026-06-01 00:00:00")).unwrap().unwrap();
        assert_eq!((&b["ecoutes"], &b["decouvertes"], &b["precedent"]["ecoutes"], &b["premier_mois"]), (&json!(3), &json!(1), &json!(1), &json!("2026-01")));
        assert_eq!((b["jours"].as_array().unwrap().len(), &b["jours"][0], &b["jours"][19], &b["jours"][27]), (28, &json!(1000), &json!(1000), &json!(1000)));
        assert_eq!((&b["heures"][0], &b["heures"][21], &b["heures"][23], &b["titres"][0]["ecoutes"]), (&json!(1000), &json!(1000), &json!(1000), &json!(2)));
        // Le 10 mars : février n'est compté que jusqu'au 10.
        let b = s.bilan_mois("2026-03", local("2026-03-10 12:00:00")).unwrap().unwrap();
        assert_eq!((&b["en_cours"], &b["ecoutes"], &b["precedent"]["ecoutes"]), (&json!(true), &json!(1), &json!(1)));
        for faux in ["2026-13", "2026-1", "x", "2026-02-01", "'; --"] {
            assert!(s.bilan_mois(faux, 0).unwrap().is_none(), "{faux}");
        }
    }

    #[test]
    fn favoris_toutes_copies_reunies() {
        let mut s = Stockage::memoire();
        let a = poser(&mut s, "x", "a", "Un", "A");
        let copie = poser(&mut s, "x", "a2", "Un", "A");
        let b = poser(&mut s, "x", "b", "Deux", "B");
        s.poser_son(a, &son("ha"), 1).unwrap();
        s.poser_son(copie, &son("ha"), 1).unwrap();
        s.regrouper().unwrap();
        let liste = |s: &Stockage| s.liste_auto("coeur", 9).unwrap().unwrap();
        assert!(liste(&s).is_empty());
        assert!(s.marquer_favori(copie, true, 1).unwrap() && s.marquer_favori(b, true, 2).unwrap());
        assert!(!s.marquer_favori(999, true, 1).unwrap());
        assert_eq!(liste(&s), [b, a], "une ligne par morceau, le dernier cœur d'abord");
        assert!(s.un(a).unwrap().unwrap().favori);
        assert_eq!(s.titres_de_liste("Mes favoris", 9).unwrap(), [b, a]);
        s.marquer_favori(a, false, 3).unwrap();
        assert!(!s.un(copie).unwrap().unwrap().favori);
        assert_eq!(liste(&s), [b]);
    }

    #[test]
    fn listes_automatiques_toutes_copies_reunies() {
        let mut s = Stockage::memoire();
        let a = poser(&mut s, "x", "a", "Un", "A");
        let b = poser(&mut s, "x", "b", "Deux", "B");
        s.poser_son(a, &son("ha"), 1).unwrap();
        s.poser_son(b, &son("hb"), 1).unwrap();
        s.regrouper().unwrap();
        let ts = 1_800_000_000;
        let noter = |s: &Stockage, son: &str, j: i64, ms: i64| {
            let sql = "INSERT INTO ecoutes (debut_ts, fin_ts, ecoute_ms, duree_ms, son, titre, source) VALUES (?1, ?1, ?2, 1000, ?3, 't', 'x')";
            s.c.execute(sql, params![ts - j * 86_400, ms, son]).unwrap();
        };
        noter(&s, "ha", 1, 900);
        noter(&s, "ha", 2, 900);
        noter(&s, "hb", 1, 100);
        noter(&s, "inconnu", 1, 900);
        assert_eq!(s.liste_auto("favoris", ts).unwrap().unwrap(), [a]);
        assert_eq!(s.liste_auto("jamais", ts).unwrap().unwrap(), [b]);
        assert!(s.liste_auto("?", ts).unwrap().is_none());
        let noms: Vec<Value> = s.listes_auto(ts).unwrap().into_iter().map(|l| l["cle"].clone()).collect();
        assert_eq!(noms, ["mix", "favoris", "heure", "jamais"]);
        s.marquer_source("x", false).unwrap();
        assert!(s.listes_auto(ts).unwrap().is_empty());
    }

    #[test]
    fn copie_du_jour_lisible_et_anciennes_retirees() {
        let d = crate::essai::dossier("copies");
        let mut s = Stockage::memoire();
        poser(&mut s, "pc", "a", "Un", "Y");
        let jour = |n: i64| s.sauvegarder(&d, n * 86_400 + 5, 2).unwrap();
        assert_eq!([jour(1), jour(1), jour(2), jour(3)], [true, false, true, true]);
        let mut noms: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        noms.sort();
        assert_eq!(noms, ["musique-000002.db", "musique-000003.db"]);
        assert_eq!(Stockage::ouvrir(&d.join(&noms[1])).unwrap().chercher(&q("un")).unwrap().1, 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn pochette_partagee() {
        let mut s = Stockage::memoire();
        let (a, b) = (poser(&mut s, "pc", "a", "Un", "Y"), poser(&mut s, "pc", "b", "Deux", "Y"));
        s.poser_pochette(a, "image/png", b"xx").unwrap();
        s.poser_pochette(b, "image/png", b"xx").unwrap();
        assert_eq!(s.pochette(b).unwrap().unwrap(), ("image/png".to_string(), b"xx".to_vec()));
        assert_eq!(s.c.query_row("SELECT count(*) FROM pochettes", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn liste_garde_l_ordre_et_les_repetitions() {
        let mut s = Stockage::memoire();
        let t = |id: &str| TitreService {
            id: id.into(), adresse: format!("x:{id}"), titre: id.into(), artiste: None, album: None, duree_ms: 1,
        };
        assert_eq!(s.poser_liste("L", &[t("b"), t("a"), t("b")], 1).unwrap(), 2);
        let (r, n) = s.chercher(&Demande { liste: Some(1), ..q("") }).unwrap();
        assert_eq!((n, r.iter().map(|x| x.titre.as_str()).collect::<Vec<_>>()), (3, vec!["b", "a", "b"]));
        assert_eq!(s.titres_de_liste(" l ", 2).unwrap().len(), 3);
        assert_eq!(s.titres_de_liste("Favoris", 2).unwrap().len(), 2, "vide : mix du jour");
        assert!(s.titres_de_liste("inconnue", 2).unwrap().is_empty());
        s.poser_liste("L", &[t("a")], 2).unwrap();
        assert_eq!(s.listes().unwrap()[0]["titres"], 1);
    }
}
