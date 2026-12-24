//! Lecture des API locales (GET seulement).

use std::time::Duration;

use serde_json::Value;

use crate::config;

pub struct Sources {
    client: reqwest::Client,
    home_rules: String,
    historique: String,
    collecteur: String,
    planificateur: String,
}

impl Sources {
    pub fn new(c: &config::Sources) -> anyhow::Result<Sources> {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(20)).build()?;
        Ok(Sources {
            client,
            home_rules: c.home_rules.trim_end_matches('/').to_string(),
            historique: c.historique.trim_end_matches('/').to_string(),
            collecteur: c.collecteur.trim_end_matches('/').to_string(),
            planificateur: c.planificateur.trim_end_matches('/').to_string(),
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
}
