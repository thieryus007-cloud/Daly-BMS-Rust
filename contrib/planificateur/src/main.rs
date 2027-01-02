//! santuario-planificateur : prévision PV et consommation (phase 4) et plan 48 h en ombre
//! (phase 5) du socle de supervision.
//!
//! Toutes les 15 minutes : quarts d'heure réels lus chez daly-bms-server (PromQL), météo
//! d'Open-Meteo (quatre modèles, et le satellite pour le recalage), prévision 48 h, plan, publication retenue sur `santuario/plan/prevision`,
//! `santuario/plan/energie`, `santuario/plan/chauffe-eau` (créneaux de chauffe),
//! `santuario/plan/lave-linge` (fenêtres de départ conseillées) et `santuario/plan/shorai`
//! (préchauffage avant la fin du soleil), ces trois derniers lus par le bloc `Plan` de
//! home-rules. À 21:00 locale, la prévision et le plan du lendemain sont
//! archivés ; à partir de 01:00, la veille est notée (MAE, biais), rejouée (compte rendu
//! d'ombre) et les modèles sont recalés. Le plan suit les seuils de la règle du chauffe-eau,
//! lus sur le document retenu des curseurs de home-rules. Le service ne commande rien.

mod chauffage;
mod coeur;
mod config;
mod derives;
mod et_si;
mod http;
mod jauge;
mod modele;
mod pieces;
mod plan;
mod soleil;
mod sources;
mod stockage;
mod surveillance;
mod usure;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Local;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS};

use crate::coeur::{date_de, fin_de_quart, heure_locale, Coeur};
use crate::http::Partage;
use crate::sources::{Sources, QUART};

const AIDE: &str = "santuario-planificateur --config FICHIER\n\
  --config FICHIER   configuration TOML (obligatoire : position du lieu, séries)\n\
  --version          version";

/// Délai après la fin d'un quart d'heure avant de le lire (relevés arrivés dans redb).
const DECALAGE_S: i64 = 75;

fn arguments() -> Result<PathBuf, String> {
    let mut config = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--config" => config = Some(PathBuf::from(args.next().ok_or("--config sans fichier")?)),
            "--version" => {
                println!("santuario-planificateur {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "-h" | "--help" | "--aide" => {
                println!("{AIDE}");
                std::process::exit(0);
            }
            autre => return Err(format!("argument inconnu : {autre}")),
        }
    }
    config.ok_or_else(|| "--config manquant".into())
}

fn maintenant() -> i64 {
    chrono::Utc::now().timestamp()
}

