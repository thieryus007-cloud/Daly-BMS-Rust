//! santuario-mcp : serveur MCP en lecture seule du Pi5 (plan socle, phase 2).
//!
//! Il lit home-rules (registre, valeurs qualifiées, export, automatismes, journal, lieux) et
//! daly-bms-server (historique PromQL, alertes) en HTTP local, et santuario-musique. Pas de
//! commande d'appareil (sauf l'enceinte, si `[musique] commandes = true`), pas d'activation, pas de configuration (plan § 5.7 A et C).
//!
//! `--stdio` : un client MCP local (Claude Code par `ssh pi5 santuario-mcp --stdio`).
//! `--http`  : réseau local, `/mcp`, jeton porteur (fichier `[http] jeton_fichier`).

mod config;
mod http;
mod masque;
mod musique;
mod outils;
mod sources;
mod temps;

use std::path::PathBuf;

use rmcp::ServiceExt;

const AIDE: &str = "santuario-mcp (--stdio | --http) [--config FICHIER]\n\
  --stdio            MCP sur l'entrée et la sortie standard\n\
  --http             MCP streamable HTTP sur /mcp, jeton porteur obligatoire\n\
  --config FICHIER   configuration TOML (facultative en mode stdio)\n\
  --version          version";

enum Mode {
    Stdio,
    Http,
}

fn arguments() -> Result<(Mode, Option<PathBuf>), String> {
    let mut mode = None;
    let mut config = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--stdio" => mode = Some(Mode::Stdio),
            "--http" => mode = Some(Mode::Http),
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-mcp {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" | "--aide" => {
                println!("{AIDE}");
                std::process::exit(0);
            }
            autre => return Err(format!("argument inconnu : {autre}")),
        }
    }
    Ok((mode.ok_or("--stdio ou --http requis")?, config))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (mode, chemin) = match arguments() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{AIDE}");
            std::process::exit(2);
        }
    };
    // Journal sur la sortie d'erreur : en mode stdio, la sortie standard porte le protocole.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let config = config::Config::lire(chemin.as_deref())?;
    let outils = outils::Outils::new(sources::Sources::new(&config.sources)?, config.musique.commandes);
    match mode {
        Mode::Stdio => {
            let service = outils.serve(rmcp::transport::stdio()).await?;
            service.waiting().await?;
        }
        Mode::Http => http::servir(&config, outils).await?,
    }
    Ok(())
}
