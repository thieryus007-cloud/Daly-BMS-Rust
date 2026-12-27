//! Historique d'écoute : suit ce que joue l'enceinte, quelle que soit la commande (page,
//! application Sonos, touches de l'enceinte). Reste dans la base locale.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::lecteur::{Etat, Lecteur};
use crate::scan::{maintenant, Partage};

/// En dessous, un titre n'a fait que passer : rien n'est noté.
const NOTE_MS: i64 = 5_000;
/// Relecture de secours, si un événement de l'enceinte s'est perdu.
const RELECTURE: Duration = Duration::from_secs(20);
/// Plus long trou compté entre deux relevés (au-delà : machine en veille ou enceinte muette).
const TROU_MAX_MS: i64 = 60_000;
/// Après un redémarrage du service, l'écoute en cours reprend si elle date de moins que cela.
pub const REPRISE_S: i64 = 120;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fiche {
    /// Son écouté : `yt:<identifiant>` ou empreinte du fichier ; vide hors de la bibliothèque.
    pub son: String,
    pub titre: String,
    pub artiste: Option<String>,
    pub album: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct Releve {
    pub adresse: String,
    pub fiche: Fiche,
    pub joue: bool,
    pub position_ms: i64,
    pub duree_ms: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ecoute {
    /// Ligne en base, une fois notée.
    pub id: Option<i64>,
    pub adresse: String,
    pub fiche: Fiche,
    pub debut_ts: i64,
    pub ecoute_ms: i64,
    pub duree_ms: i64,
}

/// Écoute en cours et dernier relevé.
#[derive(Default)]
pub struct Suivi {
    pub en_cours: Option<Ecoute>,
    dernier: Option<(i64, bool, i64)>,
}

impl Suivi {
    /// Prend un relevé fait à `t_ms` (horloge monotone) et `ts` (heure). Renvoie l'écoute finie, s'il
    /// y en a une ; l'écoute en cours est dans `en_cours`.
    pub fn relever(&mut self, t_ms: i64, ts: i64, r: Option<Releve>) -> Option<Ecoute> {
        let passe = match self.dernier {
            Some((t, true, _)) => (t_ms - t).clamp(0, TROU_MAX_MS),
            _ => 0,
        };
        let avant = self.dernier.map_or(0, |d| d.2);
        self.dernier = r.as_ref().map(|r| (t_ms, r.joue, r.position_ms));
        let Some(r) = r else {
            let mut e = self.en_cours.take()?;
            e.ecoute_ms += passe;
            return Some(e);
        };
        if let Some(e) = self.en_cours.as_mut().filter(|e| e.adresse == r.adresse) {
            // Le même titre deux fois de suite : retour au début après la moitié.
            let recommence = r.position_ms < 10_000 && avant > r.position_ms && e.duree_ms > 0 && avant * 2 >= e.duree_ms;
            if !recommence {
                e.ecoute_ms += passe;
                e.duree_ms = r.duree_ms.max(e.duree_ms);
                return None;
            }
        }
        // Le temps depuis le dernier relevé se partage entre l'ancien titre et le nouveau.
        let deja = if r.joue { passe.min(r.position_ms.max(0)) } else { 0 };
        let finie = self.en_cours.take().map(|mut e| {
            e.ecoute_ms += passe - deja;
            e
        });
        self.en_cours = Some(Ecoute {
            id: None,
            adresse: r.adresse,
            fiche: r.fiche,
            debut_ts: ts - deja / 1000,
            ecoute_ms: deja,
            duree_ms: r.duree_ms,
        });
        finie
    }
}

fn releve(c: &Partage, e: Etat) -> anyhow::Result<Option<Releve>> {
    if e.adresse.is_empty() || e.etat == "arrêt" {
        return Ok(None);
    }
    let fiche = match e.titre {
        Some(t) => Fiche {
            son: c.base().son_de(t.id)?.unwrap_or_default(),
            titre: t.titre,
            artiste: t.artiste,
            album: t.album,
            source: t.source,
        },
        None => Fiche { titre: e.autre.unwrap_or_else(|| "Autre source".into()), source: "autre".into(), ..Default::default() },
    };
    Ok(Some(Releve { adresse: e.adresse, fiche, joue: e.etat == "lecture", position_ms: e.position_ms, duree_ms: e.duree_ms }))
}

pub async fn suivre(l: Arc<Lecteur>, c: Partage) {
    let origine = Instant::now();
    let mut evenements = l.suivre();
    let mut s = Suivi::default();
    let mut premier = true;
    loop {
        // Une annonce interrompt un titre sans finir son écoute.
        let etat = l.etat().await;
        if etat.as_ref().is_ok_and(|e| e.adresse.contains("/annonce/")) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }
        match etat.and_then(|e| releve(&c, e)) {
            Ok(r) => {
                let finie = s.relever(origine.elapsed().as_millis() as i64, maintenant(), r);
                let b = c.base();
                if std::mem::take(&mut premier) {
                    if let Some(e) = &mut s.en_cours {
                        match b.reprendre_ecoute(&e.fiche, maintenant()) {
                            Ok(Some((id, debut_ts, ms))) => (e.id, e.debut_ts, e.ecoute_ms) = (Some(id), debut_ts, ms),
                            Ok(None) => {}
                            Err(x) => tracing::error!("historique : {x:#}"),
                        }
                    }
                }
                let mut finie = finie;
                for e in finie.iter_mut().chain(&mut s.en_cours).filter(|e| e.ecoute_ms >= NOTE_MS) {
                    match b.noter_ecoute(e, maintenant()) {
                        Ok(id) => e.id = Some(id),
                        Err(x) => tracing::error!("historique : {x:#}"),
                    }
                }
            }
            // Enceinte muette : le trou sera borné au prochain relevé.
            Err(e) => tracing::debug!("historique : {e:#}"),
        }
        let _ = tokio::time::timeout(RELECTURE, evenements.changed()).await;
        // Un changement de titre arrive en plusieurs événements rapprochés.
        tokio::time::sleep(Duration::from_millis(300)).await;
        evenements.mark_unchanged();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: &str, joue: bool, position_s: i64) -> Option<Releve> {
        let fiche = Fiche { titre: a.into(), ..Default::default() };
        Some(Releve { adresse: a.into(), fiche, joue, position_ms: position_s * 1000, duree_ms: 200_000 })
    }

    fn suivi(pas: &[(i64, Option<Releve>)]) -> Vec<(String, i64, i64)> {
        let mut s = Suivi::default();
        let mut v: Vec<Ecoute> = pas.iter().filter_map(|(t, r)| s.relever(t * 1000, 1000 + t, r.clone())).collect();
        v.extend(s.en_cours);
        v.into_iter().map(|e| (e.adresse, e.debut_ts - 1000, e.ecoute_ms / 1000)).collect()
    }

    #[test]
    fn les_pauses_ne_comptent_pas() {
        let v = suivi(&[(0, r("a", true, 0)), (20, r("a", true, 20)), (30, r("a", false, 30)), (90, r("a", true, 30)), (100, r("a", true, 40)), (110, None)]);
        assert_eq!(v, [("a".into(), 0, 50)]);
    }

    #[test]
    fn changement_vu_en_retard_partage_entre_les_deux_titres() {
        let v = suivi(&[(0, r("a", true, 180)), (30, r("b", true, 10)), (40, r("b", true, 20))]);
        assert_eq!(v, [("a".into(), 0, 20), ("b".into(), 20, 20)]);
    }

    #[test]
    fn meme_titre_deux_fois_mais_pas_un_retour_en_arriere() {
        let v = suivi(&[(0, r("a", true, 170)), (30, r("a", true, 0)), (60, r("a", true, 30))]);
        assert_eq!(v.len(), 2);
        let v = suivi(&[(0, r("a", true, 20)), (30, r("a", true, 0)), (60, r("a", true, 30))]);
        assert_eq!(v, [("a".into(), 0, 60)]);
    }

    #[test]
    fn longue_absence_de_releve_bornee() {
        assert_eq!(suivi(&[(0, r("a", true, 0)), (7200, r("a", true, 100))]), [("a".into(), 0, 60)]);
    }
}
