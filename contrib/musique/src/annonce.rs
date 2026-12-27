//! Annonces parlées : la voix est calculée sur cette machine (Piper), sans service extérieur, puis
//! jouée par l'enceinte. Ce qui jouait est interrompu, puis repris à la même place. Enceinte à zéro :
//! aucune annonce, quelqu'un a voulu le silence.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

use tokio::io::AsyncWriteExt;

use crate::config::Annonces;
use crate::conversion::{convertir, gain_db, Voisins};
use crate::lecteur::Lecteur;
use crate::audio;

pub const TEXTE_MAX: usize = 300;
/// Annonces gardées : les mêmes phrases reviennent.
const GARDEES: usize = 60;
/// Une phrase de 300 caractères demande moins de 10 s de calcul sur un Pi5.
const CALCUL_MAX: Duration = Duration::from_secs(40);

/// Texte à dire : une ligne, sans émoji ni signe que la voix épellerait.
pub fn nettoyer(texte: &str) -> String {
    let garde = |c: char| c.is_alphanumeric() || " .,;:!?'’\"()%€°+-/&".contains(c);
    let t: String = texte.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| garde(*c)).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn verifier(texte: &str) -> Result<(), String> {
    match nettoyer(texte).chars().count() {
        0 => Err("texte à annoncer manquant".into()),
        n if n > TEXTE_MAX => Err(format!("annonce : {TEXTE_MAX} caractères au plus")),
        _ => Ok(()),
    }
}

pub struct Voix {
    config: Annonces,
    pub dossier: PathBuf,
    cible: f64,
    /// Une phrase à la fois.
    tour: tokio::sync::Mutex<()>,
}

impl Voix {
    pub fn nouvelle(config: &Annonces, dossier: PathBuf, cible: f64) -> Self {
        Self { config: config.clone(), dossier, cible, tour: Default::default() }
    }

    pub fn volume(&self) -> u8 {
        self.config.volume
    }

    /// Fichier de la phrase, calculé au besoin, et sa durée.
    pub async fn dire(&self, texte: &str) -> anyhow::Result<(PathBuf, Duration)> {
        let _tour = self.tour.lock().await;
        let texte = nettoyer(texte);
        let cle = blake3::hash(format!("{}|{texte}", self.config.modele.display()).as_bytes()).to_hex();
        let sortie = self.dossier.join(format!("{cle}.flac"));
        if !sortie.exists() {
            std::fs::create_dir_all(&self.dossier)?;
            let brut = self.dossier.join(format!("{cle}.wav"));
            let r = self.calculer(&texte, &brut).await;
            let (b, s, cible) = (brut.clone(), sortie.clone(), self.cible);
            let r = match r {
                Ok(()) => tokio::task::spawn_blocking(move || {
                    let son = audio::analyser(&b)?;
                    convertir(&b, &s, gain_db(son.lufs, son.pic_db, cible), &Voisins::default())
                })
                .await?,
                e => e,
            };
            let _ = std::fs::remove_file(&brut);
            r?;
            self.purger(&sortie)?;
        }
        let ms = audio::etiquettes(&sortie)?.duree_ms;
        anyhow::ensure!(ms > 0, "annonce vide");
        Ok((sortie, Duration::from_millis(ms as u64)))
    }

