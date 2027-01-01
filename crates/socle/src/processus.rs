//! Consommation réelle des processus : deux relevés de `/proc/<pid>/stat`, et la différence.
//!
//! `ps %cpu` donne la moyenne depuis le lancement : un service qui a beaucoup travaillé il y a deux
//! jours y paraît encore occupé. Commun à daly-bms-server (écran Système) et energy-manager.

use std::collections::HashMap;
use std::time::Instant;

/// Unités de temps processeur par seconde dans `/proc` : 100 sur tout Linux (USER_HZ).
const TICS_PAR_SECONDE: f64 = 100.0;

/// Un processus tel que lu dans `/proc/<pid>/stat`.
#[derive(Debug, Clone, PartialEq)]
pub struct Processus {
    pub nom: String,
    pub etat: String,
    /// Temps processeur utilisé depuis son démarrage, tous fils compris.
    pub tics: u64,
    /// Heure de démarrage : distingue deux processus qui ont eu le même PID.
    pub debut: u64,
    pub pages: u64,
}

/// Relevé des processus ; deux relevés donnent la consommation entre les deux.
pub struct Releve {
    a: Instant,
    pub processus: HashMap<u32, Processus>,
}

fn lire_stat(texte: &str) -> Option<Processus> {
    // Le nom peut contenir des espaces et des parenthèses : la dernière ferme.
    let (tete, suite) = texte.rsplit_once(')')?;
    let f: Vec<&str> = suite.split_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some(Processus {
        nom: tete.split_once('(')?.1.to_string(),
        etat: f.first()?.to_string(),
        tics: n(11)? + n(12)?,
        debut: n(19)?,
        pages: n(21)?,
    })
}

impl Releve {
    /// Aucun processus : à la place d'un relevé qui a échoué.
    pub fn vide() -> Self {
        Self { a: Instant::now(), processus: HashMap::new() }
    }

    /// Lecture bloquante (quelques millisecondes) : à lancer hors du fil asynchrone.
    pub fn lire() -> Self {
        let processus = std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let pid: u32 = e.file_name().to_str()?.parse().ok()?;
                Some((pid, lire_stat(&std::fs::read_to_string(e.path().join("stat")).ok()?)?))
            })
            .collect();
        Self { a: Instant::now(), processus }
    }

    /// Les `combien` processus les plus actifs depuis le relevé `avant` : PID et consommation
    /// (100 = un cœur occupé en permanence), du plus actif au moins actif.
    pub fn plus_actifs(&self, avant: &Self, combien: usize) -> Vec<(u32, f32)> {
        plus_actifs(&avant.processus, &self.processus, self.a.duration_since(avant.a).as_secs_f64(), combien)
    }
}

/// À consommation égale, les plus lourds en mémoire d'abord. Un processus né entre les deux relevés
/// compte depuis sa naissance.
fn plus_actifs(avant: &HashMap<u32, Processus>, apres: &HashMap<u32, Processus>, secondes: f64, combien: usize) -> Vec<(u32, f32)> {
    let mut l: Vec<(u32, f32, u64)> = apres
        .iter()
        .map(|(pid, p)| {
            let deja = avant.get(pid).filter(|x| x.debut == p.debut).map_or(0, |x| x.tics);
            let utilise = p.tics.saturating_sub(deja) as f64 / TICS_PAR_SECONDE;
            (*pid, (utilise / secondes.max(0.1) * 100.0) as f32, p.pages)
        })
        .collect();
    l.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
    l.truncate(combien);
    l.into_iter().map(|(pid, cpu, _)| (pid, cpu)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processus_lu_dans_proc() {
        let p = lire_stat("186673 (santuario-musiq) S 1 186673 186673 0 -1 4194560 3563 29 298 0 110321 3946 0 0 30 10 3 0 15377462 574308352 2044 18446744073709551615 1 1 0 0").unwrap();
        assert_eq!((p.nom.as_str(), p.etat.as_str(), p.tics, p.debut, p.pages), ("santuario-musiq", "S", 114_267, 15_377_462, 2044));
        let p = lire_stat("7 (a) b (c) R 1 7 7 0 -1 0 0 0 0 0 5 6 0 0 20 0 1 0 99 0 3").unwrap();
        assert_eq!((p.nom.as_str(), p.tics, p.debut, p.pages), ("a) b (c", 11, 99, 3));
        assert_eq!(lire_stat("7 (tronqué) R 1 7"), None);
    }

    #[test]
    fn consommation_entre_deux_releves() {
        let p = |tics, debut, pages| Processus { nom: "x".into(), etat: "S".into(), tics, debut, pages };
        // 1 : a beaucoup travaillé, au repos ; 2 : deux cœurs ; 3 : né depuis ; 4 : même PID, autre processus ; 5 : fini.
        let avant = HashMap::from([(1, p(114_267, 10, 9)), (2, p(1_000, 10, 1)), (4, p(5_000, 10, 1)), (5, p(1, 10, 1))]);
        let apres = HashMap::from([(1, p(114_267, 10, 9)), (2, p(7_000, 10, 1)), (3, p(300, 900, 1)), (4, p(30, 900, 1))]);
        assert_eq!(plus_actifs(&avant, &apres, 30.0, 20), [(2, 200.0), (3, 10.0), (4, 1.0), (1, 0.0)]);
        // Au repos, les plus lourds d'abord ; pas plus de lignes que demandé.
        let tous: HashMap<u32, Processus> = (1..=30).map(|i| (i, p(50, 1, i as u64))).collect();
        let l = plus_actifs(&tous, &tous, 30.0, 20);
        assert_eq!((l.len(), l[0], l[19]), (20, (30, 0.0), (11, 0.0)));
    }

    #[test]
    fn rien_dans_un_releve_vide() {
        assert!(Releve::vide().plus_actifs(&Releve::vide(), 10).is_empty());
    }
}
