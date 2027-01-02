//! Travail quotidien de la surveillance : un nombre par jour et par appareil (`derives.rs`), usure des batteries
//! (`usure.rs`), et ce que l'application en montre.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::coeur::{arrondi, bornes_jour, date_de, date_locale, heure_locale, Coeur};
use crate::config::{Champ, Disque, Pack};
use crate::derives::{ensoleilles, juger, jours_avant_plein, Genre, Jugement};
use crate::modele::mediane;
use crate::sources::{Sources, QUART};
use crate::usure::{self, Mesure};
use crate::{chauffage, jauge, pieces};

/// Jours relus à chaque passage, pour ce qui vient d'ailleurs et pour ce qui vient de la base.
const JOURS_LUS: i64 = 13;
const JOURS_BASE: i64 = 88;
/// Un jour compte s'il est mesuré presque en entier.
const QUARTS_MIN: usize = 88;
const HEURES_CELLULE: usize = 6;
/// Palier haut, où la tension d'une cellule se compare aux autres (V). Plus bas, la cellule de moindre capacité plonge la
/// première : −18 mV un jour de décharge profonde, −3 mV d'habitude.
const PALIER_V: std::ops::RangeInclusive<f64> = 3.315..=3.345;
/// Sous cette énergie, un jour ne dit rien d'un champ (Wh).
const CHAMP_MIN_WH: f64 = 800.0;
/// Climatiseurs arrêtés sous cette puissance moyenne (W).
const CHAUFFE_MIN_W: f64 = 200.0;
/// Disque à surveiller : plein à ce taux (%), dans moins de ce nombre de jours.
const PLEIN_PCT: f64 = 95.0;
const PLEIN_JOURS: f64 = 45.0;

/// Ce qu'il faut lire, sans tenir le verrou.
pub struct Demande {
    froids: Vec<(String, u32)>,
    capteurs: Vec<(String, u32)>,
    cellules: Vec<(String, String, Vec<NaiveDate>)>,
    disques: Vec<Disque>,
    presences: Vec<(String, String)>,
    hier: NaiveDate,
}

/// Ce qui a été lu : valeurs de chaque jour, heures occupées des pièces, et erreurs.
#[derive(Default)]
pub struct Lus {
    pub jours: Vec<(String, Jours)>,
    pub presences: BTreeMap<String, ([bool; 24], usize)>,
    pub erreurs: Vec<String>,
}

/// Ce que l'on sait d'une pièce chauffée : effet du chauffage, heures occupées et nombre de jours qui les donnent.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Chauffee {
    pub effet: Option<chauffage::Effet>,
    pub presence: Option<([bool; 24], usize)>,
}

type Jours = BTreeMap<NaiveDate, f64>;

fn cle_cellule(pack: &str, n: &str) -> String {
    format!("cellule:{pack}:{n}")
}

/// kWh de chaque jour complet, d'une puissance qui n'est écrite que lorsqu'elle change.
fn energie<Tz: TimeZone>(tz: &Tz, releves: &[(i64, f64)], hier: NaiveDate) -> Jours {
    let (Some(premier), Some(dernier)) = (releves.first(), releves.last()) else { return Jours::new() };
    let (premier, dernier) = (date_de(tz, premier.0) + Duration::days(1), date_de(tz, dernier.0));
    let mut v = Jours::new();
    for p in releves.windows(2) {
        let mut a = p[0].0;
        // Un intervalle à cheval sur minuit se partage entre les deux jours.
        while a < p[1].0 {
            let j = date_de(tz, a);
            let b = p[1].0.min(bornes_jour(tz, j).1);
            *v.entry(j).or_default() += p[0].1 * (b - a) as f64 / 3.6e6;
            a = b;
        }
    }
    v.retain(|j, _| *j >= premier && *j <= hier && *j <= dernier);
    v
}

