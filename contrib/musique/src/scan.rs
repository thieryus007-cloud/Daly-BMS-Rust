//! Passage sur les dossiers (nouveaux fichiers, modifiés, disparus), puis analyse du son.
//! Entre deux passages, une surveillance légère en lance un dès qu'un dossier a changé.
//! Les fichiers sont ouverts en lecture seule ; seule la suppression les déplace (`corbeille`).

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

use crate::audio;
use crate::config::Config;
use crate::stockage::Stockage;

pub struct Coeur {
    pub config: Config,
    pub base: Mutex<Stockage>,
    en_cours: AtomicBool,
    /// Dossiers illisibles au dernier passage : (nom, erreur).
    pub injoignables: Mutex<Vec<(String, String)>>,
    /// Empreinte des dossiers au début du dernier passage.
    lue: Mutex<Option<u64>>,
}

pub type Partage = Arc<Coeur>;

pub fn maintenant() -> i64 {
    std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Clé stable d'un fichier : chemin relatif au dossier, avec des « / ».
fn cle(racine: &Path, p: &Path) -> Option<String> {
    let morceaux: Option<Vec<&str>> = p.strip_prefix(racine).ok()?.iter().map(|m| m.to_str()).collect();
    Some(morceaux?.join("/"))
}

/// Contenu d'un dossier et de ses sous-dossiers, sans les entrées cachées.
fn parcours(racine: &Path) -> impl Iterator<Item = walkdir::Result<walkdir::DirEntry>> {
    WalkDir::new(racine).into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
}

fn hacher(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl Coeur {
    pub fn nouveau(config: Config, base: Stockage) -> Self {
        Self { config, base: Mutex::new(base), en_cours: AtomicBool::new(false), injoignables: Mutex::new(vec![]), lue: Mutex::new(None) }
    }

    pub fn base(&self) -> MutexGuard<'_, Stockage> {
        self.base.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn en_cours(&self) -> bool {
        self.en_cours.load(Ordering::Relaxed)
    }

    /// Passage complet. Faux si un passage tourne déjà. Bloquant.
    pub fn passer(&self) -> bool {
        if self.en_cours.swap(true, Ordering::SeqCst) {
            return false;
        }
        struct Fin<'a>(&'a AtomicBool);
        impl Drop for Fin<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _fin = Fin(&self.en_cours);
        // Avant la lecture : un changement survenu pendant le passage en demandera un autre.
        *self.lue.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.empreinte());
        let noms: Vec<String> = self.config.dossiers.iter().map(|d| d.nom.clone()).collect();
        match self.base().oublier_sauf(&noms) {
            Ok(0) => {}
            Ok(n) => tracing::info!("{n} titres oubliés : leur dossier n'est plus dans la configuration"),
            Err(e) => tracing::error!("nettoyage : {e:#}"),
        }
        let mut ko = vec![];
        for d in &self.config.dossiers {
            match self.lire_dossier(&d.nom, &d.chemin) {
                Ok(n) => tracing::info!("{} : {n} fichiers nouveaux ou modifiés", d.nom),
                Err(e) => {
                    tracing::warn!("{} : dossier non lu : {e:#}", d.nom);
                    ko.push((d.nom.clone(), format!("{e:#}")));
                }
            }
        }
        *self.injoignables.lock().unwrap_or_else(|e| e.into_inner()) = ko;
        // Avant l'analyse, qui peut être longue, puis après : elle donne l'empreinte du son.
        self.regrouper();
        if let Err(e) = self.analyser() {
            tracing::error!("analyse : {e:#}");
        }
        self.regrouper();
        let copies = self.config.stockage.base.with_file_name("sauvegardes");
        if let Err(e) = self.base().sauvegarder(&copies, maintenant(), 3) {
            tracing::error!("copie de la base : {e:#}");
        }
        if let Err(e) = self.vider(maintenant() - self.config.corbeille.jours * 86_400) {
            tracing::error!("corbeille : {e:#}");
        }
        true
    }

    /// Chemins, tailles et dates des fichiers audio, sans les ouvrir ; un dossier illisible compte comme tel.
    fn empreinte(&self) -> u64 {
        let mut somme = 0u64;
        for d in &self.config.dossiers {
            if std::fs::read_dir(&d.chemin).is_err() {
                somme = somme.wrapping_add(hacher((&d.nom, "illisible")));
                continue;
            }
            for e in parcours(&d.chemin).flatten().filter(|e| e.file_type().is_file() && audio::extension(e.path()).is_some()) {
                if let Ok(m) = e.metadata() {
                    somme = somme.wrapping_add(hacher((&d.nom, e.path(), m.len(), m.modified().ok())));
                }
            }
        }
        somme
    }

    /// Un tour de surveillance : passage si les dossiers ont changé depuis le dernier et n'ont plus
    /// bougé depuis le tour précédent, `avant` (une copie en cours attend sa fin). Bloquant.
    pub fn surveiller(&self, avant: &mut Option<u64>) -> bool {
        if self.en_cours() {
            return false;
        }
        let vue = self.empreinte();
        let stable = avant.replace(vue) == Some(vue);
        if !stable || *self.lue.lock().unwrap_or_else(|e| e.into_inner()) == Some(vue) {
            return false;
        }
        tracing::info!("dossiers modifiés : nouveau passage");
        self.passer()
    }

    fn regrouper(&self) {
        if let Err(e) = self.base().regrouper() {
            tracing::error!("regroupement : {e:#}");
        }
    }

    fn lire_dossier(&self, nom: &str, racine: &Path) -> anyhow::Result<usize> {
        if let Err(e) = std::fs::read_dir(racine) {
            self.base().marquer_source(nom, false)?;
            return Err(e.into());
        }
        let connus = self.base().connus(nom)?;
        let (mut vus, mut inchanges, mut poses, mut complet) = (HashSet::new(), vec![], 0, true);
        for entree in parcours(racine) {
            let entree = match entree {
                Ok(e) => e,
                Err(e) => {
                    tracing::warn!("{nom} : {e}");
                    complet = false;
                    continue;
                }
            };
            let Some(format) = audio::extension(entree.path()).filter(|_| entree.file_type().is_file()) else { continue };
            let (Some(k), Ok(m)) = (cle(racine, entree.path()), entree.metadata()) else {
                tracing::warn!("{nom} : fichier ignoré : {}", entree.path().display());
                complet = false;
                continue;
            };
            let modifie = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            let taille = m.len() as i64;
            vus.insert(k.clone());
            if connus.get(&k) == Some(&(taille, modifie)) {
                inchanges.push(k);
                continue;
            }
            let (e, erreur) = match audio::etiquettes(entree.path()) {
                Ok(e) => (e, None),
                // Mis à la corbeille depuis le début du parcours.
                Err(_) if !entree.path().exists() => continue,
                Err(x) => {
                    let titre = entree.path().file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    (audio::Etiquettes { titre, ..Default::default() }, Some(format!("étiquettes : {x}")))
                }
            };
            self.base().poser_fichier(nom, &k, taille, modifie, &format, &e, erreur.as_deref(), maintenant())?;
            poses += 1;
        }
        self.base().marquer(nom, &inchanges, true)?;
        if complet {
            let disparus: Vec<String> = connus.into_keys().filter(|k| !vus.contains(k)).collect();
            self.base().marquer(nom, &disparus, false)?;
        }
        Ok(poses)
    }

    fn analyser(&self) -> anyhow::Result<()> {
        let travail = self.base().a_analyser()?;
        let suivant = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..self.config.analyse.taches.min(travail.len()) {
                s.spawn(|| {
                    while let Some((id, source, k)) = travail.get(suivant.fetch_add(1, Ordering::Relaxed)) {
                        let Some(d) = self.config.dossiers.iter().find(|d| &d.nom == source) else { continue };
                        let p = d.chemin.join(k);
                        let r = audio::analyser(&p).map_err(|e| e.to_string());
                        // Dossier devenu injoignable : le fichier n'est pas en cause, à refaire.
                        if r.is_err() && std::fs::File::open(&p).is_err() {
                            continue;
                        }
                        if let Err(e) = self.base().poser_son(*id, &r, maintenant()) {
                            tracing::error!("{k} : {e:#}");
                        }
                    }
                });
            }
        });
        if !travail.is_empty() {
            tracing::info!("analyse du son : {} fichiers", travail.len());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stockage::Demande;

    #[test]
    fn cycle_de_vie_d_un_dossier() {
        let d = crate::essai::dossier("cycle");
        let m = d.join("m");
        std::fs::create_dir_all(m.join("sous")).unwrap();
        audio::tests::wav(&m.join("un.wav"), 0.5, 1, "a");
        audio::tests::wav(&m.join("sous/deux.wav"), 0.5, 1, "b");
        std::fs::write(m.join("._un.wav"), b"mac").unwrap();
        std::fs::write(m.join("casse.mp3"), b"non").unwrap();
        let config = Config::analyser(&format!(
            "[stockage]\nbase='x'\n[[dossiers]]\nnom='m'\nchemin='{}'\n", m.display()
        ))
        .unwrap();
        let c = Coeur::nouveau(config, Stockage::memoire());
        let tout = || c.base().chercher(&Demande { doublons: true, limite: 9, ..Default::default() }).unwrap().0;
        assert!(c.passer());
        let t = tout();
        assert_eq!(t.iter().map(|t| t.titre.as_str()).collect::<Vec<_>>(), ["casse", "deux", "un"]);
        assert!(t[0].erreur.is_some() && t[1].copies == 2 && t.iter().all(|t| t.analyse));

        std::fs::remove_file(m.join("un.wav")).unwrap();
        c.passer();
        assert_eq!(tout().iter().map(|t| t.disponible).collect::<Vec<_>>(), [true, true, false]);

        // Dossier injoignable : rien n'est perdu, et tout revient avec lui.
        std::fs::rename(&m, d.join("ailleurs")).unwrap();
        c.passer();
        assert!(tout().iter().all(|t| !t.disponible) && c.injoignables.lock().unwrap().len() == 1);
        std::fs::rename(d.join("ailleurs"), &m).unwrap();
        c.passer();
        assert_eq!(tout().iter().filter(|t| t.disponible).count(), 2);
        assert!(c.base().a_analyser().unwrap().is_empty());
    }

    #[test]
    fn surveillance_des_dossiers() {
        let d = crate::essai::dossier("surveillance");
        let m = d.join("m");
        std::fs::create_dir_all(m.join("sous")).unwrap();
        audio::tests::wav(&m.join("un.wav"), 0.5, 1, "a");
        let config = Config::analyser(&format!(
            "[stockage]\nbase='x'\n[[dossiers]]\nnom='m'\nchemin='{}'\n", m.display()
        ))
        .unwrap();
        let c = Coeur::nouveau(config, Stockage::memoire());
        let titres = || c.base().chercher(&Demande { doublons: true, limite: 9, ..Default::default() }).unwrap().0.iter().filter(|t| t.disponible).count();
        let mut avant = None;
        assert!(c.passer());
        assert!(!c.surveiller(&mut avant) && !c.surveiller(&mut avant), "rien n'a changé");

        // Copie en cours : on attend un tour sans changement, puis un seul passage.
        audio::tests::wav(&m.join("sous/deux.wav"), 0.5, 1, "b");
        assert!(!c.surveiller(&mut avant));
        audio::tests::wav(&m.join("sous/trois.wav"), 0.7, 1, "c");
        assert!(!c.surveiller(&mut avant) && titres() == 1);
        assert!(c.surveiller(&mut avant) && titres() == 3);
        assert!(!c.surveiller(&mut avant));

        // Un fichier qui n'est pas de la musique ne compte pas ; un titre retiré, si.
        std::fs::write(m.join("notes.txt"), b"x").unwrap();
        assert!(!c.surveiller(&mut avant) && !c.surveiller(&mut avant));
        std::fs::remove_file(m.join("un.wav")).unwrap();
        assert!(!c.surveiller(&mut avant) && c.surveiller(&mut avant) && titres() == 2);

        // Disque débranché, puis rebranché.
        std::fs::rename(&m, d.join("ailleurs")).unwrap();
        assert!(!c.surveiller(&mut avant) && c.surveiller(&mut avant) && titres() == 0);
        std::fs::rename(d.join("ailleurs"), &m).unwrap();
        assert!(!c.surveiller(&mut avant) && c.surveiller(&mut avant) && titres() == 2);
    }
}