    async fn calculer(&self, texte: &str, sortie: &Path) -> anyhow::Result<()> {
        let mut p = tokio::process::Command::new(&self.config.programme)
            .arg("--model")
            .arg(&self.config.modele)
            .arg("--output_file")
            .arg(sortie)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| anyhow::anyhow!("voix {} : {e}", self.config.programme.display()))?;
        let mut entree = p.stdin.take().ok_or_else(|| anyhow::anyhow!("voix sans entrée"))?;
        entree.write_all(format!("{texte}\n").as_bytes()).await?;
        drop(entree);
        let fin = tokio::time::timeout(CALCUL_MAX, p.wait()).await.map_err(|_| anyhow::anyhow!("voix : calcul trop long"))??;
        anyhow::ensure!(fin.success(), "voix : {fin}");
        Ok(())
    }

    fn purger(&self, garde: &Path) -> anyhow::Result<()> {
        let mut f: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(&self.dossier)?
            .flatten()
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .filter(|(_, p)| p != garde)
            .collect();
        f.sort();
        for (_, p) in &f[..f.len().saturating_sub(GARDEES - 1)] {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
}

/// Nom de fichier d'annonce tel que ce service les écrit.
pub fn nom_correct(nom: &str) -> bool {
    nom.strip_suffix(".flac").is_some_and(|n| n.len() == 64 && n.bytes().all(|c| c.is_ascii_hexdigit()))
}

impl Lecteur {
    /// Dit une phrase, puis remet la musique là où elle était.
    pub async fn annoncer(&self, texte: &str, volume: Option<u8>) -> anyhow::Result<()> {
        let volume = volume.unwrap_or(self.voix.volume()).min(self.volume_max);
        // La phrase est prête avant de toucher à la musique.
        let (fichier, duree) = self.voix.dire(texte).await?;
        let nom = fichier.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let adresse = self.base_flux().await?.replace("/flux", "/annonce") + "/" + nom;
        // Ni la file ni le volume ne bougent pendant l'annonce.
        let _file = self.avant.lock().await;
        let _volume = self.annonce.lock().await;
        let avant = self.photographier().await?;
        if avant.volume == "0" {
            tracing::info!("annonce sautée : enceinte à zéro");
            return Ok(());
        }
        let mode = self.mode_lu().await?;
        let dite = self.diffuser(&adresse, volume, duree, avant.jouait).await;
        let remise = self.reprendre_apres(&adresse, &avant, &mode, volume).await;
        dite.and(remise)
    }

    async fn diffuser(&self, adresse: &str, volume: u8, duree: Duration, jouait: bool) -> anyhow::Result<()> {
        if jouait {
            // Une musique mise en pause ne change pas de volume à l'oreille.
            self.pause().await?;
        }
        self.jouer_adresse(adresse, "Annonce", duree).await?;
        self.volume(volume).await?;
        self.reprendre().await?;
        let (debut, mut partie) = (Instant::now(), false);
        while debut.elapsed() < duree + Duration::from_secs(8) {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let (etat, joue) = self.transport().await?;
            // Quelqu'un a lancé autre chose, ou a mis en pause : l'annonce s'arrête là.
            if joue != adresse || etat == "PAUSED_PLAYBACK" {
                return Ok(());
            }
            match etat.as_str() {
                "PLAYING" | "TRANSITIONING" => partie = true,
                _ if partie => return Ok(()),
                _ => anyhow::ensure!(debut.elapsed() < Duration::from_secs(5), "annonce non lancée par l'enceinte"),
            }
        }
        anyhow::bail!("fin de l'annonce non vue")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texte_a_dire() {
        assert_eq!(nettoyer("🧺 Lave-linge :\n cycle  terminé (21 %) !"), "Lave-linge : cycle terminé (21 %) !");
        assert!(verifier("🧺").is_err() && verifier(&"a".repeat(301)).is_err() && verifier("Bonjour").is_ok());
    }

    #[test]
    fn noms_servis() {
        assert!(nom_correct(&format!("{}.flac", "a1".repeat(32))));
        assert!(!nom_correct("../musique.db") && !nom_correct("a.flac") && !nom_correct(&format!("{}.wav", "a".repeat(64))));
    }

    #[tokio::test]
    async fn voix_absente_dite_clairement() {
        let d = crate::essai::dossier("voix");
        let c = Annonces { programme: d.join("absent"), ..Default::default() };
        let e = Voix::nouvelle(&c, d.join("annonces"), -16.0).dire("Bonjour").await.unwrap_err();
        assert!(e.to_string().starts_with("voix "), "{e}");
    }
}
