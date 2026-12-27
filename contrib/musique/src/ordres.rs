//! Ordres des automatismes (home-rules) : `POST /api/v1/musique/ordre`. L'ordre est vérifié,
//! accepté tout de suite puis exécuté dans l'ordre d'arrivée ; une panne d'exécution est donnée
//! par `erreur_ordre` dans l'état de l'enceinte.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;

use crate::lecteur::{Lecteur, Ou};

/// Durée la plus longue d'une montée ou d'une baisse progressive (min).
pub const DUREE_MAX_MIN: f64 = 60.0;
/// Volume de départ d'une montée progressive.
const DEPART: u8 = 1;
/// Écart le plus court entre deux réglages du volume.
const PAS_MIN_MS: u64 = 500;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ordre {
    pub action: String,
    /// Nom d'une liste, ou clé d'une liste automatique (`mix`, `favoris`…).
    pub liste: Option<String>,
    pub volume: Option<u8>,
    /// Montée ou baisse progressive ; 0 ou absente : tout de suite.
    pub duree_min: Option<f64>,
    /// Phrase à dire (`annoncer`).
    pub texte: Option<String>,
}

impl Ordre {
    /// Refuse un ordre incomplet ou hors limites avant toute commande.
    pub fn verifier(&self, volume_max: u8) -> Result<(), String> {
        if self.volume.is_some_and(|v| v > volume_max) {
            return Err(format!("volume au-dessus de la limite ({volume_max})"));
        }
        if self.duree_min.is_some_and(|d| !(0.0..=DUREE_MAX_MIN).contains(&d)) {
            return Err(format!("durée de 0 à {DUREE_MAX_MIN} min"));
        }
        match self.action.as_str() {
            "jouer" if self.liste.as_deref().is_none_or(|l| l.trim().is_empty()) => Err("liste manquante".into()),
            "volume" if self.volume.is_none() => Err("volume manquant".into()),
            "annoncer" => crate::annonce::verifier(self.texte.as_deref().unwrap_or("")),
            "jouer" | "volume" | "arreter" | "pause" | "reprendre" | "basculer" | "suivant" | "precedent" => Ok(()),
            a => Err(format!("action « {a} » inconnue")),
        }
    }

    fn duree(&self) -> Duration {
        Duration::from_secs_f64(self.duree_min.unwrap_or(0.0) * 60.0)
    }
}

/// Réglages successifs du volume, de `de` (exclu) à `vers` (compris), et attente avant chacun.
fn marches(de: u8, vers: u8, duree: Duration) -> (Duration, Vec<u8>) {
    let ecart = de.abs_diff(vers) as u64;
    let n = ecart.min(duree.as_millis() as u64 / PAS_MIN_MS);
    if n == 0 {
        return (Duration::ZERO, vec![vers]);
    }
    let v = (1..=n).map(|i| (de as f64 + (vers as f64 - de as f64) * i as f64 / n as f64).round() as u8);
    (duree / n as u32, v.collect())
}

