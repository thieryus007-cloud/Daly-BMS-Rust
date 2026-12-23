//! Vérifie un document réel contre son contrat :
//! `cargo run -p socle --example verifier -- <registre|valeurs|arbitrage|evenement|trace> FICHIER.json`.
//! Sort en erreur (code 1) au premier document hors contrat, en listant les écarts.

use std::process::ExitCode;

use serde::de::DeserializeOwned;
use socle::arbitrage::Arbitrage;
use socle::evenement::Evenement;
use socle::qualite::ReleveValeurs;
use socle::registre::Registre;
use socle::trace::Trace;
use socle::Probleme;

fn lire<T: DeserializeOwned>(texte: &str) -> Result<T, String> {
    serde_json::from_str(texte).map_err(|e| format!("hors contrat : {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [genre, fichier] = args.as_slice() else {
        eprintln!("usage : verifier <registre|valeurs|arbitrage|evenement|trace> FICHIER.json");
        return ExitCode::from(2);
    };
    let texte = match std::fs::read_to_string(fichier) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{fichier} : {e}");
            return ExitCode::from(2);
        }
    };
    let maintenant = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let resultat: Result<(usize, Vec<Probleme>), String> = match genre.as_str() {
        "registre" => lire::<Registre>(&texte).map(|r| (r.points.len(), r.valider())),
        "valeurs" => lire::<ReleveValeurs>(&texte).map(|v| (v.valeurs.len(), v.valider())),
        "arbitrage" => lire::<Arbitrage>(&texte).map(|a| (a.propositions.len(), a.valider())),
        "evenement" => lire::<Evenement>(&texte).map(|e| (1, e.valider())),
        "trace" => lire::<Trace>(&texte).map(|t| (t.evenements.len(), t.valider(maintenant))),
        _ => Err(format!("genre inconnu : {genre}")),
    };
    match resultat {
        Ok((n, p)) if p.is_empty() => {
            println!("{fichier} : conforme ({n} élément(s))");
            ExitCode::SUCCESS
        }
        Ok((n, p)) => {
            println!("{fichier} : {} écart(s) sur {n} élément(s)", p.len());
            for x in p {
                println!("  {x}");
            }
            ExitCode::from(1)
        }
        Err(e) => {
            println!("{fichier} : {e}");
            ExitCode::from(1)
        }
    }
}
