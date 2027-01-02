//! Exécution des commandes validées : API locale de `matter-gateway` pour Matter, de
//! `daly-bms-server` pour les départs du tableau, bot Telegram pour les notifications.

use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::config::Config;

#[derive(Clone)]
pub struct Executeur {
    http: reqwest::Client,
    passerelle: String,
    musique: String,
    daly: String,
    energy_manager: String,
    telegram: Option<SecretTelegram>,
}

/// Fichier secret (root seulement) : `jeton = "…"`, `conversation = "…"`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretTelegram {
    jeton: String,
    conversation: String,
}

impl Executeur {
    pub fn nouveau(config: &Config) -> anyhow::Result<Self> {
        let telegram = match &config.telegram {
            Some(t) => {
                let texte = std::fs::read_to_string(&t.fichier_secret)
                    .with_context(|| format!("lecture de {}", t.fichier_secret.display()))?;
                Some(toml::from_str(&texte).context("secret Telegram")?)
            }
            None => None,
        };
        Ok(Self {
            http: reqwest::Client::builder().timeout(Duration::from_secs(8)).build()?,
            passerelle: config.matter.passerelle.trim_end_matches('/').to_string(),
            musique: config.socle.musique.trim_end_matches('/').to_string(),
            energy_manager: config.socle.energy_manager.trim_end_matches('/').to_string(),
            daly: config.socle.historique.trim_end_matches('/').to_string(),
            telegram,
        })
    }

    pub fn telegram_configure(&self) -> bool {
        self.telegram.is_some()
    }

    /// Corps de la commande pour `POST /api/nodes/<id>/command` de la passerelle.
    pub fn corps_matter(action: &str, valeur: &Value) -> Result<Value, String> {
        Ok(match action {
            "on" | "off" | "toggle" => json!({ "action": action }),
            "brightness" | "color_temp" => json!({ "action": action, "value": valeur }),
            "color" => json!({
                "action": "color",
                "hue": valeur.get("teinte").or_else(|| valeur.get("hue")).cloned().unwrap_or(Value::Null),
                "saturation": valeur.get("saturation").cloned().unwrap_or(Value::Null),
            }),
            _ => return Err(format!("action « {action} » inconnue")),
        })
    }

    /// Corps de `POST /api/v1/em/water_heater/manuel` : `action` = le mode, en clair ou en code ;
    /// `valeur` = la durée en heures (un quart d'heure à 24 h), inutile pour le retour à la logique.
    pub fn corps_chauffe_eau(action: &str, valeur: &Value) -> Result<Value, String> {
        let mode = match action.trim().to_lowercase().as_str() {
            "turbo" => "TURBO",
            "heat_pump" | "pompe à chaleur" => "HEAT_PUMP",
            "vacation" | "arrêt" => "VACATION",
            "auto" => return Ok(json!({ "mode": "AUTO", "par": "Logic-Mesh" })),
            _ => return Err(format!("chauffe-eau : mode « {action} » inconnu (Turbo, Pompe à chaleur, Arrêt ou Auto)")),
        };
        match valeur.as_f64() {
            Some(h) if (0.25..=24.0).contains(&h) => Ok(json!({ "mode": mode, "duree_min": (h * 60.0).round(), "par": "Logic-Mesh" })),
            _ => Err("chauffe-eau : durée en heures attendue (0,25 à 24)".into()),
        }
    }

    /// Chemins de daly-bms-server pour un départ : le disjoncteur, ou les voies du Shelly
    /// (`valeur` : 1 ou 2 ; absente : les deux).
    pub fn chemins_depart(objet: &str, valeur: &Value) -> Result<Vec<String>, String> {
        let numero = |id: &str| id.parse::<u8>().map_err(|_| format!("{objet} : numéro de départ illisible"));
        if let Some(id) = objet.strip_prefix("tasmota:") {
            return Ok(vec![format!("/api/v1/tasmota/{}/control", numero(id)?)]);
        }
        let id = numero(objet.strip_prefix("shelly:").unwrap_or(""))?;
        let voies: &[u8] = match valeur {
            Value::Null => &[0, 1],
            v if v.as_f64() == Some(1.0) => &[0],
            v if v.as_f64() == Some(2.0) => &[1],
            v => return Err(format!("{objet} : voie {v} inconnue (1 ou 2)")),
        };
        Ok(voies.iter().map(|v| format!("/api/v1/shelly/{id}/channel/{v}/control")).collect())
    }

