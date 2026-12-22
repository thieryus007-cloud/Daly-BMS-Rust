//! Phase 0 — test décisif : capturer et restaurer l'état d'un délai à
//! l'enclenchement et d'un intégrateur Logic-Mesh, sans modifier la crate.
//!
//! `OnDelayP` et `IntegratorP` reprennent la logique de
//! `logic_mesh::blocks::timers::OnDelay` et `logic_mesh::blocks::misc::Integrator`
//! (Copyright (c) 2022-2026, Radu Racariu, licence BSD-3-Clause) et y ajoutent
//! un magasin d'état indexé par l'UUID du bloc : le bloc y écrit à chaque
//! changement de son état et le relit à sa première exécution.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use logic_mesh::base::block::Block;
use logic_mesh::base::engine::{Engine, EngineClient};
use logic_mesh::base::input::InputReader;
use logic_mesh::base::output::Output;
use logic_mesh::blocks::{InputImpl, OutputImpl, registry};
use logic_mesh::prelude::*;
use logic_mesh::single_threaded::SingleThreadedEngine;
use logic_mesh::{BlockProps, Uuid, Value, block};

// ── Magasin d'état (dans home-rules : SQLite, échéances en UTC) ──────────────

#[derive(Clone, Debug, PartialEq)]
enum Etat {
    /// Instant UTC (ms Unix) où l'entrée est passée à vrai ; 0 = entrée fausse.
    Delai { depuis_ms: u64 },
    /// Cumul et dernier état de l'entrée de remise à zéro.
    Integrale { cumul: f64, prev_reset: Option<bool> },
}

static MAGASIN: OnceLock<Mutex<HashMap<Uuid, Etat>>> = OnceLock::new();

fn magasin() -> &'static Mutex<HashMap<Uuid, Etat>> {
    MAGASIN.get_or_init(Default::default)
}

fn lire_etat(id: &Uuid) -> Option<Etat> {
    magasin().lock().unwrap().get(id).cloned()
}

fn ecrire_etat(id: &Uuid, etat: Etat) {
    magasin().lock().unwrap().insert(*id, etat);
}

fn maintenant_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(n)) => Some(n.value),
        _ => None,
    }
}

const SCRUTATION: Duration = Duration::from_millis(50);

// ── Délai à l'enclenchement avec état persistant ─────────────────────────────

#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "timers"]
pub struct OnDelayP {
    #[input(name = "in", kind = "Bool")]
    pub input: InputImpl,
    #[input(kind = "Number")]
    pub delay: InputImpl,
    #[output(kind = "Bool")]
    pub out: OutputImpl,
    depuis_ms: u64,
    restaure: bool,
}

impl Block for OnDelayP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(Etat::Delai { depuis_ms }) = lire_etat(self.id()) {
                self.depuis_ms = depuis_ms;
            }
        }
        self.wait_on_inputs(SCRUTATION).await;

        // Entrée à trois états : seule une valeur fausse EXPLICITE remet le délai
        // à zéro. Une entrée encore inconnue (juste après un chargement ou un
        // redémarrage, avant la première valeur du connecteur) garde l'état.
        let entree = match self.input.value() {
            Some(Value::Bool(b)) => Some(b.value),
            _ => None,
        };
        let entree_trace = entree.unwrap_or(false);
        let delai_ms = nombre(self.delay.value()).unwrap_or(0.0).max(0.0) as u64;
        let avant = self.depuis_ms;
        let now = maintenant_ms();
        match entree {
            Some(false) => {
                self.depuis_ms = 0;
                self.out.set(false.into());
            }
            Some(true) => {
                if self.depuis_ms == 0 {
                    self.depuis_ms = now;
                }
                let ecoule = now.saturating_sub(self.depuis_ms);
                self.out.set((ecoule >= delai_ms).into());
            }
            None => {}
        }
        let entree = entree_trace;
        if self.depuis_ms != avant {
            ecrire_etat(self.id(), Etat::Delai { depuis_ms: self.depuis_ms });
        }
        if std::env::var_os("LM0_DEBUG").is_some() {
            eprintln!(
                "    [délai] t={} entrée={entree} delai_ms={delai_ms} depuis={} delay.val={:?} out={:?}",
                now % 100_000,
                self.depuis_ms % 100_000,
                self.delay.value(),
                self.out.value()
            );
        }
    }
}