async fn arret() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Un cycle : collecte, météo, (recalage), prévision, plan, archive, publication.
async fn cycle(partage: &Partage, sources: &Sources, client: &AsyncClient, premier: bool) {
    let t = maintenant();
    let fin = fin_de_quart(t - DECALAGE_S);
    // Lectures sans tenir le verrou.
    let (a_lire, pieces, lat, lon, passe, a_observer, expr_soc, annee) = match partage.lock() {
        Ok(mut c) => (
            c.a_collecter(t),
            c.pieces_a_lire(t),
            c.cfg.lieu.latitude,
            c.cfg.lieu.longitude,
            if premier || c.derniere_meteo_ts.is_none() { 7 } else { 1 },
            c.observe_a_lire(t),
            c.cfg.batterie.soc.clone(),
            c.annee_a_lire(t),
        ),
        Err(_) => return,
    };
    let mut lus = Vec::new();
    let mut erreurs = Vec::new();
    for (id, expr, depuis) in a_lire {
        if depuis >= fin {
            continue;
        }
        match sources.quarts(&expr, depuis + QUART, fin).await {
            Ok(v) => lus.push((id, v)),
            Err(e) => erreurs.push(format!("{id} : {e}")),
        }
    }
    for (id, noeud, heures) in pieces {
        match sources.temperatures(noeud, heures, fin).await {
            Ok(v) => lus.push((id, v)),
            Err(e) => erreurs.push(format!("{id} : {e}")),
        }
    }
    let meteo = sources.meteo(lat, lon, passe, 3).await;
    let observe = match a_observer {
        Some(debut) => Some(sources.rayonnement(lat, lon, debut, chrono::Utc::now().date_naive()).await),
        None => None,
    };
    let soc = sources.instant(&expr_soc).await;
    let annee = match annee {
        Some((debut, fin)) => Some(sources.annee(lat, lon, debut, fin).await),
        None => None,
    };

    let Ok(mut c) = partage.lock() else { return };
    let tz = Local;
    for (id, v) in &lus {
        if let Err(e) = c.stocker_reels(id, v) {
            erreurs.push(format!("{id} : {e}"));
        }
    }
    c.derniere_collecte_ts = Some(t);
    match meteo {
        Ok(m) => {
            if let Err(e) = c.stocker_ciel(&tz, &m, t) {
                erreurs.push(format!("météo : {e}"));
            }
        }
        Err(e) => erreurs.push(format!("Open-Meteo : {e}")),
    }
    match observe {
        Some(Ok(r)) => {
            if let Err(e) = c.stocker_observe(&r) {
                erreurs.push(format!("satellite : {e}"));
            }
        }
        Some(Err(e)) => erreurs.push(format!("satellite : {e}")),
        None => {}
    }
    match annee.map(|a| a.and_then(|m| c.stocker_annee(&m, t))) {
        Some(Err(e)) => erreurs.push(format!("année passée : {e}")),
        Some(Ok(n)) => tracing::info!("année passée : {n} quarts d'heure de météo"),
        None => {}
    }
    for e in erreurs {
        c.erreur(t, e);
    }
    if premier || c.appris.modeles.is_empty() {
        match c.recaler(&tz, t) {
            Ok(()) => tracing::info!(
                "recalage : {} modèle(s) PV, profils sur {} jour(s), chauffe {:?}",
                c.appris.modeles.len(),
                c.appris.talon.as_ref().map_or(0, |p| p.jours),
                c.appris.chauffe
            ),
            Err(e) => c.erreur(t, format!("recalage : {e}")),
        }
    }
    if let Err(e) = c.prevoir(&tz, t) {
        c.erreur(t, e);
        return;
    }
    match soc {
        Ok(Some(s)) => {
            if let Err(e) = c.planifier(&tz, t, s) {
                c.erreur(t, format!("plan : {e}"));
            }
        }
        Ok(None) => c.erreur(t, "plan : SOC absent"),
        Err(e) => c.erreur(t, format!("plan : SOC : {e}")),
    }
    match c.archiver_lendemain(&tz, t) {
        Ok(Some(j)) => tracing::info!("prévision et plan du {j} archivés"),
        Ok(None) => {}
        Err(e) => c.erreur(t, format!("archive : {e}")),
    }
    let messages = [
        ("santuario/plan/prevision", c.message_prevision()),
        ("santuario/plan/energie", c.message_plan()),
        ("santuario/plan/chauffe-eau", c.message_plan_chauffe_eau()),
        ("santuario/plan/lave-linge", c.message_plan_lave_linge()),
        ("santuario/plan/shorai", c.message_plan_shorai()),
    ];
    drop(c);
    for (sujet, m) in messages {
        if let Some(m) = m {
            if let Err(e) = client.try_publish(sujet, QoS::AtLeastOnce, true, m) {
                tracing::warn!("publication {sujet} : {e}");
            }
        }
    }
}

/// Travail de la nuit (une fois par jour à partir de 01:00 locale) : note et ombre d'hier,
/// recalage, rétention.
fn nuit(partage: &Partage) {
    let t = maintenant();
    let tz = Local;
    let Ok(mut c) = partage.lock() else { return };
    let hier = date_de(&tz, t) - chrono::Duration::days(1);
    let cle = hier.format("%Y-%m-%d").to_string();
    match c.noter(&tz, hier) {
        Ok(n) => tracing::info!(
            "note du {cle} : {}",
            n.iter().map(|q| format!("{} MAE {:.0} W biais {:.0} W", q.serie, q.mae_w, q.biais_w)).collect::<Vec<_>>().join(", ")
        ),
        Err(e) => c.erreur(t, format!("note : {e}")),
    }
    match c.ombre(&tz, hier) {
        Ok(Some(o)) => tracing::info!("ombre du {cle} : gain maximal {} €, gain du plan publié {} €", o["gain_maximal_eur"], o["gain_plan_eur"]),
        Ok(None) => tracing::info!("ombre du {cle} : données incomplètes"),
        Err(e) => c.erreur(t, format!("ombre : {e}")),
    }
    if let Err(e) = c.recaler(&tz, t) {
        c.erreur(t, format!("recalage : {e}"));
    }
    match c.purger(&tz, t) {
        Ok(0) => {}
        Ok(n) => tracing::info!("rétention : {n} ligne(s) supprimée(s)"),
        Err(e) => c.erreur(t, format!("rétention : {e}")),
    }
    if let Err(e) = c.stockage.ecrire_etat("nuit", &cle) {
        c.erreur(t, format!("état : {e}"));
    }
}

