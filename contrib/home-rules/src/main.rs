//! home-rules — moteur de règles de la maison sur le Pi5.
//!
//! Usage :
//!   home-rules [--config /etc/home-rules/config.toml]   service
//!   home-rules verifier FICHIER.json…                     analyse, validation et tests, hors ligne
//!   home-rules mesurer FICHIER.json [N]                   durée d'évaluation et mémoire (étape 1)

mod api;
mod automatisme;
mod besoins;
mod bilan;
mod changements;
mod config;
mod executeur;
mod historique;
mod journal;
mod lieux;
mod mode_maison;
mod modeles;
mod moteur;
mod mqtt;
mod musique;
mod objets;
mod programme;
mod registre;
mod rejeu;
mod rejeu_programme;
mod runtime;
mod soleil;
mod sources;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::mpsc;
use tracing_subscriber::EnvFilter;

use crate::config::Config;
use crate::automatisme::Genre;
use crate::moteur::Moteur;
use crate::programme::MoteurLm;
use crate::runtime::{Message, Runtime};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with_target(false)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("verifier") => verifier(&args[1..]).await,
        Some("mesurer") => mesurer(&args[1..]).await,
        Some("rejeu-programme") => rejeu_programme::ligne_de_commande(),
        Some("--config") => service(args.get(1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("--config CHEMIN"))?).await,
        None => service(PathBuf::from("/etc/home-rules/config.toml")).await,
        Some(a) => anyhow::bail!("argument inconnu « {a} » (verifier, mesurer, rejeu-programme, --config)"),
    }
}

fn lire(fichier: &str) -> anyhow::Result<automatisme::Automatisme> {
    let v: Value = serde_json::from_slice(&std::fs::read(fichier)?)?;
    automatisme::analyser(v).map_err(anyhow::Error::msg)
}

/// Vérifie des fichiers sans service : structure, graphe (moteur), cas de test.
async fn verifier(fichiers: &[String]) -> anyhow::Result<()> {
    anyhow::ensure!(!fichiers.is_empty(), "verifier FICHIER.json…");
    let moteur = Moteur::demarrer()?;
    let mut echecs = 0;
    for f in fichiers {
        let r = async {
            let a = lire(f)?;
            if a.genre == Genre::Programme {
                println!("{f} : programme valide, {} bloc(s)", a.blocs.len());
                return Ok(None);
            }
            moteur.valider(Arc::new(a.contenu.clone())).await.map_err(anyhow::Error::msg)?;
            Ok::<_, anyhow::Error>(Some(runtime::tests(&moteur, &a).await))
        }
        .await;
        match r {
            Ok(None) => {}
            Ok(Some(tests)) => {
                let ko: Vec<&Value> = tests.iter().filter(|t| t["ok"] != json!(true)).collect();
                println!("{f} : graphe valide, {} test(s), {} échec(s)", tests.len(), ko.len());
                for t in ko {
                    println!("  ✗ {} : {}", t["nom"].as_str().unwrap_or("?"), t["erreur"].as_str().unwrap_or("?"));
                }
                echecs += tests.iter().filter(|t| t["ok"] != json!(true)).count();
            }
            Err(e) => {
                println!("{f} : {e:#}");
                echecs += 1;
            }
        }
    }
    anyhow::ensure!(echecs == 0, "{echecs} échec(s)");
    Ok(())
}

fn rss_ko() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    s.lines().find(|l| l.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()
}

