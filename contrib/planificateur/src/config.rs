//! Configuration TOML (`/etc/santuario-planificateur/config.toml`). Les séries sont des
//! expressions PromQL lues chez daly-bms-server ; la position du lieu n'a pas de défaut (le
//! dépôt est public : elle n'est écrite que dans la configuration du Pi5).

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::soleil::Orientation;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub lieu: Lieu,
    #[serde(default)]
    pub sources: Sources,
    #[serde(default)]
    pub mqtt: Mqtt,
    #[serde(default)]
    pub stockage: Stockage,
    #[serde(default)]
    pub http: Http,
    /// Champs PV, un par chargeur (MPPT) ou onduleur PV.
    pub champs: Vec<Champ>,
    pub consommation: Consommation,
    #[serde(default)]
    pub batterie: Batterie,
    #[serde(default)]
    pub plan: Plan,
    #[serde(default)]
    pub valeur: Valeur,
    /// Pièces dont la température est prévue.
    #[serde(default)]
    pub pieces: Vec<Piece>,
    /// Batteries dont la charge réelle est recomptée (`jauge.rs`).
    #[serde(default)]
    pub packs: Vec<Pack>,
    #[serde(default)]
    pub surveillance: Surveillance,
    /// Calcul « et si » (`et_si.rs`) ; absent : pas de panneaux neufs.
    #[serde(default)]
    pub et_si: Option<EtSi>,
}

/// Un pack : ses mesures (PromQL), sa capacité, et la charge où sa tension de repos passe la marche.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub id: String,
    pub nom: String,
    /// Courant (A), positif en charge.
    pub courant: String,
    /// Cellule la plus haute (V).
    pub cellule: String,
    /// Charge affichée par le BMS (%).
    pub affichee: String,
    pub capacite_ah: f64,
    pub marche_pct: f64,
    /// Tension de chaque cellule (V), une série par cellule ; vide : cellules non suivies.
    #[serde(default)]
    pub cellules: String,
    /// Mesures d'usure (`usure.rs`) plus anciennes que l'historique du service.
    #[serde(default)]
    pub mesures: Vec<crate::usure::Mesure>,
}