/// Écart de chaque cellule à la médiane de la batterie, un jour (mV) ; `series` : numéro et tension par heure.
fn ecarts(series: &[(String, Vec<(i64, f64)>)]) -> BTreeMap<String, f64> {
    let mut heures: BTreeMap<i64, Vec<(usize, f64)>> = BTreeMap::new();
    for (i, (_, points)) in series.iter().enumerate() {
        for (ts, v) in points.iter().filter(|p| p.1 < jauge::ABERRANTE_V) {
            heures.entry(*ts).or_default().push((i, *v));
        }
    }
    let mut par_cellule = vec![Vec::new(); series.len()];
    for l in heures.values().filter(|l| l.len() == series.len()) {
        let mut v: Vec<f64> = l.iter().map(|x| x.1).collect();
        let Some(m) = mediane(&mut v).filter(|m| PALIER_V.contains(m)) else { continue };
        l.iter().for_each(|(i, x)| par_cellule[*i].push(1000.0 * (x - m)));
    }
    series.iter().zip(par_cellule).filter(|(_, v)| v.len() >= HEURES_CELLULE).filter_map(|(s, mut v)| Some((s.0.clone(), mediane(&mut v)?))).collect()
}

/// Lit ce que la base du service n'a pas.
pub async fn lire<Tz: TimeZone>(tz: &Tz, sources: &Sources, d: &Demande) -> Lus {
    let (mut lus, mut erreurs) = (Vec::new(), Vec::new());
    let heures = (JOURS_LUS + 1) * 24;
    for (id, noeud) in &d.froids {
        match sources.releves(*noeud, "power_w", heures).await {
            Ok(r) => lus.push((id.clone(), energie(tz, &r, d.hier))),
            Err(e) => erreurs.push(format!("{id} : {e}")),
        }
    }
    for (id, noeud) in &d.capteurs {
        match sources.releves(*noeud, "temperature_c", heures).await {
            Ok(r) => {
                let mut jours = Jours::new();
                // Un jour sans aucun relevé compte pour zéro, sauf avant le premier.
                let mut j = r.first().map_or(d.hier + Duration::days(1), |x| date_de(tz, x.0) + Duration::days(1));
                while j <= d.hier {
                    jours.insert(j, 0.0);
                    j += Duration::days(1);
                }
                r.iter().for_each(|x| if let Some(n) = jours.get_mut(&date_de(tz, x.0)) { *n += 1.0 });
                lus.push((id.clone(), jours));
            }
            Err(e) => erreurs.push(format!("{id} : {e}")),
        }
    }
    for (pack, requete, jours) in &d.cellules {
        let mut v: BTreeMap<String, Jours> = BTreeMap::new();
        for j in jours {
            let (debut, fin) = bornes_jour(tz, *j);
            match sources.series(&format!("avg_over_time({requete}[1h])"), debut + 3600, fin, 3600).await {
                Ok(s) => {
                    let s: Vec<_> = s.into_iter().filter_map(|(m, p)| Some((m["cell"].as_str()?.to_string(), p))).collect();
                    ecarts(&s).into_iter().for_each(|(n, x)| { v.entry(n).or_default().insert(*j, x); });
                }
                Err(e) => erreurs.push(format!("cellules de {pack}, {j} : {e}")),
            }
        }
        lus.extend(v.into_iter().map(|(n, x)| (cle_cellule(pack, &n), x)));
    }
    for x in &d.disques {
        let debut = bornes_jour(tz, d.hier - Duration::days(JOURS_LUS)).0;
        match sources.series(&format!("avg_over_time({}[1h])", x.requete), debut, bornes_jour(tz, d.hier).1 - 1, 3600).await {
            // Dernière heure de chaque jour.
            Ok(mut s) => lus.push((format!("disque:{}", x.nom), s.pop().map(|s| s.1.into_iter().map(|(t, v)| (date_de(tz, t), v)).collect()).unwrap_or_default())),
            Err(e) => erreurs.push(format!("disque {} : {e}", x.nom)),
        }
    }
    let (debut, fin) = (bornes_jour(tz, d.hier - Duration::days(JOURS_LUS)).0, bornes_jour(tz, d.hier).1);
    let mut presences = BTreeMap::new();
    for (piece, objet) in &d.presences {
        match sources.presence(objet, debut, fin).await {
            Ok(r) => presences.extend(chauffage::presence(tz, &r, fin).map(|x| (piece.clone(), x))),
            Err(e) => erreurs.push(format!("présence, {piece} : {e}")),
        }
    }
    Lus { jours: lus, presences, erreurs }
}