// ── Intégrateur avec état persistant ─────────────────────────────────────────

#[block]
#[derive(BlockProps, Debug)]
#[library = "santuario"]
#[category = "misc"]
pub struct IntegratorP {
    #[input(name = "in", kind = "Number")]
    pub input: InputImpl,
    #[input(kind = "Bool")]
    pub reset: InputImpl,
    #[output(kind = "Number")]
    pub out: OutputImpl,
    cumul: f64,
    dernier_ms: u64,
    prev_reset: Option<bool>,
    restaure: bool,
}

impl Block for IntegratorP {
    async fn execute(&mut self) {
        if !self.restaure {
            self.restaure = true;
            if let Some(Etat::Integrale { cumul, prev_reset }) = lire_etat(self.id()) {
                self.cumul = cumul;
                self.prev_reset = prev_reset;
                // dernier_ms reste à 0 : la durée de l'arrêt n'est pas intégrée
                // (valeur d'entrée inconnue pendant l'arrêt).
            }
        }
        self.wait_on_inputs(SCRUTATION).await;

        let v = nombre(self.input.value()).unwrap_or(0.0);
        let reset = matches!(self.reset.value(), Some(Value::Bool(b)) if b.value);
        let now = maintenant_ms();
        let front = matches!(self.prev_reset, Some(false)) && reset;
        self.prev_reset = Some(reset);
        if front {
            self.cumul = 0.0;
            self.dernier_ms = now;
        } else if self.dernier_ms == 0 {
            self.dernier_ms = now;
        } else {
            let dt_s = now.saturating_sub(self.dernier_ms) as f64 / 1000.0;
            self.cumul += v * dt_s;
            self.dernier_ms = now;
        }
        self.out.set(self.cumul.into());
        ecrire_etat(
            self.id(),
            Etat::Integrale { cumul: self.cumul, prev_reset: self.prev_reset },
        );
    }
}

// ── Scénario ─────────────────────────────────────────────────────────────────

async fn sortie(client: &EngineClient, id: Uuid) -> Value {
    client
        .inspect_block(id)
        .await
        .expect("inspect_block")
        .outputs
        .get("out")
        .map(|o| o.val.clone())
        .unwrap_or(Value::Null)
}

/// Fait tourner un moteur le temps de `scenario`, puis l'arrête.
async fn avec_moteur<F, Fut, T>(scenario: F) -> T
where
    F: FnOnce(EngineClient) -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let mut eng = SingleThreadedEngine::new();
    let client = eng.client();
    let arret = client.clone();
    let (_, resultat) = tokio::join!(eng.run(), async move {
        let r = scenario(client).await;
        arret.shutdown().await.expect("shutdown");
        r
    });
    resultat
}

async fn poser_blocs(client: &EngineClient, id_delai: Uuid, id_integ: Uuid) {
    client
        .add_block("OnDelayP", Some(id_delai), Some("santuario"))
        .await
        .expect("add OnDelayP");
    client
        .add_block("IntegratorP", Some(id_integ), Some("santuario"))
        .await
        .expect("add IntegratorP");
    client.write_input(id_delai, "delay", 3000.into()).await.expect("delay");
    client.write_input(id_delai, "in", true.into()).await.expect("in");
    client.write_input(id_integ, "in", 1000.into()).await.expect("in integ");
}

