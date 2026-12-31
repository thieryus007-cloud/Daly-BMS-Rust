//! Étapes d'une mise en service, telles que la page les affiche : ce qui est fait, ce qui est en
//! cours, où cela s'est arrêté et quoi faire. Publiées dans `gateway/stats` (`commissioning`).
//! Le code d'appairage et le jeu de données Thread n'y figurent jamais.

use matter_commissioning::driver::{DriverError, Progress};
use matter_commissioning::{CommissioningError, Stage};
use matter_controller::Error;
use serde::Serialize;
use serde_json::{json, Value as Json};

/// Étapes dans l'ordre. « Réglages Thread » et « réseau Thread » n'existent qu'en Bluetooth : par
/// le réseau IP, l'appareil est déjà connecté.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepId {
    Search,
    Dataset,
    Link,
    Identity,
    Access,
    Network,
    Announce,
    Finish,
}

impl StepId {
    const BLE: [Self; 8] = [
        Self::Search,
        Self::Dataset,
        Self::Link,
        Self::Identity,
        Self::Access,
        Self::Network,
        Self::Announce,
        Self::Finish,
    ];
    const IP: [Self; 6] =
        [Self::Search, Self::Link, Self::Identity, Self::Access, Self::Announce, Self::Finish];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Search => "Recherche de l'appareil",
            Self::Dataset => "Lecture des réglages du réseau Thread",
            Self::Link => "Connexion et vérification du code",
            Self::Identity => "Vérification de l'identité de l'appareil",
            Self::Access => "Accès donné au Pi5",
            Self::Network => "Connexion de l'appareil au réseau Thread",
            Self::Announce => "Appareil visible sur le réseau",
            Self::Finish => "Session sécurisée et fin",
        }
    }
}