impl Coeur {
    pub fn surveillance_a_lire<Tz: TimeZone>(&self, tz: &Tz, maintenant: i64) -> anyhow::Result<Demande> {
        let hier = date_de(tz, maintenant) - Duration::days(1);
        let mut cellules = Vec::new();
        for p in self.cfg.packs.iter().filter(|p| !p.cellules.is_empty()) {
            let connus = self.stockage.jours(&cle_cellule(&p.id, "1"))?;
            let jours = (0..JOURS_LUS).rev().map(|n| hier - Duration::days(n)).filter(|j| !connus.contains_key(j)).collect();
            cellules.push((p.id.clone(), p.cellules.clone(), jours));
        }
        Ok(Demande {
            froids: self.cfg.surveillance.froids.iter().map(|f| (format!("froid:{}", f.noeud), f.noeud)).collect(),
            capteurs: self.cfg.pieces.iter().map(|p| (format!("capteur:{}", p.noeud), p.noeud)).collect(),
            cellules,
            disques: self.cfg.surveillance.disques.clone(),
            presences: self.cfg.pieces.iter().filter(|p| p.clim.is_some()).filter_map(|p| Some((p.id.clone(), p.presence.clone()?))).collect(),
            hier,
        })
    }

    /// Champs comparés entre eux : ceux du même toit.
    fn jumeaux<'a>(&'a self, c: &'a Champ) -> impl Iterator<Item = &'a Champ> {
        self.cfg.champs.iter().filter(move |x| x.id != c.id && x.groupe.is_some() && x.groupe == c.groupe)
    }

