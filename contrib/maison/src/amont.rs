//! Client HTTP des services actuels, et état de chaque source. Une réponse 4xx dit que la source vit ;
//! une erreur réseau, un délai dépassé ou un 5xx compte comme un échec.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use crate::commandes::{Amont as Service, Requete};
use crate::config::Amonts;
use crate::horloge::maintenant_ms;
use crate::suivi::Origine;
use crate::web::{erreur, Erreur};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Daly = 0,
    HomeRules = 1,
    EnergyManager = 2,
    /// Relais des radars de présence ; facultatif.
    Radars = 3,
}
pub const SOURCES: [Source; 4] = [Source::Daly, Source::HomeRules, Source::EnergyManager, Source::Radars];
const MUETTE_MS: i64 = 45_000;

impl Source {
    pub fn nom(self) -> &'static str {
        ["daly-bms-server", "home-rules", "energy-manager", "santuario-radars"][self as usize]
    }
    /// Route légère, demandée quand aucun relevé n'a interrogé la source depuis 15 s.
    pub fn pouls(self) -> &'static str {
        ["/api/v1/alerts/etat", "/api/sante", "/api/rules-status", "/api/sante"][self as usize]
    }
}

#[derive(Debug, Clone, Default)]
struct Etat {
    echecs: u32,
    echec_depuis: Option<i64>,
    ok_ts: Option<i64>,
    essai_ts: i64,
    latence_ms: Option<u64>,
    detail: String,
    /// Muette, avec la date de sa dernière réponse.
    muette: Option<i64>,
}

impl Etat {
    fn reussir(&mut self, ts: i64, latence: u64) {
        *self = Etat { ok_ts: Some(ts), essai_ts: ts, latence_ms: Some(latence), muette: self.muette, ..Etat::default() };
    }
    fn echouer(&mut self, ts: i64, detail: String) {
        self.echecs += 1;
        self.echec_depuis.get_or_insert(ts);
        (self.essai_ts, self.detail) = (ts, detail);
    }
    /// `Some` si la source vient de se taire (vrai) ou de revenir (faux).
    fn bascule(&mut self, ts: i64) -> Option<bool> {
        let muette = self.echecs >= 2 && self.echec_depuis.is_some_and(|d| ts - d >= MUETTE_MS);
        if muette == self.muette.is_some() || (!muette && self.echecs > 0) {
            return None;
        }
        self.muette = muette.then(|| self.ok_ts.or(self.echec_depuis).unwrap_or(ts));
        Some(muette)
    }
    fn mot(&self) -> &'static str {
        match self {
            e if e.muette.is_some() => "muette",
            e if e.echecs >= 3 => "lente",
            _ => "ok",
        }
    }
}

/// Une écriture qui n'a pas abouti.
pub enum Echec {
    /// Le service a répondu non, ou n'a rien reçu.
    Refus(String),
    /// Parti, sans réponse : on ne sait pas ce que l'appareil a fait.
    Silence(String),
}

pub struct Amont {
    client: reqwest::Client,
    /// Vide : cette source n'est pas installée.
    bases: [String; 4],
    etats: Mutex<[Etat; 4]>,
}

impl Amont {
    pub fn nouveau(c: &Amonts) -> reqwest::Result<Self> {
        let client = reqwest::Client::builder().timeout(Duration::from_millis(c.delai_ms)).pool_idle_timeout(Duration::from_secs(30)).no_proxy().build()?;
        let base = |b: &str| b.trim_end_matches('/').to_string();
        Ok(Self { client, bases: [base(&c.daly), base(&c.home_rules), base(&c.energy_manager), base(&c.radars)], etats: Mutex::default() })
    }

    pub fn installee(&self, s: Source) -> bool {
        !self.bases[s as usize].is_empty()
    }

    pub async fn lire(&self, s: Source, chemin: &str) -> Result<Value, String> {
        if !self.installee(s) {
            return Err("service absent".into());
        }
        let debut = Instant::now();
        let r = async {
            let r = self.client.get(format!("{}{chemin}", self.bases[s as usize])).send().await.map_err(|e| (true, raison(&e)))?;
            let code = r.status();
            if !code.is_success() {
                // 502 et 504 : la source vit, c'est l'appareil derrière elle qui ne répond pas.
                let panne = code.is_server_error() && code != StatusCode::BAD_GATEWAY && code != StatusCode::GATEWAY_TIMEOUT;
                return Err((panne, format!("réponse {code}")));
            }
            r.json::<Value>().await.map_err(|e| (true, raison(&e)))
        };
        let r = r.await;
        let (ts, mut etats) = (maintenant_ms(), self.etats.lock().unwrap());
        match r {
            Ok(v) => {
                etats[s as usize].reussir(ts, debut.elapsed().as_millis() as u64);
                Ok(v)
            }
            Err((panne, detail)) => {
                if panne {
                    etats[s as usize].echouer(ts, detail.clone());
                }
                Err(detail)
            }
        }
    }

    /// Réponse à lire au fil de l'eau : flux d'événements, image. Un échec ne compte pas contre la source.
    pub async fn ouvrir(&self, s: Source, chemin: &str) -> Result<reqwest::Response, String> {
        let r = self.client.get(format!("{}{chemin}", self.bases[s as usize])).timeout(Duration::from_secs(86_400)).send().await.map_err(|e| raison(&e))?;
        if r.status().is_success() { Ok(r) } else { Err(format!("réponse {}", r.status())) }
    }