/// Étape affichée pour une étape de la bibliothèque (`None` : rien à montrer).
fn step_of(p: Progress) -> Option<StepId> {
    let Progress::Stage(stage) = p else { return Some(StepId::Finish) };
    match stage {
        Stage::ReadCommissioningInfo
        | Stage::ArmFailsafe
        | Stage::ConfigRegulatory
        | Stage::SendPaiCertRequest
        | Stage::SendDacCertRequest
        | Stage::SendAttestationRequest
        | Stage::AttestationVerification => Some(StepId::Identity),
        Stage::SendOpCertSigningRequest
        | Stage::ValidateCsr
        | Stage::GenerateNocChain
        | Stage::SendTrustedRootCert
        | Stage::SendNoc => Some(StepId::Access),
        Stage::ReadNetworkCommissioningInfo
        | Stage::NetworkSetup
        | Stage::FailsafeBeforeNetworkEnable
        | Stage::NetworkEnable => Some(StepId::Network),
        Stage::EvictPreviousCaseSessions | Stage::FindOperationalForComplete => Some(StepId::Announce),
        Stage::SendComplete | Stage::Cleanup => Some(StepId::Finish),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
struct Step {
    id: StepId,
    state: State,
    detail: Option<String>,
    from: Option<u64>,
    to: Option<u64>,
}

/// Où une mise en service s'est arrêtée, pourquoi, et quoi faire (le plus utile d'abord).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnosis {
    pub step: StepId,
    pub detail: String,
    pub advice: Vec<String>,
}

/// Mise en service en cours, ou dernière terminée.
#[derive(Clone, Debug)]
pub struct Track {
    ble: bool,
    running: bool,
    attempt: u8,
    since: u64,
    at: u64,
    steps: Vec<Step>,
    /// Fabricant et produit lus dans l'annonce Bluetooth.
    device: Option<(u16, u16)>,
    note: Option<String>,
    advice: Vec<String>,
    /// Message d'origine de la bibliothèque, sans le code d'appairage.
    technical: Option<String>,
    result: Option<Json>,
}

fn pending(ids: &[StepId]) -> Vec<Step> {
    ids.iter().map(|&id| Step { id, state: State::Pending, detail: None, from: None, to: None }).collect()
}

impl Track {
    /// Mise en service qui commence, supposée en Bluetooth jusqu'à la fin de la recherche.
    #[must_use]
    pub fn new(now: u64) -> Self {
        let mut t = Self {
            ble: true,
            running: true,
            attempt: 1,
            since: now,
            at: now,
            steps: pending(&StepId::BLE),
            device: None,
            note: None,
            advice: Vec::new(),
            technical: None,
            result: None,
        };
        t.begin(StepId::Search, now);
        t
    }

    /// Pas d'annonce Bluetooth : les étapes propres au Bluetooth disparaissent.
    pub fn by_ip(&mut self, now: u64) {
        self.ble = false;
        self.steps = pending(&StepId::IP);
        self.begin(StepId::Search, now);
        self.detail(StepId::Search, "pas d'annonce Bluetooth : recherche sur le réseau");
    }

    pub fn found(&mut self, vendor: u16, product: u16) {
        self.device = Some((vendor, product));
        self.detail(StepId::Search, "trouvé en Bluetooth");
    }

    /// Étape en cours, ou celle de l'arrêt ; sinon la première qui reste à faire.
    #[must_use]
    pub fn current(&self) -> StepId {
        let at = |st: State| self.steps.iter().rev().find(|s| s.state == st);
        at(State::Failed)
            .or_else(|| at(State::Running))
            .or_else(|| self.steps.iter().find(|s| s.state == State::Pending))
            .map_or(StepId::Finish, |s| s.id)
    }

    /// Passe à cette étape ; les précédentes sont faites. Jamais de retour en arrière.
    pub fn begin(&mut self, id: StepId, now: u64) {
        self.advance(id, State::Running, now);
    }

    fn advance(&mut self, id: StepId, state: State, now: u64) {
        let Some(i) = self.steps.iter().position(|s| s.id == id) else { return };
        if self.steps[i].state == State::Done || self.steps[i].state == State::Failed {
            return;
        }
        self.at = now;
        for s in &mut self.steps[..i] {
            if s.state != State::Done {
                s.state = State::Done;
                s.from.get_or_insert(now);
                s.to = Some(now);
            }
        }
        let s = &mut self.steps[i];
        s.state = state;
        s.from.get_or_insert(now);
        if state != State::Running {
            s.to = Some(now);
        }
    }

    pub fn detail(&mut self, id: StepId, text: &str) {
        if let Some(s) = self.steps.iter_mut().find(|s| s.id == id) {
            s.detail = Some(text.to_owned());
        }
    }

    /// Avancement signalé par la bibliothèque. Vrai si l'affichage change.
    pub fn progress(&mut self, p: Progress, now: u64) -> bool {
        if !self.running {
            return false;
        }
        let before = self.current();
        if let Some(id) = step_of(p) {
            self.begin(id, now);
        }
        self.current() != before
    }

    /// Arrêt à l'étape du diagnostic.
    pub fn fail(&mut self, d: &Diagnosis, technical: &str, now: u64) {
        self.advance(d.step, State::Failed, now);
        self.detail(d.step, &d.detail);
        self.advice.clone_from(&d.advice);
        self.technical = Some(technical.to_owned());
        self.running = false;
        self.result = None;
    }

    /// Second essai automatique : tout recommence, le premier arrêt reste noté.
    pub fn retry(&mut self, now: u64) {
        let stopped = self.current().label();
        self.note = Some(format!("Premier essai arrêté à « {stopped} » : second essai automatique."));
        self.attempt += 1;
        self.running = true;
        self.advice.clear();
        self.technical = None;
        self.steps = pending(if self.ble { &StepId::BLE } else { &StepId::IP });
        self.begin(StepId::Search, now);
    }

    pub fn note(&mut self, text: &str) {
        self.note = Some(text.to_owned());
    }

    /// Mise en service réussie (`result` : réponse de l'API).
    pub fn succeed(&mut self, result: &Json, now: u64) {
        self.advance(StepId::Finish, State::Done, now);
        self.running = false;
        self.result = Some(result.clone());
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }

    #[must_use]
    pub fn json(&self) -> Json {
        let steps: Vec<Json> = self
            .steps
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "label": s.id.label(),
                    "state": s.state,
                    "detail": s.detail,
                    "from": s.from,
                    "to": s.to,
                })
            })
            .collect();
        let step = self.current();
        let mut j = json!({
            "running": self.running,
            "step": step,
            "attempt": self.attempt,
            "since": self.since,
            "at": self.at,
            "steps": steps,
            "note": self.note,
            "advice": self.advice,
        });
        if self.running {
            j["message"] = json!(step.label());
        } else if let Some(r) = &self.result {
            j["ok"] = json!(true);
            j["message"] = json!(format!("nœud {} mis en service", r["node_id"]));
            for k in ["node_id", "method", "control"] {
                j[k] = r[k].clone();
            }
        } else {
            let detail = self.steps.iter().find(|s| s.id == step).and_then(|s| s.detail.clone());
            j["ok"] = json!(false);
            j["message"] = json!(format!("{} : {}", step.label(), detail.unwrap_or_default()));
            j["technical"] = json!(self.technical);
        }
        j
    }

    /// Conseil de remise à zéro, avec le geste exact quand il est connu.
    fn reset_advice(&self) -> String {
        let how = match self.device {
            // Geste fait avec succès le 31/12/2026 sur ce modèle.
            Some((0x117C, 0x8005)) => {
                "Capteur IKEA TIMMERFLOTTE : appuyer 10 s sur le bouton intérieur, à côté de °C/°F, \
                 jusqu'à la fin du compte à rebours."
            }
            _ => "Le geste dépend de l'appareil : voir sa notice.",
        };
        format!("Remettre l'appareil à zéro, puis relancer avec le même code. {how}")
    }

    /// Cause d'un échec de la bibliothèque, à l'étape où elle s'est arrêtée.
    #[must_use]
    pub fn diagnose(&self, err: &Error) -> Diagnosis {
        let step = self.current();
        let d = |step: StepId, detail: &str, advice: Vec<String>| Diagnosis { step, detail: detail.into(), advice };
        let again = "Relancer une fois.".to_owned();
        let nearer = "Rapprocher l'appareil de la clé Bluetooth du Pi5, puis relancer.".to_owned();
        let battery =
            "Appareil sur pile : retirer la pile 10 s, la remettre, puis relancer aussitôt.".to_owned();
        let share = "Demander un nouveau code de partage dans l'application où se trouve l'appareil : \
                     un code ne sert qu'une fois, pendant quelques minutes."
            .to_owned();
        let awake = "Appareil sur pile : le réveiller pendant l'ajout (ouvrir et fermer la porte, \
                     appuyer sur un bouton, passer devant)."
            .to_owned();
        // Déjà commandé par une autre application : la remise à zéro l'en retirerait aussi.
        let last = if self.ble { self.reset_advice() } else { awake.clone() };

        if let Error::Driver(DriverError::Commissioning(c)) = err {
            match c {
                CommissioningError::CaseEstablishmentFailed if step == StepId::Finish => {
                    return d(step, "visible sur le réseau, mais la session sécurisée n'aboutit pas", vec![again, last]);
                }
                CommissioningError::CaseEstablishmentFailed if self.ble => {
                    return d(
                        StepId::Announce,
                        "connecté à Thread, mais jamais visible sur le réseau en 60 s",
                        vec![
                            last,
                            "Si l'échec se répète après la remise à zéro : regarder l'onglet OTBR (routeurs \
                             Thread) et noter l'heure de l'essai."
                                .into(),
                        ],
                    );
                }
                CommissioningError::CaseEstablishmentFailed => {
                    return d(StepId::Announce, "l'appareil ne répond plus sur le réseau", vec![awake, share]);
                }
                CommissioningError::Attestation(_) => {
                    return d(
                        StepId::Identity,
                        "certificat du fabricant non reconnu",
                        vec!["Le Pi5 n'ajoute que les appareils certifiés Matter.".into()],
                    );
                }
                CommissioningError::DeviceImStatus { stage: Stage::SendNoc, im_status: 9 } => {
                    return d(
                        StepId::Access,
                        "l'appareil est déjà dans cette application",
                        vec!["Le chercher dans la liste ci-dessous ; pour l'ajouter de nouveau, l'en retirer d'abord.".into()],
                    );
                }
                CommissioningError::DeviceImStatus { stage: Stage::SendNoc, im_status: 5 }
                | CommissioningError::DeviceImStatus { stage: Stage::SendTrustedRootCert, im_status: 0x89 } => {
                    return d(
                        StepId::Access,
                        "trop d'applications commandent déjà cet appareil",
                        vec!["Le retirer d'une application qui ne sert plus, puis relancer.".into()],
                    );
                }
                CommissioningError::NetworkFeatureUnsupported { .. } => {
                    return d(
                        StepId::Network,
                        "cet appareil n'utilise pas Thread",
                        vec!["Appareil Wi-Fi : l'ajouter d'abord dans une autre application, puis le partager avec le Pi5.".into()],
                    );
                }
                CommissioningError::NetworkRejected { networking_status, .. } => {
                    return d(
                        StepId::Network,
                        &format!("l'appareil n'a pas pu rejoindre le réseau Thread (code {networking_status})"),
                        vec!["Le rapprocher d'une prise ou d'une lampe Thread allumée, puis relancer.".into(), last],
                    );
                }
                _ => {}
            }
        }
        match step {
            StepId::Search | StepId::Link if !self.ble && matches!(err, Error::Driver(DriverError::Discovery(_))) => d(
                StepId::Search,
                "aucune annonce, ni en Bluetooth ni sur le réseau",
                vec![
                    "Appareil neuf ou remis à zéro : le débrancher puis le rebrancher près du Pi5 (ou retirer \
                     la pile 10 s), et relancer aussitôt : il ne s'annonce que quelques minutes."
                        .into(),
                    "Appareil déjà dans Home Assistant ou dans la Maison d'Apple : y ouvrir le partage et saisir \
                     le code affiché alors, pas celui de l'étiquette."
                        .into(),
                    "Si rien n'y fait, le remettre à zéro (voir sa notice) : il quitte alors toutes les autres \
                     applications."
                        .into(),
                ],
            ),
            StepId::Search | StepId::Link => match err {
                Error::Driver(DriverError::SessionEstablishmentFailed { .. } | DriverError::Crypto(_)) => d(
                    StepId::Link,
                    "l'appareil refuse ce code",
                    vec![
                        if self.ble {
                            "Vérifier que ce code est bien celui de cet appareil (étiquette ou notice).".into()
                        } else {
                            share
                        },
                        "Après plusieurs codes faux, l'appareil se bloque : le débrancher 10 s, puis relancer.".into(),
                    ],
                ),
                Error::Operational(_) if self.ble => {
                    d(StepId::Link, "connexion Bluetooth impossible", vec![nearer, battery, last])
                }
                _ => d(
                    StepId::Link,
                    "l'appareil n'a pas répondu",
                    if self.ble { vec![nearer, battery, last] } else { vec![awake, share] },
                ),
            },
            _ => d(step, "l'appareil a refusé ou n'a pas répondu", vec![again, last]),
        }
    }

    /// Délai dépassé à l'étape en cours.
    #[must_use]
    pub fn timed_out(&self, after_s: u64) -> Diagnosis {
        Diagnosis {
            step: self.current(),
            detail: format!("pas terminé en {after_s} s"),
            advice: vec![
                "Attendre 3 minutes : l'ajout peut encore aboutir seul et l'appareil apparaître dans la liste.".into(),
                "Sinon, relancer.".into(),
            ],
        }
    }

    /// Aucun routeur Thread n'a donné ses réglages.
    #[must_use]
    pub fn no_dataset(&self) -> Diagnosis {
        Diagnosis {
            step: StepId::Dataset,
            detail: "aucun routeur Thread n'a donné ses réglages".into(),
            advice: vec!["Onglet OTBR : au moins un routeur Thread doit être en ligne. Puis relancer.".into()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(t: &Track) -> String {
        t.steps
            .iter()
            .map(|s| match s.state {
                State::Pending => '.',
                State::Running => '>',
                State::Done => 'v',
                State::Failed => 'x',
            })
            .collect()
    }

    fn case_failure() -> Error {
        Error::Driver(DriverError::Commissioning(CommissioningError::CaseEstablishmentFailed))
    }

    /// Bluetooth jusqu'à l'attente de l'annonce sur le réseau.
    fn until_announce() -> Track {
        let mut t = Track::new(100);
        t.found(0x117C, 0x8005);
        t.begin(StepId::Dataset, 101);
        t.begin(StepId::Link, 102);
        for (i, s) in [
            Stage::ReadCommissioningInfo,
            Stage::ArmFailsafe,
            Stage::SendAttestationRequest,
            Stage::SendOpCertSigningRequest,
            Stage::SendNoc,
            Stage::ReadNetworkCommissioningInfo,
            Stage::NetworkEnable,
            Stage::FindOperationalForComplete,
        ]
        .into_iter()
        .enumerate()
        {
            t.progress(Progress::Stage(s), 103 + i as u64);
        }
        t
    }

    #[test]
    fn steps_follow_the_library() {
        let mut t = Track::new(100);
        assert_eq!(states(&t), ">.......");
        t.begin(StepId::Link, 101);
        assert_eq!(states(&t), "vv>.....");
        assert!(t.progress(Progress::Stage(Stage::ReadCommissioningInfo), 102), "code accepté");
        assert!(!t.progress(Progress::Stage(Stage::ArmFailsafe), 102), "même étape affichée");
        assert_eq!(states(&t), "vvv>....");
        let mut t = until_announce();
        assert_eq!(states(&t), "vvvvvv>.");
        assert!(t.progress(Progress::OperationalFound, 120));
        t.succeed(&json!({ "node_id": 35, "method": "ble", "control": true }), 125);
        assert_eq!(states(&t), "vvvvvvvv");
        let j = t.json();
        assert_eq!(j["ok"], json!(true));
        assert_eq!(j["node_id"], json!(35));
        assert_eq!(j["message"], json!("nœud 35 mis en service"));
        assert_eq!(j["steps"][6]["from"], json!(110));
        assert_eq!(j["steps"][6]["to"], json!(120));
        assert!(!t.progress(Progress::Stage(Stage::Cleanup), 126), "terminée : plus rien ne bouge");
    }

    #[test]
    fn never_seen_on_the_network_means_factory_reset() {
        let mut t = until_announce();
        let d = t.diagnose(&case_failure());
        assert_eq!(d.step, StepId::Announce);
        assert!(d.advice[0].starts_with("Remettre l'appareil à zéro"), "{d:?}");
        assert!(d.advice[0].contains("10 s sur le bouton intérieur"), "geste du TIMMERFLOTTE");
        t.fail(&d, "CASE session establishment failed", 170);
        assert_eq!(states(&t), "vvvvvvx.");
        let j = t.json();
        assert_eq!(j["ok"], json!(false));
        assert_eq!(j["steps"][6]["state"], json!("failed"));
        assert_eq!(j["steps"][7]["state"], json!("pending"));
        assert_eq!(j["technical"], json!("CASE session establishment failed"));
        t.retry(175);
        assert_eq!(states(&t), ">.......");
        let j = t.json();
        assert_eq!(j["attempt"], json!(2));
        assert_eq!(j["running"], json!(true));
        assert!(j["note"].as_str().unwrap_or("").contains("Appareil visible sur le réseau"));
        assert_eq!(j["advice"], json!([]));
    }

    #[test]
    fn found_but_no_session_is_another_step() {
        let mut t = until_announce();
        t.progress(Progress::OperationalFound, 120);
        assert_eq!(t.diagnose(&case_failure()).step, StepId::Finish);
    }

    #[test]
    fn shared_devices_are_never_told_to_reset_first() {
        let mut t = Track::new(100);
        t.by_ip(115);
        assert_eq!(t.steps.len(), StepId::IP.len());
        let d = t.diagnose(&Error::Driver(DriverError::Discovery("aucun".into())));
        assert_eq!(d.step, StepId::Search);
        assert!(!d.advice[0].starts_with("Remettre"), "{d:?}");
        assert!(d.advice[1].contains("ouvrir le partage"));
        t.progress(Progress::Stage(Stage::ReadCommissioningInfo), 118);
        t.progress(Progress::Stage(Stage::NetworkSetup), 119);
        assert_eq!(states(&t), "vv>...", "pas d'étape réseau par IP");
        t.progress(Progress::Stage(Stage::FindOperationalForComplete), 120);
        let d = t.diagnose(&case_failure());
        assert_eq!(d.step, StepId::Announce);
        assert!(d.advice.iter().all(|a| !a.contains("à zéro")), "{d:?}");
    }

    #[test]
    fn refusals_name_their_cause() {
        let mut t = Track::new(100);
        t.begin(StepId::Link, 101);
        let wrong = Error::Driver(DriverError::SessionEstablishmentFailed { general_code: 1, protocol_code: 2 });
        let d = t.diagnose(&wrong);
        assert_eq!((d.step, d.detail.as_str()), (StepId::Link, "l'appareil refuse ce code"));
        assert_eq!(t.diagnose(&Error::Operational("ble: x".into())).detail, "connexion Bluetooth impossible");
        for (stage, im_status, want) in [
            (Stage::SendNoc, 9, "l'appareil est déjà dans cette application"),
            (Stage::SendNoc, 5, "trop d'applications commandent déjà cet appareil"),
            (Stage::SendTrustedRootCert, 0x89, "trop d'applications commandent déjà cet appareil"),
        ] {
            let e = Error::Driver(DriverError::Commissioning(CommissioningError::DeviceImStatus { stage, im_status }));
            let d = t.diagnose(&e);
            assert_eq!((d.step, d.detail.as_str()), (StepId::Access, want));
        }
        assert_eq!(t.timed_out(300).step, StepId::Link);
        assert_eq!(t.no_dataset().step, StepId::Dataset);
    }
}