    /// Range ce qui a été lu, calcule ce qui vient de la base, et mesure l'usure.
    pub fn surveiller<Tz: TimeZone>(&mut self, tz: &Tz, maintenant: i64, lus: Lus) -> anyhow::Result<()> {
        let hier = date_de(tz, maintenant) - Duration::days(1);
        let fin = bornes_jour(tz, hier).1;
        let debut = fin - JOURS_BASE * 86_400;
        let mut jours = lus.jours;
        let par_jour = |v: BTreeMap<i64, f64>| {
            let mut j: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
            v.into_iter().for_each(|(ts, x)| j.entry(date_locale(tz, ts)).or_default().push(x));
            j
        };
        // Champs solaires, à batterie non pleine.
        let soc = self.stockage.reels("soc", debut, fin)?;
        let libre: BTreeSet<i64> = soc.iter().filter(|x| *x.1 < self.cfg.batterie.soc_bridage_pct).map(|x| *x.0).collect();
        let meteo = self.stockage.meteo_observee(debut, fin)?;
        let (lat, lon) = (self.cfg.lieu.latitude, self.cfg.lieu.longitude);
        for c in &self.cfg.champs {
            let reel = self.stockage.reels(&c.id, debut, fin)?;
            let voisins = self.jumeaux(c).map(|x| self.stockage.reels(&x.id, debut, fin)).collect::<Result<Vec<_>, _>>()?;
            let modele = self.appris.modeles.iter().find(|m| m.id == c.id);
            // Énergie du champ et de sa référence, sur les mêmes quarts d'heure.
            let mut sommes: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
            for (ts, w) in reel.iter().filter(|x| libre.contains(x.0)) {
                let r = if voisins.is_empty() {
                    modele.zip(meteo.get(ts)).map(|(m, x)| m.recu(x, lat, lon))
                } else {
                    voisins.iter().map(|v| v.get(ts).copied()).sum::<Option<f64>>().map(|s| s / voisins.len() as f64)
                };
                if let Some(r) = r {
                    let s = sommes.entry(date_locale(tz, *ts)).or_default();
                    *s = (s.0 + w * 0.25, s.1 + r * 0.25);
                }
            }
            let utiles = sommes.into_iter().filter(|(_, (w, r))| if voisins.is_empty() { *w } else { *r } >= CHAMP_MIN_WH);
            jours.push((c.id.clone(), ensoleilles(&utiles.map(|(j, (w, r))| (j, (r, w / r))).collect())));
        }
        // Consommation de la nuit, quand rien ne tourne.
        let nuit = self.talon(debut, fin)?.into_iter().filter(|(ts, _)| (1..5).contains(&heure_locale(tz, ts - QUART))).collect();
        jours.push(("talon".into(), par_jour(nuit).into_iter().filter(|x| x.1.len() >= 12).filter_map(|(j, mut v)| Some((j, mediane(&mut v)?))).collect()));
        // Pièces chauffées, les jours où le chauffage tourne.
        let chauffes: BTreeSet<NaiveDate> = match self.cfg.consommation.pilotees.iter().find(|p| p.climat) {
            Some(p) => par_jour(self.stockage.reels(&p.id, debut, fin)?).into_iter().filter(|(_, v)| v.len() >= QUARTS_MIN && v.iter().sum::<f64>() / v.len() as f64 > CHAUFFE_MIN_W).map(|x| x.0).collect(),
            None => BTreeSet::new(),
        };
        for p in self.cfg.pieces.iter().filter(|p| p.clim.is_some()) {
            let Some(m) = self.appris.pieces.iter().find(|m| m.id == p.id) else { continue };
            let v = par_jour(pieces::tenue(m, &self.stockage.reels(&p.id, debut, fin)?, &meteo));
            jours.push((format!("piece:{}", p.id), v.into_iter().filter(|(j, v)| v.len() >= QUARTS_MIN && chauffes.contains(j)).map(|(j, v)| (j, v.iter().sum::<f64>() / v.len() as f64)).collect()));
        }
        // Effet du chauffage : la mesure la plus sûre, entre celle de la configuration et celle des derniers mois.
        let puissance = match self.cfg.consommation.pilotees.iter().find(|p| p.climat) {
            Some(p) => self.stockage.reels(&p.id, debut, fin)?,
            None => BTreeMap::new(),
        };
        let mut chauffees = BTreeMap::new();
        for p in self.cfg.pieces.iter().filter(|p| p.clim.is_some()) {
            let effet = [p.effet, chauffage::mesurer(&self.stockage.reels(&p.id, debut, fin)?, &meteo, &puissance)].into_iter().flatten().min_by(|a, b| a.marge.total_cmp(&b.marge));
            chauffees.insert(p.id.clone(), Chauffee { effet, presence: lus.presences.get(&p.id).copied() });
        }
        self.stockage.ecrire_etat("chauffees", &serde_json::to_string(&chauffees)?)?;
        for (cle, v) in &jours {
            self.stockage.ecrire_jours(cle, v)?;
        }
        // Usure : mesures connues, et celles que l'historique permet.
        let packs: Vec<Pack> = self.cfg.packs.clone();
        for p in &packs {
            let (a, v) = (self.stockage.reels(&format!("{}:a", p.id), debut, fin)?, self.stockage.reels(&format!("{}:v", p.id), debut, fin)?);
            let neuves = usure::mesurer(p, &a, &v, |ts| date_locale(tz, ts));
            let toutes = usure::joindre(&self.mesures_usure(p)?, neuves);
            self.stockage.ecrire_etat(&format!("usure:{}", p.id), &serde_json::to_string(&toutes)?)?;
        }
        // Ce que l'application montre, prêt à lire.
        let mut batteries = serde_json::Map::new();
        for p in &packs {
            batteries.insert(p.id.clone(), json!({"usure": self.json_usure(p)?, "faible": self.faible(p)?.map(|(n, x)| json!({"cellule": n, "ecart_mv": arrondi(x)}))}));
        }
        let derives = self.json_derives(tz, hier)?;
        self.stockage.ecrire_etat("usure", &Value::Object(batteries).to_string())?;
        self.stockage.ecrire_etat("derives", &json!({"ts": maintenant, "appareils": derives}).to_string())?;
        Ok(())
    }

    /// Résultat du dernier passage (`usure`, `derives`) ; `null` avant le premier.
    pub fn json_surveillance(&self, cle: &str) -> anyhow::Result<Value> {
        Ok(self.stockage.etat(cle)?.and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_default())
    }