/// Mesure l'évaluation du premier cas de test, répétée N fois (1000 par défaut).
async fn mesurer(args: &[String]) -> anyhow::Result<()> {
    let f = args.first().ok_or_else(|| anyhow::anyhow!("mesurer FICHIER.json [N]"))?;
    let n: usize = args.get(1).map_or(Ok(1000), |s| s.parse())?;
    let rss_avant = rss_ko();
    let a = lire(f)?;
    let moteur = Moteur::demarrer()?;
    let t = a.meta.tests.first().ok_or_else(|| anyhow::anyhow!("aucun cas de test dans {f}"))?;
    let entree = runtime::entree_test(&a, t);
    let contenu = Arc::new(a.contenu.clone());
    let debut = Instant::now();
    moteur.evaluer("mesure", a.empreinte, contenu.clone(), entree.clone(), false).await.map_err(anyhow::Error::msg)?;
    let premiere = debut.elapsed();
    let mut durees = Vec::with_capacity(n);
    let mut aller_retour = Vec::with_capacity(n);
    for _ in 0..n {
        let t0 = Instant::now();
        let ev = moteur.evaluer("mesure", a.empreinte, contenu.clone(), entree.clone(), false).await.map_err(anyhow::Error::msg)?;
        aller_retour.push(t0.elapsed().as_micros());
        durees.push(u128::from(ev.duree_us));
    }
    durees.sort_unstable();
    aller_retour.sort_unstable();
    let q = |v: &[u128], p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    println!("{f} : {n} évaluations");
    println!("  première (analyse du graphe comprise) : {} µs", premiere.as_micros());
    println!("  moteur      : médiane {} µs, p99 {} µs, max {} µs", q(&durees, 0.5), q(&durees, 0.99), durees[n - 1]);
    println!("  aller-retour: médiane {} µs, p99 {} µs, max {} µs", q(&aller_retour, 0.5), q(&aller_retour, 0.99), aller_retour[n - 1]);
    println!("  mémoire résidente : {} Ko au départ, {} Ko après", rss_avant.unwrap_or(0), rss_ko().unwrap_or(0));
    Ok(())
}

async fn arret() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal TERM");
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}

async fn service(chemin: PathBuf) -> anyhow::Result<()> {
    let config = Arc::new(Config::lire(&chemin)?);
    std::fs::create_dir_all(config.dossier_automatismes())?;
    let moteur = Moteur::demarrer()?;
    let lm = MoteurLm::demarrer()?;
    let journal = Arc::new(journal::Journal::ouvrir(&config.donnees.dossier.join("home-rules.db"))?);
    let executeur = executeur::Executeur::nouveau(&config)?;
    let (tx, rx) = mpsc::channel(1024);
    programme::brancher(tx.clone());
    programme::brancher_zen(moteur.clone());
    let client = mqtt::demarrer(&config, tx.clone());
    tokio::spawn(musique::suivre(config.socle.musique.clone(), tx.clone()));
    let moteur_api = moteur.clone();
    let runtime = Runtime::new(config.clone(), moteur, lm, journal, executeur, Some(client.clone()))?;
    tokio::spawn(runtime.executer(rx));
    let t = tx.clone();
    tokio::spawn(async move {
        let mut i = tokio::time::interval(Duration::from_secs(1));
        i.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            i.tick().await;
            if t.send(Message::Seconde).await.is_err() {
                break;
            }
        }
    });
    let ecoute = tokio::net::TcpListener::bind(&config.http.ecoute).await?;
    tracing::info!(
        "home-rules {} : API sur {}, {} objet(s) autorisé(s), {} protégé(s)",
        env!("CARGO_PKG_VERSION"),
        config.http.ecoute,
        config.controle.proprietaire.len(),
        config.controle.proteges.len()
    );
    axum::serve(ecoute, api::routeur(
        tx.clone(),
        moteur_api,
        config.http.ui.clone(),
        config.socle.historique.clone(),
        config.socle.collecteur.clone(),
        config.socle.planificateur.clone(),
        config.socle.musique.clone(),
    ).into_make_service_with_connect_info::<std::net::SocketAddr>()).with_graceful_shutdown(arret()).await?;
    // Dernier instantané de l'état des blocs à mémoire des programmes.
    let (reponse, fait) = tokio::sync::oneshot::channel();
    if tx.send(Message::Arret { reponse }).await.is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(2), fait).await;
    }
    let _ = client.try_publish(format!("{}/status", config.mqtt.prefixe), rumqttc::QoS::AtLeastOnce, true, "offline");
    tokio::time::sleep(Duration::from_millis(300)).await;
    tracing::info!("arrêt");
    Ok(())
}
