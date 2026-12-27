//! Lecture des API locales (GET), et quatre écritures permises : brouillons et
//! simulations (plan § 5.7 A) ; jamais une activation ou une configuration. Seule commande
//! possible : l'enceinte, si l'utilisateur l'a permise (`[musique] commandes`).

use std::time::Duration;

use serde_json::Value;

use crate::config;

/// Seules adresses où le serveur MCP écrit : créer un brouillon (toujours en observation)
/// ou simuler. L'activation reste dans les pages, par l'utilisateur.
const ECRITURES: [&str; 4] = ["/api/brouillons", "/api/rejeu", "/api/v1/alerts/rules/drafts", "/api/v1/alerts/rules/simulate"];

pub struct Sources {
    client: reqwest::Client,
    home_rules: String,
    historique: String,
    collecteur: String,
    planificateur: String,
    musique: String,
}

impl Sources {
    pub fn new(c: &config::Sources) -> anyhow::Result<Sources> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(20)).user_agent("santuario-mcp").build()?;
        Ok(Sources {
            client,
            home_rules: c.home_rules.trim_end_matches('/').to_string(),
            historique: c.historique.trim_end_matches('/').to_string(),
            collecteur: c.collecteur.trim_end_matches('/').to_string(),
            planificateur: c.planificateur.trim_end_matches('/').to_string(),
            musique: c.musique.trim_end_matches('/').to_string(),
        })
    }

    async fn lire(&self, service: &str, base: &str, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        let rep = self
            .client
            .get(format!("{base}{chemin}"))
            .query(requete)
            .send()
            .await
            .map_err(|e| format!("{service} ne répond pas ({})", e.without_url()))?;
        let statut = rep.status();
        let corps: Value = rep.json().await.map_err(|e| format!("{service} : réponse illisible ({})", e.without_url()))?;
        if statut.is_success() {
            Ok(corps)
        } else {
            let motif = corps.get("erreur").or_else(|| corps.get("error")).and_then(Value::as_str).unwrap_or("sans motif");
            Err(format!("{service} : {} ({motif})", statut.as_u16()))
        }
    }

    /// Brouillon ou simulation (adresses de `ECRITURES` seulement). Attente : 600 s au plus pour
    /// un rejeu (un programme rejoué sur 14 jours prend environ deux minutes), 120 s sinon.
    async fn envoyer(&self, service: &str, base: &str, chemin: &str, corps: &Value) -> Result<Value, String> {
        if !ECRITURES.contains(&chemin) {
            return Err(format!("écriture refusée : {chemin}"));
        }
        self.poster(service, base, chemin, corps).await
    }

    async fn poster(&self, service: &str, base: &str, chemin: &str, corps: &Value) -> Result<Value, String> {
        let rep = self
            .client
            .post(format!("{base}{chemin}"))
            .timeout(Duration::from_secs(if chemin == "/api/rejeu" { 600 } else { 120 }))
            .header("X-Santuario", "1")
            .json(corps)
            .send()
            .await
            .map_err(|e| format!("{service} ne répond pas ({})", e.without_url()))?;
        let statut = rep.status();
        let corps: Value = rep.json().await.map_err(|e| format!("{service} : réponse illisible ({})", e.without_url()))?;
        if statut.is_success() && corps.get("ok") != Some(&Value::Bool(false)) {
            return Ok(corps);
        }
        let mut motif = corps
            .get("erreur")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| corps.get("errors").and_then(Value::as_array).map(|e| e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ; ")))
            .unwrap_or_else(|| "sans motif".into());
        if let Some(d) = corps.get("details").filter(|d| !d.is_null()) {
            motif.push_str(&format!(" — détails : {d}"));
        }
        Err(format!("{service} : {} ({motif})", statut.as_u16()))
    }

    /// home-rules : brouillon d'automatisme ou rejeu.
    pub async fn home_rules_ecrire(&self, chemin: &str, corps: &Value) -> Result<Value, String> {
        self.envoyer("home-rules", &self.home_rules, chemin, corps).await
    }

    /// daly-bms-server : brouillon de règle d'alerte ou simulation.
    pub async fn historique_ecrire(&self, chemin: &str, corps: &Value) -> Result<Value, String> {
        self.envoyer("daly-bms-server", &self.historique, chemin, corps).await
    }

    /// home-rules (registre, valeurs, export, automatismes, journal, lieux).
    pub async fn home_rules(&self, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        self.lire("home-rules", &self.home_rules, chemin, requete).await
    }

    /// daly-bms-server (PromQL, alertes, état).
    pub async fn historique(&self, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        self.lire("daly-bms-server", &self.historique, chemin, requete).await
    }

    /// santuario-collecteur (événements, traces de décision).
    pub async fn collecteur(&self, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        self.lire("santuario-collecteur", &self.collecteur, chemin, requete).await
    }

    /// santuario-planificateur (prévision, plan énergie en ombre, qualité, comptes rendus).
    pub async fn planificateur(&self, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        self.lire("santuario-planificateur", &self.planificateur, chemin, requete).await
    }

    /// santuario-musique (enceinte, bibliothèque, écoutes) ; `chemin` relatif à `/api/v1/musique/`.
    pub async fn musique(&self, chemin: &str, requete: &[(&str, String)]) -> Result<Value, String> {
        self.lire("santuario-musique", &self.musique, &format!("/api/v1/musique/{chemin}"), requete).await
    }

    /// Commande de l'enceinte : appelée seulement par `commander_musique`.
    pub async fn musique_commander(&self, chemin: &str, corps: &Value) -> Result<Value, String> {
        self.poster("santuario-musique", &self.musique, chemin, corps).await
    }
}