    fn mesures_usure(&self, p: &Pack) -> anyhow::Result<Vec<Mesure>> {
        let gardees = self.stockage.etat(&format!("usure:{}", p.id))?.and_then(|x| serde_json::from_str(&x).ok()).unwrap_or_default();
        Ok(usure::joindre(&p.mesures, gardees))
    }

    /// Usure d'une batterie, et sa cellule la plus faible.
    fn json_usure(&self, p: &Pack) -> anyhow::Result<Value> {
        let mesures = self.mesures_usure(p)?;
        let Some(u) = usure::bilan(&mesures, p.capacite_ah) else { return Ok(Value::Null) };
        Ok(json!({
            "depuis": u.reference.0, "mesures": mesures.len(), "derniere": mesures.last().map(|m| m.jour),
            "comparable_des": u.perte.is_none().then(|| u.reference.0 + Duration::days(usure::ECART_MIN)),
            "perte_pct": u.perte.map(|x| arrondi(x.0)), "marge_pct": u.perte.map(|x| arrondi(x.1)),
            "pas_avant": u.pas_avant, "vers": u.vers,
        }))
    }

    /// Cellule la plus basse d'une batterie, sur ses dix derniers jours mesurés : numéro, écart (mV).
    fn faible(&self, p: &Pack) -> anyhow::Result<Option<(u32, f64)>> {
        let mut basses = Vec::new();
        for n in 1..=16 {
            let v = self.stockage.jours(&cle_cellule(&p.id, &n.to_string()))?;
            basses.extend(mediane(&mut v.values().rev().take(10).copied().collect::<Vec<_>>()).map(|m| (n, m)));
        }
        Ok(basses.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)))
    }

    /// Chaque appareil suivi, son état et, s'il s'écarte, sa cause probable et quoi faire.
    pub fn json_derives<Tz: TimeZone>(&self, tz: &Tz, hier: NaiveDate) -> anyhow::Result<Vec<Value>> {
        let mut suivis: Vec<(String, Genre, String)> = Vec::new();
        for c in &self.cfg.champs {
            suivis.push((c.id.clone(), if self.jumeaux(c).next().is_some() { Genre::Jumeau } else { Genre::Champ }, c.nom.clone()));
        }
        suivis.extend(self.cfg.surveillance.froids.iter().map(|f| (format!("froid:{}", f.noeud), Genre::Froid, f.nom.clone())));
        suivis.push(("talon".into(), Genre::Talon, "Maison, la nuit".into()));
        suivis.extend(self.cfg.pieces.iter().filter(|p| p.clim.is_some()).map(|p| (format!("piece:{}", p.id), Genre::Piece, p.nom.clone())));
        suivis.extend(self.cfg.pieces.iter().map(|p| (format!("capteur:{}", p.noeud), Genre::Capteur, format!("Capteur de {}", p.nom))));
        let mut l = Vec::new();
        for (id, genre, nom) in suivis {
            l.push(decrire(&id, genre, &nom, &juger(&self.stockage.jours(&id)?, &genre.regle(), hier), tz));
        }
        // Une ligne par batterie : la cellule qui dérive, sinon la plus basse.
        for p in self.cfg.packs.iter().filter(|p| !p.cellules.is_empty()) {
            let id = format!("cellules:{}", p.id);
            let juges: Vec<(u32, Jugement)> = (1..=16).map(|n| Ok((n, juger(&self.stockage.jours(&cle_cellule(&p.id, &n.to_string()))?, &Genre::Cellule.regle(), hier)))).collect::<anyhow::Result<_>>()?;
            let pire = juges.iter().filter_map(|(n, j)| if let Jugement::Derive { ecart, .. } = j { Some((n, j, ecart.abs())) } else { None }).max_by(|a, b| a.2.total_cmp(&b.2));
            l.push(match pire {
                Some((n, j, _)) => decrire(&id, Genre::Cellule, &format!("{}, cellule {n}", p.nom), j, tz),
                None => {
                    let mut v = decrire(&id, Genre::Cellule, &format!("{}, cellule la plus basse", p.nom), &juges[0].1, tz);
                    if let Some((n, x)) = self.faible(p)?.filter(|_| v["etat"] == "normal") {
                        (v["mesure"], v["habitude"]) = (json!(format!("n° {n}, {}", Genre::Cellule.valeur(x))), Value::Null);
                    }
                    v
                }
            });
        }
        for d in &self.cfg.surveillance.disques {
            let mut v = self.stockage.jours(&format!("disque:{}", d.nom))?;
            v.retain(|j, _| *j <= hier);
            let Some(x) = v.values().next_back() else { continue };
            let reste = jours_avant_plein(&v, PLEIN_PCT).filter(|j| *j < PLEIN_JOURS);
            l.push(json!({
                "id": format!("disque:{}", d.nom), "genre": "disque", "nom": d.nom, "etat": if reste.is_some() { "derive" } else { "normal" }, "mesure": format!("{x:.0} % occupé"),
                "constat": reste.map(|j| format!("sera plein dans {j:.0} jours à ce rythme")),
                "cause": reste.map(|_| "Journaux, sauvegardes ou compilations qui s’accumulent."), "action": reste.map(|_| "Regarder l’occupation dans Système, puis effacer les anciennes sauvegardes."),
            }));
        }
        Ok(l)
    }
}