impl Lecteur {
    /// Abandonne la montée ou la baisse en cours ; le volume reste où il est.
    pub fn interrompre(&self) -> u64 {
        self.fondu.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Mène le volume à `vers` en `duree`. S'arrête dès que quelqu'un d'autre change le volume ou
    /// arrête la musique. `arret` : met en pause à la fin, puis remet le volume d'avant.
    async fn glisser(&self, vers: u8, duree: Duration, arret: bool, tour: u64) -> anyhow::Result<()> {
        let depart = self.lire_volume().await?;
        let (attente, volumes) = marches(depart, vers, duree);
        let mut pose = depart;
        for v in volumes {
            tokio::time::sleep(attente).await;
            // Une annonce en cours change le volume, puis le remet.
            let _annonce = self.annonce.lock().await;
            if self.fondu.load(Ordering::SeqCst) != tour {
                return Ok(());
            }
            if !self.joue().await? {
                // Arrêtée pendant la baisse : le prochain départ ne doit pas être muet.
                if arret && self.lire_volume().await? == pose {
                    self.volume(depart.min(self.volume_max)).await?;
                }
                return Ok(());
            }
            if self.lire_volume().await? != pose {
                tracing::info!("volume changé à la main : variation progressive abandonnée");
                return Ok(());
            }
            self.volume(v).await?;
            pose = v;
        }
        if arret {
            self.pause().await?;
            self.volume(depart.min(self.volume_max)).await?;
        }
        Ok(())
    }

    fn lancer_glisser(self: &Arc<Self>, vers: u8, duree: Duration, arret: bool) {
        let (l, tour) = (self.clone(), self.interrompre());
        tokio::spawn(async move {
            let r = l.glisser(vers, duree, arret, tour).await;
            l.noter_ordre(r.err());
        });
    }

    async fn executer(self: &Arc<Self>, o: &Ordre, ids: Vec<i64>) -> anyhow::Result<()> {
        let duree = o.duree();
        match o.action.as_str() {
            "jouer" => {
                self.interrompre();
                let ids = self.preferer(&ids)?;
                let montee = o.volume.filter(|v| !duree.is_zero() && *v > DEPART);
                self.ajouter(&ids, false, Ou::Maintenant, montee.map(|_| DEPART).or(o.volume)).await?;
                self.preparer(ids, false);
                if let Some(v) = montee {
                    self.lancer_glisser(v, duree, false);
                }
                Ok(())
            }
            "volume" => {
                let v = o.volume.unwrap_or_default();
                if duree.is_zero() || !self.joue().await? {
                    self.interrompre();
                    self.volume(v).await
                } else {
                    self.lancer_glisser(v, duree, false);
                    Ok(())
                }
            }
            "arreter" if !self.joue().await? => Ok(()),
            "arreter" if !duree.is_zero() => {
                self.lancer_glisser(0, duree, true);
                Ok(())
            }
            "arreter" | "pause" => self.pause().await,
            "reprendre" => self.reprendre().await,
            "basculer" if self.joue().await? => self.pause().await,
            "basculer" => self.reprendre().await,
            "suivant" => self.suivant().await,
            "precedent" => self.precedent().await,
            "annoncer" => self.annoncer(o.texte.as_deref().unwrap_or(""), o.volume).await,
            a => anyhow::bail!("action « {a} » inconnue"),
        }
    }

    /// Exécute à la suite les ordres reçus.
    pub async fn suivre_ordres(self: Arc<Self>, mut file: tokio::sync::mpsc::Receiver<(Ordre, Vec<i64>)>) {
        while let Some((o, ids)) = file.recv().await {
            let r = self.executer(&o, ids).await;
            match &r {
                Ok(()) => tracing::info!("ordre {} liste={:?} volume={:?} durée={:?} min", o.action, o.liste, o.volume, o.duree_min),
                Err(e) => tracing::warn!("ordre {} : {e:#}", o.action),
            }
            self.noter_ordre(r.err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(v: serde_json::Value) -> Ordre {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn ordres_refuses_avant_toute_commande() {
        use serde_json::json;
        assert!(o(json!({"action": "jouer", "liste": "mix", "volume": 15, "duree_min": 10})).verifier(15).is_ok());
        for v in [
            json!({"action": "jouer"}),
            json!({"action": "jouer", "liste": " "}),
            json!({"action": "volume"}),
            json!({"action": "volume", "volume": 16}),
            json!({"action": "arreter", "duree_min": 61}),
            json!({"action": "arreter", "duree_min": -1}),
            json!({"action": "vider"}),
            json!({"action": "annoncer", "texte": " "}),
        ] {
            assert!(o(v.clone()).verifier(15).is_err(), "{v}");
        }
    }

    #[test]
    fn marches_du_volume() {
        let min = |m: u64| Duration::from_secs(60 * m);
        assert_eq!(marches(1, 5, min(4)), (min(1), vec![2, 3, 4, 5]));
        assert_eq!(marches(3, 0, min(3)), (min(1), vec![2, 1, 0]));
        assert_eq!(marches(1, 9, Duration::ZERO), (Duration::ZERO, vec![9]));
        assert_eq!(marches(0, 10, Duration::from_secs(1)), (Duration::from_millis(500), vec![5, 10]));
        assert_eq!(marches(7, 7, min(1)).1, vec![7]);
    }
}