/// Un cycle complet : 1 s de marche, capture, 1 s d'arrêt, reprise.
/// Renvoie (délai mesuré jusqu'à la sortie vraie après reprise, cumul 0,5 s après reprise).
async fn cycle(restaurer: bool) -> (Option<f64>, f64) {
    let id_delai = Uuid::new_v4();
    let id_integ = Uuid::new_v4();
    magasin().lock().unwrap().clear();

    // Moteur A : 1 s de marche.
    let (sortie_a, integ_a) = avec_moteur(|c| async move {
        poser_blocs(&c, id_delai, id_integ).await;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        (sortie(&c, id_delai).await, sortie(&c, id_integ).await)
    })
    .await;
    let capture: HashMap<Uuid, Etat> = magasin().lock().unwrap().clone();
    println!("  moteur A après 1 s : délai.out={sortie_a:?} intégrateur.out={integ_a:?}");
    println!("  état capturé : {capture:?}");

    // Arrêt du processus simulé : magasin vidé, 1 s d'arrêt, restauration éventuelle.
    magasin().lock().unwrap().clear();
    tokio::time::sleep(Duration::from_millis(1000)).await;
    if restaurer {
        *magasin().lock().unwrap() = capture;
    }

    // Moteur B : mêmes UUID, mêmes entrées.
    avec_moteur(|c| async move {
        let reprise = Instant::now();
        poser_blocs(&c, id_delai, id_integ).await;
        let mut cumul_05 = 0.0;
        let mut releve_cumul = false;
        let mut vrai_apres = None;
        while reprise.elapsed() < Duration::from_secs(5) {
            if !releve_cumul && reprise.elapsed() >= Duration::from_millis(500) {
                cumul_05 = nombre(Some(&sortie(&c, id_integ).await)).unwrap_or(f64::NAN);
                releve_cumul = true;
            }
            if releve_cumul
                && vrai_apres.is_none()
                && matches!(sortie(&c, id_delai).await, Value::Bool(b) if b.value)
            {
                vrai_apres = Some(reprise.elapsed().as_secs_f64());
            }
            if vrai_apres.is_some() && releve_cumul {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        (vrai_apres, cumul_05)
    })
    .await
}

/// Mode mesure mémoire : N groupes de 4 blocs reliés (OnDelayP → IntegratorP,
/// OnDelay d'origine → Add d'origine), moteur en marche, puis attente pour la
/// mesure externe du processus.
async fn memoire(n: usize) {
    avec_moteur(|c| async move {
        for _ in 0..n {
            let d = c.add_block("OnDelayP", None, Some("santuario")).await.expect("OnDelayP");
            let i = c.add_block("IntegratorP", None, Some("santuario")).await.expect("IntegratorP");
            let o = c.add_block("OnDelay", None, None).await.expect("OnDelay");
            let a = c.add_block("Add", None, None).await.expect("Add");
            for (src, dst, pin_dst) in [(d, i, "reset"), (o, a, "in0")] {
                let link = logic_mesh::base::program::LinkData::new(src, "out", dst, pin_dst);
                c.connect(link).await.expect("connect");
            }
            c.write_input(d, "in", true.into()).await.expect("in");
            c.write_input(d, "delay", 1000.into()).await.expect("delay");
            c.write_input(i, "in", 1000.into()).await.expect("in");
            c.write_input(o, "in", true.into()).await.expect("in");
            c.write_input(o, "delay", 1000.into()).await.expect("delay");
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
        println!("PRÊT n={n} blocs={} pid={}", n * 4, std::process::id());
        tokio::time::sleep(Duration::from_secs(12)).await;
    })
    .await;
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    registry::register::<OnDelayP>().expect("register OnDelayP");
    registry::register::<IntegratorP>().expect("register IntegratorP");

    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("memoire") {
        let n = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        memoire(n).await;
        return;
    }

    println!("== Cycle AVEC restauration");
    let (delai, cumul) = cycle(true).await;
    println!("  RÉSULTAT : sortie du délai vraie {delai:?} s après reprise (attendu ≈ 1,0) ; cumul à 0,5 s = {cumul:.0} W·s (attendu ≈ 1500)");

    println!("== Cycle TÉMOIN sans restauration");
    let (delai, cumul) = cycle(false).await;
    println!("  RÉSULTAT : sortie du délai vraie {delai:?} s après reprise (attendu ≈ 3,0) ; cumul à 0,5 s = {cumul:.0} W·s (attendu ≈ 500)");
}