fn decrire<Tz: TimeZone>(id: &str, genre: Genre, nom: &str, j: &Jugement, tz: &Tz) -> Value {
    let mut v = json!({"id": id, "genre": genre.nom(), "nom": nom});
    let (etat, chiffres) = match j {
        Jugement::Apprend(n, faut) => {
            (v["jours"], v["faut"]) = (json!(n), json!(faut));
            ("apprend", None)
        }
        Jugement::Muet => ("muet", None),
        Jugement::Normal { normal, actuel, .. } => ("normal", Some((normal, actuel))),
        Jugement::Derive { normal, actuel, ecart, depuis } => {
            let (constat, cause, action) = genre.phrases(*ecart);
            (v["constat"], v["cause"], v["action"], v["depuis_ts"]) = (json!(constat), json!(cause), json!(action), json!(bornes_jour(tz, *depuis).0));
            ("derive", Some((normal, actuel)))
        }
    };
    v["etat"] = json!(etat);
    if let Some((normal, actuel)) = chiffres {
        (v["mesure"], v["habitude"]) = (json!(genre.valeur(*actuel)), json!(genre.valeur(*normal)));
    }
    v
}

/// Jour à surveiller (hier), à partir d'une heure du matin, s'il ne l'a pas encore été.
pub fn due<Tz: TimeZone>(tz: &Tz, c: &Coeur, maintenant: i64) -> Option<String> {
    let hier = (date_de(tz, maintenant) - Duration::days(1)).to_string();
    (heure_locale(tz, maintenant) >= 1 && c.stockage.etat("surveillance").ok().flatten().as_deref() != Some(&hier)).then_some(hier)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn energie_de_chaque_jour() {
        let (tz, j0) = (chrono::Utc, 1_798_000_000 / 86_400 * 86_400);
        // 15 W en continu, écrits toutes les dix heures : 0,36 kWh par jour plein.
        let r: Vec<(i64, f64)> = (0..12).map(|k| (j0 + 3600 + k * 36_000, 15.0)).collect();
        let v = energie(&tz, &r, date_de(&tz, j0 + 3 * 86_400));
        assert_eq!(v.len(), 3, "le premier jour, entamé, ne compte pas : {v:?}");
        assert!(v.values().all(|x| (x - 0.36).abs() < 1e-9), "{v:?}");
    }

    #[test]
    fn ecart_des_cellules_sur_le_palier() {
        let serie = |n: &str, v: f64| (n.to_string(), (0..24).map(|h| (h * 3600, if h < 20 { v } else { v + 0.15 })).collect());
        let e = ecarts(&[serie("1", 3.320), serie("2", 3.321), serie("3", 3.316)]);
        assert!((e["3"] + 4.0).abs() < 1e-6 && e["1"].abs() < 1e-6, "{e:?}");
        assert!(ecarts(&[serie("1", 3.27), serie("2", 3.25)]).is_empty(), "sous le palier, rien à comparer");
    }

    /// Rejeu sur une copie de la base du site et sur son historique : chaque jour passé est jugé avec ce qui était connu
    /// ce jour-là, puis des pannes sont simulées. N'écrit que dans la copie.
    /// `PLANIF_CONFIG=… PLANIF_BASE=copie.sqlite cargo test --release -- --ignored rejeu_surveillance --nocapture`
    #[tokio::test]
    #[ignore]
    async fn rejeu_surveillance() {
        let chemin = |v: &str| std::path::PathBuf::from(std::env::var(v).unwrap());
        let (tz, t) = (chrono::Local, chrono::Utc::now().timestamp());
        let mut c = Coeur::new(crate::config::Config::lire(&chemin("PLANIF_CONFIG")).unwrap(), crate::stockage::Stockage::ouvrir(&chemin("PLANIF_BASE")).unwrap(), t);
        let sources = Sources::new(&c.cfg.sources).unwrap();
        let d = c.surveillance_a_lire(&tz, t).unwrap();
        let (debut, hier) = (std::time::Instant::now(), d.hier);
        let lus = lire(&tz, &sources, &d).await;
        println!("lecture {:?}, erreurs {:?}, présences {:?}", debut.elapsed(), lus.erreurs, lus.presences);
        let debut = std::time::Instant::now();
        c.surveiller(&tz, t, lus).unwrap();
        println!("calcul {:?}", debut.elapsed());
        if let Err(e) = c.recaler(&tz, t).and_then(|()| c.prevoir(&tz, t)).and_then(|()| c.planifier(&tz, t, 60.0)) {
            println!("plan : {e}");
        }
        println!("chauffage {}", c.json_chauffage(&tz, t).unwrap());
        for p in &c.cfg.packs {
            println!("{} : usure {}, faible {}", p.id, c.json_usure(p).unwrap(), c.json_surveillance("usure").unwrap()[&p.id]["faible"]);
        }
        let mut cles: Vec<String> = c.cfg.champs.iter().map(|x| x.id.clone()).chain(["talon".into(), "disque:Disque interne du Pi5".into()]).collect();
        cles.extend(c.cfg.surveillance.froids.iter().map(|f| format!("froid:{}", f.noeud)));
        cles.extend(c.cfg.pieces.iter().flat_map(|p| [format!("piece:{}", p.id), format!("capteur:{}", p.noeud)]));
        for k in &cles {
            println!("{k} : {}", c.stockage.jours(k).unwrap().iter().map(|(j, x)| format!("{}={x:.2}", j.format("%d/%m"))).collect::<Vec<_>>().join(" "));
        }
        // Jours plus anciens, tirés de l'ancienne base : série, jour, valeur.
        if let Ok(f) = std::env::var("PLANIF_JOURS") {
            let mut v: BTreeMap<String, Jours> = BTreeMap::new();
            for l in std::fs::read_to_string(f).unwrap().lines() {
                let x: Vec<&str> = l.split('\t').collect();
                v.entry(x[0].into()).or_default().insert(x[1].parse().unwrap(), x[2].parse().unwrap());
            }
            for (k, x) in &v {
                let neufs = c.stockage.jours(k).unwrap();
                c.stockage.ecrire_jours(k, &x.iter().filter(|(j, _)| !neufs.contains_key(j)).map(|(j, x)| (*j, *x)).collect()).unwrap();
            }
        }
        let (mut juges, mut alertes) = (0, 0);
        for n in (0..250).rev() {
            for x in c.json_derives(&tz, hier - Duration::days(n)).unwrap() {
                juges += usize::from(x["etat"] == "normal" || x["etat"] == "derive");
                if x["etat"] == "derive" {
                    alertes += 1;
                    println!("ALERTE {} : {x}", hier - Duration::days(n));
                }
            }
        }
        println!("{juges} jugements, {alertes} alerte(s)");
        for x in c.json_derives(&tz, hier).unwrap() {
            println!("  {x}");
        }
    }
}