    /// Envoie une commande avec l'origine de la page : le journal amont dit d'où elle vient.
    pub async fn envoyer(&self, r: &Requete, o: &Origine, delai: Duration) -> Result<(), Echec> {
        let source = match r.amont {
            Service::Daly => Source::Daly,
            Service::HomeRules => Source::HomeRules,
            Service::EnergyManager => Source::EnergyManager,
        };
        let url = format!("{}{}", self.bases[source as usize], r.chemin);
        let mut q = if r.methode == "PUT" { self.client.put(url) } else { self.client.post(url) };
        q = q.timeout(delai).header("x-santuario", "1").header("x-forwarded-for", &o.adresse).json(&r.corps);
        for (nom, valeur) in [("referer", &o.page), ("user-agent", &o.navigateur)] {
            if let Some(v) = valeur {
                q = q.header(nom, v);
            }
        }
        let rep = q.send().await.map_err(|e| if e.is_connect() { Echec::Refus(format!("{} ne répond pas.", source.nom())) } else { Echec::Silence("Pas de réponse".into()) })?;
        let code = rep.status();
        if code.is_success() {
            return Ok(());
        }
        let j = rep.json::<Value>().await.unwrap_or(Value::Null);
        let dit = ["erreur", "error", "message"].iter().find_map(|k| j[k].as_str()).or_else(|| j["errors"][0].as_str()).map_or_else(|| format!("Refusé ({}).", code.as_u16()), |t| t.chars().take(160).collect());
        Err(if code == StatusCode::GATEWAY_TIMEOUT { Echec::Silence(dit) } else { Echec::Refus(dit) })
    }

    /// Demande transmise telle quelle : la réponse de la source revient, et son refus garde son code et sa phrase.
    pub async fn relayer(&self, s: Source, methode: Method, chemin: &str, corps: Option<&Value>, o: &Origine, delai: Duration) -> Result<Value, Erreur> {
        let muet = || erreur(StatusCode::BAD_GATEWAY, format!("{} ne répond pas.", s.nom()));
        if !self.installee(s) {
            return Err(muet());
        }
        let mut q = self.client.request(methode, format!("{}{chemin}", self.bases[s as usize])).timeout(delai).header("x-santuario", "1").header("x-forwarded-for", &o.adresse);
        for (nom, valeur) in [("referer", &o.page), ("user-agent", &o.navigateur)] {
            if let Some(v) = valeur {
                q = q.header(nom, v);
            }
        }
        if let Some(c) = corps {
            q = q.json(c);
        }
        let r = q.send().await.map_err(|_| muet())?;
        let code = r.status();
        let j = r.json::<Value>().await.unwrap_or(Value::Null);
        if code.is_success() {
            return Ok(j);
        }
        Err(erreur(code, j["erreur"].as_str().map_or_else(|| format!("Refusé ({}).", code.as_u16()), |t| t.chars().take(200).collect::<String>())))
    }

    /// Dernier essai de cette source (ms) ; 0 : jamais.
    pub fn essai(&self, s: Source) -> i64 {
        self.etats.lock().unwrap()[s as usize].essai_ts
    }

    pub fn noter_essai(&self, s: Source) {
        self.etats.lock().unwrap()[s as usize].essai_ts = maintenant_ms();
    }

    /// Date de la dernière réponse d'une source muette.
    pub fn muette(&self, s: Source) -> Option<i64> {
        self.etats.lock().unwrap()[s as usize].muette
    }

    /// Sources qui viennent de se taire ou de revenir.
    pub fn bascules(&self) -> Vec<(Source, bool)> {
        let (ts, mut e) = (maintenant_ms(), self.etats.lock().unwrap());
        SOURCES.iter().filter_map(|s| e[*s as usize].bascule(ts).map(|m| (*s, m))).collect()
    }

    /// Pour `/etat` et l'écran Système.
    pub fn resume(&self) -> Value {
        let (ts, e) = (maintenant_ms(), self.etats.lock().unwrap());
        SOURCES
            .iter()
            .filter(|s| self.installee(**s))
            .map(|s| {
                let x = &e[*s as usize];
                json!({"nom": s.nom(), "etat": x.mot(), "age_s": x.ok_ts.map(|t| (ts - t) / 1000), "latence_ms": x.latence_ms, "echecs": x.echecs})
            })
            .collect()
    }
}

/// Cause courte, sans l'adresse demandée.
fn raison(e: &reqwest::Error) -> String {
    let quoi = if e.is_timeout() {
        "délai dépassé"
    } else if e.is_connect() {
        "connexion impossible"
    } else if e.is_decode() {
        "réponse illisible"
    } else {
        "erreur réseau"
    };
    quoi.into()
}

/// Encodage d'une valeur de requête (PromQL, identifiants).
pub fn encoder(x: &str) -> String {
    x.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_source_se_tait_puis_revient() {
        let mut e = Etat::default();
        e.reussir(1_000, 9);
        assert_eq!((e.bascule(200_000), e.mot()), (None, "ok"), "rien demandé : pas muette");
        for t in [201_000, 206_000, 211_000] {
            e.echouer(t, "connexion impossible".into());
        }
        assert_eq!((e.bascule(211_000), e.mot()), (None, "lente"));
        e.echouer(246_000, "connexion impossible".into());
        assert_eq!((e.bascule(246_000), e.muette, e.mot()), (Some(true), Some(1_000), "muette"));
        assert_eq!(e.bascule(250_000), None, "annoncée une seule fois");
        e.reussir(260_000, 9);
        assert_eq!((e.bascule(260_000), e.mot()), (Some(false), "ok"));
    }

    #[test]
    fn encodage() {
        assert_eq!(encoder("a{id=\"6\"}[60s]"), "a%7Bid%3D%226%22%7D%5B60s%5D");
    }
}