/// Pannes lentes (`derives.rs`) : appareils suivis en plus des champs, des pièces et des batteries.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surveillance {
    /// Réfrigérateurs et congélateurs, sur leur prise Matter.
    #[serde(default)]
    pub froids: Vec<Froid>,
    /// Disques (taux d'occupation, %) : nom, expression PromQL.
    #[serde(default)]
    pub disques: Vec<Disque>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Froid {
    pub nom: String,
    pub noeud: u32,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disque {
    pub nom: String,
    pub requete: String,
}

/// Pièce suivie par un capteur de température Matter.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// Identifiant de la zone (`etage-3-chambre-1`).
    pub id: String,
    pub nom: String,
    /// Nœud Matter du capteur, lu dans l'historique de daly-bms-server.
    pub noeud: u32,
    /// Climatiseur qui chauffe la pièce (`Shorai-31`) ; absent : pièce non chauffée.
    #[serde(default)]
    pub clim: Option<String>,
    /// Objet de home-rules qui voit la présence (`matter:9`) ; absent : pièce comptée occupée en permanence.
    #[serde(default)]
    pub presence: Option<String>,
    /// Effet du chauffage déjà mesuré sur la pièce (`chauffage.rs`).
    #[serde(default)]
    pub effet: Option<crate::chauffage::Effet>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lieu {
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Sources {
    /// API PromQL de daly-bms-server.
    pub historique: String,
    /// API de home-rules, historique de la présence.
    pub home_rules: String,
    /// API de prévision d'Open-Meteo.
    pub meteo: String,
    /// Modèles météo dont la moyenne fait la prévision ; leur désaccord donne la fourchette du PV.
    pub modeles: Vec<String>,
    /// API d'Open-Meteo du rayonnement vu par satellite, météo du recalage ; vide : sans satellite.
    pub rayonnement: String,
    /// API d'Open-Meteo des prévisions passées, météo de l'année du calcul « et si » ; vide : sans lui.
    pub annee: String,
}

impl Default for Sources {
    fn default() -> Self {
        Self {
            historique: "http://127.0.0.1:8080".into(),
            home_rules: "http://127.0.0.1:8092".into(),
            meteo: "https://api.open-meteo.com/v1/forecast".into(),
            modeles: ["best_match", "meteofrance_arpege_europe", "ecmwf_ifs025", "italia_meteo_arpae_icon_2i"].map(String::from).into(),
            rayonnement: "https://satellite-api.open-meteo.com/v1/archive".into(),
            annee: "https://historical-forecast-api.open-meteo.com/v1/forecast".into(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Mqtt {
    pub hote: String,
    pub port: u16,
    /// Propre au planificateur : jamais `home-rules` ni l'identifiant d'un autre service.
    pub client_id: String,
}

impl Default for Mqtt {
    fn default() -> Self {
        Self { hote: "127.0.0.1".into(), port: 1883, client_id: "santuario-planificateur".into() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Stockage {
    pub fichier: PathBuf,
    /// Durée de conservation des quarts d'heure réels, de la météo et des prévisions.
    pub retention_jours: u32,
}

impl Default for Stockage {
    fn default() -> Self {
        Self { fichier: "/var/lib/santuario-planificateur/planificateur.sqlite".into(), retention_jours: 90 }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Http {
    pub ecoute: String,
}

impl Default for Http {
    fn default() -> Self {
        Self { ecoute: "127.0.0.1:8096".into() }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Champ {
    /// Identifiant de la série (`pv:mppt-273`).
    pub id: String,
    pub nom: String,
    /// Puissance produite (W), PromQL.
    pub requete: String,
    /// Orientation connue ; absente : estimée sur l'historique.
    #[serde(default)]
    pub inclinaison: Option<f64>,
    #[serde(default)]
    pub azimut: Option<f64>,
    /// Puissance maximale du chargeur (W) ; absente : pas d'écrêtage modélisé.
    #[serde(default)]
    pub puissance_max_w: Option<f64>,
    /// Champs du même toit et de même orientation : ils se comparent entre eux (`derives.rs`).
    #[serde(default)]
    pub groupe: Option<String>,
}

impl Champ {
    pub fn orientation(&self) -> Option<Orientation> {
        Some(Orientation { inclinaison: self.inclinaison?, azimut: self.azimut? })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Consommation {
    /// Consommation totale (W) : somme de ces expressions PromQL (sorties des onduleurs…).
    pub totale: Vec<String>,
    /// Charges pilotées, retirées du talon et prévues à part.
    #[serde(default)]
    pub pilotees: Vec<Pilotee>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pilotee {
    /// Identifiant de la série (`conso:chauffe-eau`).
    pub id: String,
    pub nom: String,
    pub requete: String,
    /// Chauffage : le profil est corrigé par les degrés-heures prévus (base 18 °C).
    #[serde(default)]
    pub climat: bool,
}

/// Panneaux neufs du calcul « et si » : même rendement par kWc que le champ `reference`, avec son
/// relief, à l'orientation choisie.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EtSi {
    pub reference: String,
    pub reference_kwc: f64,
    pub inclinaison: f64,
    #[serde(default)]
    pub azimut: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Batterie {
    /// État de charge (%), PromQL.
    pub soc: String,
    pub capacite_kwh: f64,
    /// Réserve de sûreté : le plan ne descend jamais dessous sans le signaler.
    pub reserve_pct: f64,
    /// SOC visé à `heure_soir` (pénalité douce en dessous).
    pub cible_soir_pct: f64,
    pub heure_soir: u32,
    pub charge_max_w: f64,
    pub rendement_charge: f64,
    pub rendement_decharge: f64,
    /// Au-dessus de ce SOC, les chargeurs peuvent être bridés : ces quarts d'heure ne servent
    /// ni au recalage du modèle PV ni à sa note.
    pub soc_bridage_pct: f64,
}

impl Default for Batterie {
    fn default() -> Self {
        Self {
            soc: "venus_shunt_soc_percent".into(),
            capacite_kwh: 66.5,
            reserve_pct: 20.0,
            cible_soir_pct: 70.0,
            heure_soir: 21,
            charge_max_w: 25_000.0,
            rendement_charge: 0.96,
            rendement_decharge: 0.96,
            soc_bridage_pct: 95.0,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Plan {
    /// Charge pilotée différable (identifiant d'une `pilotee`) ; vide : plan sans charge différable.
    pub chauffe_eau: String,
    /// Puissance de chauffe (W) ; 0 : apprise sur l'historique.
    pub chauffe_puissance_w: f64,
    /// Énergie d'une chauffe (kWh) ; 0 : médiane des derniers jours de vraie chauffe.
    pub chauffe_energie_kwh: f64,
    /// Fenêtre de chauffe permise, heures locales [debut, echeance[.
    pub chauffe_debut_h: u32,
    pub chauffe_echeance_h: u32,
    /// Seuils de la règle du chauffe-eau d'energy-manager (SOC minimum en %, irradiance
    /// minimale du site en W/m²) : le plan ne place une chauffe que là où la règle la
    /// permettrait. Valeurs tant que le document de `chauffe_seuils_sujet` n'est pas reçu.
    pub chauffe_soc_min_pct: f64,
    pub chauffe_irradiance_min_wm2: f64,
    /// Décharge de la batterie tolérée pendant une chauffe (W), comme `discharge_block_w` de la
    /// règle : au-delà, elle redescend d'un cran.
    pub chauffe_decharge_max_w: f64,
    /// Document retenu des seuils publié par home-rules (`chauffe-eau-programme`) ; vide : seuils
    /// de la configuration seulement.
    pub chauffe_seuils_sujet: String,
    /// Lave-linge (cycle lancé à la main) : puissance moyenne (W) de chaque quart d'heure du
    /// cycle à partir du départ ; vide : pas de départ conseillé.
    pub lave_linge_profil_w: Vec<f64>,
    /// Départs conseillés à partir de cette heure locale, cycle fini au plus tard à
    /// `lave_linge_fin_h`.
    pub lave_linge_debut_h: u32,
    pub lave_linge_fin_h: u32,
    /// Fenêtre conseillée : départs voisins du meilleur dont le coût ne dépasse pas le sien de
    /// plus de cette marge (€).
    pub lave_linge_marge_eur: f64,
    /// Shorai (préchauffage avant la fin du soleil) : puissance ajoutée par le préchauffage (W)
    /// pendant `shorai_prechauffage_quarts` quarts d'heure ; 0 : pas de plan.
    pub shorai_prechauffage_w: f64,
    pub shorai_prechauffage_quarts: u32,
    /// Préchauffage commencé à partir de cette heure locale, fini au plus tard à `shorai_fin_h`.
    pub shorai_debut_h: u32,
    pub shorai_fin_h: u32,
    /// Préchauffage retenu seulement si le PV en surplus du plan en couvre au moins cette part
    /// (%) et s'il n'ajoute pas plus de `shorai_cout_max_eur` au plan (€) ; le plus tard des
    /// préchauffages retenus de la journée.
    pub shorai_solaire_min_pct: f64,
    pub shorai_cout_max_eur: f64,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            chauffe_eau: String::new(),
            chauffe_puissance_w: 0.0,
            chauffe_energie_kwh: 0.0,
            chauffe_debut_h: 8,
            chauffe_echeance_h: 18,
            chauffe_soc_min_pct: 90.0,
            chauffe_irradiance_min_wm2: 200.0,
            chauffe_decharge_max_w: 50.0,
            chauffe_seuils_sujet: "santuario/em/water_heater/seuils".into(),
            lave_linge_profil_w: Vec::new(),
            lave_linge_debut_h: 8,
            lave_linge_fin_h: 19,
            lave_linge_marge_eur: 0.01,
            shorai_prechauffage_w: 0.0,
            shorai_prechauffage_quarts: 12,
            shorai_debut_h: 10,
            shorai_fin_h: 17,
            shorai_solaire_min_pct: 90.0,
            shorai_cout_max_eur: 0.0,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Valeur {
    /// Valeur de référence du kWh hors réseau (€).
    pub eur_kwh: f64,
    /// Usure de la batterie par kWh traversant (€).
    pub usure_eur_kwh: f64,
}

impl Default for Valeur {
    fn default() -> Self {
        Self { eur_kwh: 0.40, usure_eur_kwh: 0.03 }
    }
}

impl Config {
    pub fn lire(chemin: &Path) -> anyhow::Result<Self> {
        let texte = std::fs::read_to_string(chemin).map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        let c: Self = toml::from_str(&texte).map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        c.valider().map_err(|e| anyhow::anyhow!("{} : {e}", chemin.display()))?;
        Ok(c)
    }

    pub fn valider(&self) -> Result<(), String> {
        let l = &self.lieu;
        if !(-90.0..=90.0).contains(&l.latitude) || !(-180.0..=180.0).contains(&l.longitude) || (l.latitude == 0.0 && l.longitude == 0.0) {
            return Err("[lieu] latitude et longitude à renseigner".into());
        }
        if self.mqtt.client_id.trim().is_empty() || self.mqtt.client_id == "home-rules" {
            return Err("[mqtt] client_id doit être propre au planificateur".into());
        }
        if self.champs.is_empty() {
            return Err("au moins un [[champs]]".into());
        }
        if self.consommation.totale.is_empty() {
            return Err("[consommation] totale vide".into());
        }
        let mut ids: Vec<&str> = self.champs.iter().map(|c| c.id.as_str()).collect();
        ids.extend(self.consommation.pilotees.iter().map(|p| p.id.as_str()));
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != n || ids.iter().any(|i| i.is_empty() || ["pv", "conso", "talon", "soc"].contains(i)) {
            return Err("identifiants de séries vides, réservés ou en double".into());
        }
        let mut zones: Vec<&str> = self.pieces.iter().map(|p| p.id.as_str()).collect();
        zones.sort_unstable();
        zones.dedup();
        if zones.len() != self.pieces.len() || zones.contains(&"") {
            return Err("[[pieces]] identifiants vides ou en double".into());
        }
        for c in &self.champs {
            if c.inclinaison.is_some() != c.azimut.is_some() {
                return Err(format!("champ {} : inclinaison et azimut vont ensemble", c.id));
            }
        }
        let p = &self.plan;
        if !p.chauffe_eau.is_empty() && !self.consommation.pilotees.iter().any(|x| x.id == p.chauffe_eau) {
            return Err(format!("[plan] chauffe_eau « {} » n'est pas une charge pilotée", p.chauffe_eau));
        }
        if p.chauffe_debut_h >= p.chauffe_echeance_h || p.chauffe_echeance_h > 24 {
            return Err("[plan] fenêtre de chauffe invalide".into());
        }
        if !(0.0..=100.0).contains(&p.chauffe_soc_min_pct)
            || !(0.0..=1500.0).contains(&p.chauffe_irradiance_min_wm2)
            || !(p.chauffe_decharge_max_w.is_finite() && p.chauffe_decharge_max_w >= 0.0)
            || p.chauffe_seuils_sujet.contains(['+', '#'])
        {
            return Err("[plan] seuils du chauffe-eau invalides (SOC 0-100 %, irradiance 0-1500 W/m², décharge ≥ 0 W, sujet sans joker)".into());
        }
        if p.lave_linge_profil_w.len() > 16 || p.lave_linge_profil_w.iter().any(|w| !w.is_finite() || *w < 0.0) {
            return Err("[plan] lave_linge_profil_w : 16 quarts d'heure au plus, puissances positives".into());
        }
        let quarts = p.lave_linge_profil_w.len() as u32;
        if !p.lave_linge_profil_w.is_empty()
            && (p.lave_linge_fin_h > 24 || p.lave_linge_debut_h * 4 + quarts > p.lave_linge_fin_h * 4)
        {
            return Err("[plan] fenêtre du lave-linge invalide (le cycle doit y tenir)".into());
        }
        if !p.lave_linge_marge_eur.is_finite() || p.lave_linge_marge_eur < 0.0 {
            return Err("[plan] lave_linge_marge_eur : positive".into());
        }
        if !p.shorai_prechauffage_w.is_finite() || p.shorai_prechauffage_w < 0.0 {
            return Err("[plan] shorai_prechauffage_w : positive".into());
        }
        if p.shorai_prechauffage_w > 0.0
            && (!(1..=32).contains(&p.shorai_prechauffage_quarts)
                || p.shorai_fin_h > 24
                || p.shorai_debut_h * 4 + p.shorai_prechauffage_quarts > p.shorai_fin_h * 4)
        {
            return Err("[plan] préchauffage des Shorai invalide (1 à 32 quarts d'heure, tenant dans la fenêtre)".into());
        }
        if !(0.0..=100.0).contains(&p.shorai_solaire_min_pct) || !p.shorai_cout_max_eur.is_finite() {
            return Err("[plan] shorai_solaire_min_pct (0 à 100) ou shorai_cout_max_eur invalide".into());
        }
        let b = &self.batterie;
        if b.capacite_kwh <= 0.0 || !(0.0..100.0).contains(&b.reserve_pct) || b.heure_soir > 23 {
            return Err("[batterie] capacité, réserve ou heure du soir invalide".into());
        }
        if self.packs.iter().any(|p| p.capacite_ah.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !(30.0..90.0).contains(&p.marche_pct)) {
            return Err("[[packs]] capacité nulle, ou marche hors de 30 à 90 %".into());
        }
        if self.stockage.retention_jours < 30 {
            return Err("[stockage] retention_jours : au moins 30 (recalage sur 14 jours, talon sur 28)".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exemple_valide_hors_lieu() {
        let texte = include_str!("../config.example.toml");
        let c: Config = toml::from_str(texte).unwrap();
        // L'exemple du dépôt n'a pas de position : la validation le refuse.
        assert!(c.valider().unwrap_err().contains("[lieu]"));
        let c: Config = toml::from_str(&texte.replace("latitude = 0.0", "latitude = 45.0")).unwrap();
        c.valider().unwrap();
        assert_eq!((c.champs.len(), c.packs.len()), (5, 3));
        assert_eq!(c.plan.chauffe_eau, "conso:chauffe-eau");
        assert_eq!(c.plan.lave_linge_profil_w.len(), 5);
        assert_eq!((c.plan.shorai_prechauffage_w, c.plan.shorai_prechauffage_quarts), (250.0, 12));
        assert_eq!(c.http.ecoute, "127.0.0.1:8096");
    }

    #[test]
    fn refus() {
        let base = include_str!("../config.example.toml").replace("latitude = 0.0", "latitude = 45.0");
        assert!(toml::from_str::<Config>(&format!("{base}\ninconnu = 1\n")).is_err());
        let c: Config = toml::from_str(&base.replace("client_id = \"santuario-planificateur\"", "client_id = \"home-rules\"")).unwrap();
        assert!(c.valider().is_err());
        let c: Config = toml::from_str(&base.replace("chauffe_eau = \"conso:chauffe-eau\"", "chauffe_eau = \"autre\"")).unwrap();
        assert!(c.valider().is_err());
        let c: Config = toml::from_str(&base.replace("lave_linge_fin_h = 19", "lave_linge_fin_h = 9")).unwrap();
        assert!(c.valider().unwrap_err().contains("lave-linge"), "5 quarts d'heure ne tiennent pas de 8:00 à 9:00");
        let c: Config = toml::from_str(&base.replace("lave_linge_marge_eur = 0.01", "lave_linge_marge_eur = -1.0")).unwrap();
        assert!(c.valider().is_err());
        let c: Config = toml::from_str(&base.replace("shorai_fin_h = 17", "shorai_fin_h = 12")).unwrap();
        assert!(c.valider().unwrap_err().contains("Shorai"), "3 h ne tiennent pas de 10:00 à 12:00");
        let c: Config = toml::from_str(&base.replace("shorai_solaire_min_pct = 90.0", "shorai_solaire_min_pct = 120.0")).unwrap();
        assert!(c.valider().is_err());
    }
}