    pub async fn commander(&self, objet: &str, action: &str, valeur: &Value) -> Result<(), String> {
        if objet.starts_with(crate::musique::FAMILLE) {
            let mut corps = valeur.as_object().cloned().unwrap_or_default();
            corps.insert("action".into(), json!(action));
            let url = format!("{}/api/v1/musique/ordre", self.musique);
            let r = self.http.post(url).header("X-Santuario", "1").json(&corps).send().await.map_err(|e| format!("musique : {e}"))?;
            return verifier_reponse("musique", r).await;
        }
        if crate::objets::est_clim(objet) {
            // La règle est suspendue jusqu'au prochain créneau AVANT l'arrêt, sinon elle l'annule.
            let unite = objet.trim_start_matches("toshiba:");
            for (chemin, corps) in [
                (format!("/api/v1/toshiba/rules/{unite}/suspend"), json!({"mode": "next_slot"})),
                (format!("/api/v1/toshiba/{unite}/command"), json!({"power": false})),
            ] {
                let r = self.http.post(format!("{}{chemin}", self.daly)).json(&corps).send().await.map_err(|e| format!("daly-bms-server : {e}"))?;
                verifier_reponse("daly-bms-server", r).await?;
            }
            return Ok(());
        }
        if crate::objets::est_chauffe_eau(objet) {
            let url = format!("{}/api/v1/em/water_heater/manuel", self.energy_manager);
            let corps = Self::corps_chauffe_eau(action, valeur)?;
            let r = self.http.post(url).json(&corps).send().await.map_err(|e| format!("energy-manager : {e}"))?;
            return verifier_reponse("energy-manager", r).await;
        }
        if crate::objets::est_depart(objet) {
            for chemin in Self::chemins_depart(objet, valeur)? {
                let url = format!("{}{chemin}", self.daly);
                let r = self.http.post(url).json(&json!({ "state": action })).send().await.map_err(|e| format!("daly-bms-server : {e}"))?;
                verifier_reponse("daly-bms-server", r).await?;
            }
            return Ok(());
        }
        let node = objet.strip_prefix("matter:").ok_or_else(|| format!("{objet} : pas un appareil Matter"))?;
        let corps = Self::corps_matter(action, valeur)?;
        let url = format!("{}/api/nodes/{node}/command", self.passerelle);
        let r = self.http.post(url).json(&corps).send().await.map_err(|e| format!("passerelle : {e}"))?;
        verifier_reponse("passerelle", r).await
    }

    pub async fn notifier(&self, message: &str) -> Result<(), String> {
        let t = self.telegram.as_ref().ok_or("Telegram non configuré")?;
        let url = format!("https://api.telegram.org/bot{}/sendMessage", t.jeton);
        let r = self
            .http
            .post(url)
            .json(&json!({ "chat_id": t.conversation, "text": message }))
            .send()
            .await
            // Le jeton est dans l'URL : ne jamais afficher l'erreur brute de reqwest.
            .map_err(|e| format!("Telegram injoignable ({})", if e.is_timeout() { "délai" } else { "réseau" }))?;
        if r.status().is_success() {
            Ok(())
        } else {
            Err(format!("Telegram : {}", r.status()))
        }
    }
}

async fn verifier_reponse(qui: &str, r: reqwest::Response) -> Result<(), String> {
    let statut = r.status();
    if statut.is_success() {
        return Ok(());
    }
    let texte = r.text().await.unwrap_or_default();
    Err(format!("{qui} : {statut} {}", texte.chars().take(300).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corps() {
        assert_eq!(Executeur::corps_matter("on", &Value::Null).unwrap(), json!({"action": "on"}));
        assert_eq!(
            Executeur::corps_matter("brightness", &json!(47)).unwrap(),
            json!({"action": "brightness", "value": 47})
        );
        assert_eq!(
            Executeur::corps_matter("color", &json!({"teinte": 120, "saturation": 80})).unwrap(),
            json!({"action": "color", "hue": 120, "saturation": 80})
        );
        assert!(Executeur::corps_matter("ouvrir", &Value::Null).is_err());
    }

    #[test]
    fn mode_manuel_du_chauffe_eau() {
        let c = |a: &str, v: Value| Executeur::corps_chauffe_eau(a, &v);
        assert_eq!(c("Turbo", json!(2)).unwrap(), json!({"mode": "TURBO", "duree_min": 120.0, "par": "Logic-Mesh"}));
        assert_eq!(c("Pompe à chaleur", json!(1.5)).unwrap()["duree_min"], json!(90.0));
        assert_eq!(c("Arrêt", json!(12)).unwrap()["mode"], "VACATION");
        assert_eq!(c("Auto", Value::Null).unwrap(), json!({"mode": "AUTO", "par": "Logic-Mesh"}));
        for (a, v) in [("off", json!(1)), ("", json!(1)), ("Turbo", Value::Null), ("Turbo", json!(0)), ("Turbo", json!(25))] {
            assert!(c(a, v).is_err(), "{a}");
        }
    }

    #[test]
    fn departs_du_tableau() {
        let c = |o: &str, v: Value| Executeur::chemins_depart(o, &v);
        assert_eq!(c("tasmota:10", Value::Null).unwrap(), ["/api/v1/tasmota/10/control"]);
        assert_eq!(c("shelly:1", json!(2)).unwrap(), ["/api/v1/shelly/1/channel/1/control"]);
        assert_eq!(c("shelly:1", Value::Null).unwrap(), ["/api/v1/shelly/1/channel/0/control", "/api/v1/shelly/1/channel/1/control"]);
        for (o, v) in [("shelly:1", json!(3)), ("shelly:1", json!("1")), ("tasmota:../x", Value::Null), ("matter:2", Value::Null)] {
            assert!(c(o, v).is_err(), "{o}");
        }
    }
}