/// Surveillance d'hier (pannes lentes, usure des batteries) ; recommencée au cycle suivant si une source n'a pas
/// répondu, jusqu'à six heures.
async fn surveiller(partage: &Partage, sources: &Sources) {
    let (tz, t) = (Local, maintenant());
    let (hier, demande) = {
        let Ok(mut c) = partage.lock() else { return };
        let Some(hier) = surveillance::due(&tz, &c, t) else { return };
        match c.surveillance_a_lire(&tz, t) {
            Ok(d) => (hier, d),
            Err(e) => return c.erreur(t, format!("surveillance : {e}")),
        }
    };
    let mut lus = surveillance::lire(&tz, sources, &demande).await;
    let Ok(mut c) = partage.lock() else { return };
    let complet = lus.erreurs.is_empty();
    for e in std::mem::take(&mut lus.erreurs) {
        c.erreur(t, format!("surveillance : {e}"));
    }
    let fait = c.surveiller(&tz, t, lus).and_then(|()| if complet || heure_locale(&tz, t) >= 6 { c.stockage.ecrire_etat("surveillance", &hier) } else { Ok(()) });
    match fait {
        Ok(()) => tracing::info!("surveillance du {hier} faite"),
        Err(e) => c.erreur(t, format!("surveillance : {e}")),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let chemin = match arguments() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}\n{AIDE}");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let config = config::Config::lire(&chemin)?;
    let stockage = stockage::Stockage::ouvrir(&config.stockage.fichier)?;
    let sources = Sources::new(&config.sources)?;
    let ecoute = config.http.ecoute.clone();
    let (client_id, hote, port) = (config.mqtt.client_id.clone(), config.mqtt.hote.clone(), config.mqtt.port);
    let sujet_seuils = config.plan.chauffe_seuils_sujet.clone();
    let partage: Partage = Arc::new(Mutex::new(Coeur::new(config, stockage, maintenant())));

    let ecouteur = tokio::net::TcpListener::bind(&ecoute).await?;
    tracing::info!("API en lecture sur http://{ecoute}");
    let serveur = axum::serve(ecouteur, http::routeur(partage.clone()));
    tokio::spawn(async move {
        if let Err(e) = serveur.await {
            tracing::error!("API : {e}");
        }
    });

    let mut opts = MqttOptions::new(client_id, hote.clone(), port);
    opts.set_keep_alive(Duration::from_secs(30));
    opts.set_max_packet_size(1 << 20, 1 << 20);
    let (client, mut boucle) = AsyncClient::new(opts, 64);
    // La boucle MQTT tourne à part. Seul abonnement : le document retenu des seuils de la règle
    // du chauffe-eau (curseurs de home-rules), repris à chaque connexion.
    let (abonne, recepteur) = (client.clone(), partage.clone());
    tokio::spawn(async move {
        loop {
            match boucle.poll().await {
                Ok(Event::Incoming(Packet::ConnAck(_))) => {
                    tracing::info!("connecté au broker {hote}:{port}");
                    if !sujet_seuils.is_empty() {
                        if let Err(e) = abonne.try_subscribe(sujet_seuils.clone(), QoS::AtLeastOnce) {
                            tracing::warn!("abonnement à {sujet_seuils} : {e}");
                        }
                    }
                }
                Ok(Event::Incoming(Packet::Publish(m))) if m.topic == sujet_seuils => {
                    if let Ok(mut c) = recepteur.lock() {
                        match c.recevoir_seuils(&m.payload, maintenant()) {
                            Ok(()) => {
                                let s = &c.seuils;
                                tracing::info!("seuils du chauffe-eau : SOC {} %, irradiance {} W/m² ({})", s.soc_min_pct, s.irradiance_min_wm2, s.source);
                            }
                            Err(e) => tracing::warn!("seuils du chauffe-eau refusés ({e}) : seuils en service gardés"),
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("MQTT : {e}");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    });

    let fin = arret();
    tokio::pin!(fin);
    let mut premier = true;
    loop {
        cycle(&partage, &sources, &client, premier).await;
        premier = false;
        // Travail de nuit : une fois par jour local, à partir de 01:00.
        let t = maintenant();
        let tz = Local;
        let deja = partage.lock().ok().and_then(|c| c.stockage.etat("nuit").ok().flatten());
        let hier = (date_de(&tz, t) - chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
        if heure_locale(&tz, t) >= 1 && deja.as_deref() != Some(hier.as_str()) {
            nuit(&partage);
        }
        surveiller(&partage, &sources).await;
        // Prochain cycle : DECALAGE_S après la fin du prochain quart d'heure.
        let prochain = fin_de_quart(t) + QUART + DECALAGE_S;
        let attente = Duration::from_secs((prochain - maintenant()).clamp(5, QUART + DECALAGE_S) as u64);
        tokio::select! {
            _ = tokio::time::sleep(attente) => {}
            _ = &mut fin => {
                tracing::info!("arrêt");
                break;
            }
        }
    }
    Ok(())
}
