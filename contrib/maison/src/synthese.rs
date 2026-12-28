//! Calculs purs de l'Accueil : flux, usages, énergie disponible, phrases, conseil.
//! Mêmes fonctions et mêmes cas que docs/dashboards/outils/reference_calculs.py. Instants en secondes Unix.

use serde_json::{json, Value};

use crate::horloge;

pub const QUART: i64 = 900;

pub fn heure(ts: i64) -> String {
    horloge::local(ts * 1000).format("%H:%M").to_string()
}
fn jours_apres(ts: i64, maintenant: i64) -> i64 {
    (horloge::jour(ts * 1000) - horloge::jour(maintenant * 1000)).num_days()
}
pub fn heure_du_jour(ts: i64) -> u32 {
    chrono::Timelike::hour(&horloge::local(ts * 1000))
}
/// « vers 14:30 », « demain vers 09:45 ».
pub fn quand(ts: i64, maintenant: i64) -> String {
    format!("{}vers {}", if jours_apres(ts, maintenant) == 1 { "demain " } else { "" }, heure(ts))
}
/// Entier arrondi comme dans l'interface (0,5 vers le haut).
pub fn entier(x: f64) -> i64 {
    x.round() as i64
}
pub fn virgule(x: f64) -> String {
    format!("{:.1}", (x * 10.0).round() / 10.0).replace('.', ",")
}
pub fn en_lettres(n: usize, feminin: bool) -> String {
    const MOTS: [&str; 11] = ["aucun", "un", "deux", "trois", "quatre", "cinq", "six", "sept", "huit", "neuf", "dix"];
    MOTS.get(n).map_or_else(|| n.to_string(), |m| format!("{m}{}", if feminin && n < 2 { "e" } else { "" }))
}
pub fn capitale(t: &str) -> String {
    let mut c = t.chars();
    c.next().map_or_else(String::new, |p| p.to_uppercase().chain(c).collect())
}

/// Plan d'énergie et prévision, au quart d'heure (`ts` : fin de chaque quart).
#[derive(Default, Clone)]
pub struct Plan {
    pub ts: Vec<i64>,
    pub pv_w: Vec<f64>,
    pub conso_w: Vec<f64>,
    pub ecrete_w: Vec<f64>,
    pub soc_pct: Vec<f64>,
}

impl Plan {
    /// `None` si une série manque ou n'a pas la longueur des instants.
    pub fn lire(p: &Value) -> Option<Self> {
        let serie = |cle: &str| -> Option<Vec<f64>> { p[cle].as_array()?.iter().map(Value::as_f64).collect() };
        let r = Self {
            ts: p["ts"].as_array()?.iter().map(Value::as_i64).collect::<Option<_>>()?,
            pv_w: serie("pv_w")?,
            conso_w: serie("conso_w")?,
            ecrete_w: serie("ecrete_w")?,
            soc_pct: serie("soc_pct")?,
        };
        [r.pv_w.len(), r.conso_w.len(), r.ecrete_w.len(), r.soc_pct.len()].iter().all(|n| *n == r.ts.len()).then_some(r)
    }
}

/// Watts sur chaque liaison ; `batterie` > 0 en charge. Maison 100 % hors réseau : pas d'autre source.
pub fn flux(solaire: f64, maison: f64, batterie: f64) -> Value {
    let sm = solaire.min(maison);
    let sb = batterie.max(0.0).min(solaire - sm);
    let pertes = solaire + (-batterie).max(0.0) - maison - batterie.max(0.0);
    json!({"soleil_maison": entier(sm), "soleil_batterie": entier(sb), "batterie_maison": entier(maison - sm), "pertes": entier(pertes.max(0.0))})
}

/// Ce qui n'est mesuré par aucun usage connu.
pub fn autres(maison: f64, connus: &[Option<f64>]) -> f64 {
    (maison - connus.iter().flatten().sum::<f64>()).max(0.0)
}

/// Mesures du moment : charge de la batterie, soleil, maison, batterie (> 0 en charge).
#[derive(Clone, Copy)]
pub struct Etat {
    pub soc: f64,
    pub solaire: f64,
    pub maison: f64,
    pub batterie: f64,
}

/// Niveau d'énergie disponible et son détail.
pub fn disponible(e: Etat, bridees: f64, plan: &Plan, maintenant: i64) -> (&'static str, String) {
    let fut: Vec<usize> = (0..plan.ts.len()).filter(|i| plan.ts[*i] > maintenant).collect();
    let ecrete = fut.iter().take(12).map(|i| plan.ecrete_w[*i]).sum::<f64>() * 0.25;
    let mini = fut.iter().take(96).map(|i| plan.soc_pct[*i]).fold(f64::NAN, f64::min);
    let mini = if mini.is_nan() { e.soc } else { mini };
    let couvre = e.solaire >= e.maison;
    if bridees >= 1.0 || (couvre && (ecrete >= 500.0 || (e.soc >= 95.0 && e.batterie >= -100.0))) {
        let fin = fut.iter().take_while(|i| plan.pv_w[**i] >= plan.conso_w[**i]).last().map(|i| plan.ts[*i]);
        return ("abondante", fin.map_or("pour le moment".into(), |f| format!("jusqu’à {} environ", heure(f))));
    }
    if e.soc < 40.0 {
        return ("a_economiser", format!("batterie à {} %", entier(e.soc)));
    }
    if mini < 30.0 {
        return ("a_economiser", format!("{} % prévus au plus bas", entier(mini)));
    }
    ("suffisante", if couvre { "le soleil suffit" } else { "sur la batterie" }.into())
}

/// Heure de la batterie pleine, puis plus bas et plus haut prévus : (niveau, instant), sur 24 h.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Reperes {
    pub pleine: Option<i64>,
    pub bas: Option<(f64, i64)>,
    pub haut: Option<(f64, i64)>,
}

pub fn pleine_et_bas(plan: &Plan, soc: f64, maintenant: i64) -> Reperes {
    let fut: Vec<(f64, i64)> = plan.ts.iter().zip(&plan.soc_pct).filter(|(t, _)| **t > maintenant && **t <= maintenant + 86_400).map(|(t, s)| (*s, *t)).collect();
    // Le premier, en cas d'égalité.
    let choisir = |mieux: fn(f64, f64) -> bool| fut.iter().copied().reduce(|a, b| if mieux(b.0, a.0) { b } else { a });
    Reperes { pleine: (soc < 98.0).then(|| fut.iter().find(|x| x.0 >= 99.0).map(|x| x.1)).flatten(), bas: choisir(|b, a| b < a), haut: choisir(|b, a| b > a) }
}

/// kWh attendus jusqu'à minuit ; le quart d'heure en cours compte pour ce qu'il en reste.
pub fn production_restante(ts: &[i64], pv_w: &[f64], maintenant: i64, minuit_suivant: i64) -> f64 {
    ts.iter().zip(pv_w).filter(|(t, _)| **t > maintenant && **t <= minuit_suivant).map(|(t, w)| w * (t - maintenant).min(QUART) as f64).sum::<f64>() / 3_600_000.0
}

pub fn phrase_energie(e: Etat, r: Reperes, maintenant: i64) -> String {
    if e.soc < 30.0 {
        return format!("Batterie à {} % : à économiser jusqu’au retour du soleil.", entier(e.soc));
    }
    if e.batterie > 100.0 {
        if let Some(p) = r.pleine.filter(|p| jours_apres(*p, maintenant) == 0) {
            return format!("La batterie se remplit : pleine vers {}.", heure(p));
        }
        return r.haut.filter(|h| h.0 > e.soc + 1.0).map_or("La batterie se remplit.".into(), |h| format!("La batterie se remplit : {} % attendus {}.", entier(h.0), quand(h.1, maintenant)));
    }
    if e.solaire >= e.maison {
        return if e.soc >= 97.0 { "La batterie est pleine et le soleil couvre la maison." } else { "Le soleil couvre toute la maison." }.into();
    }
    if e.solaire >= 50.0 {
        return format!("Le soleil couvre {} % de la maison.", entier(100.0 * e.solaire / e.maison));
    }
    r.bas.map_or("La maison vit sur la batterie.".into(), |b| format!("La maison vit sur la batterie : au plus bas {} % {}.", entier(b.0), quand(b.1, maintenant)))
}

/// `points` : tout ce qui est à traiter ; `sources` : ceux qui sont des sources muettes.
pub fn titre(critiques: usize, points: usize, sources: usize) -> String {
    let n = |x: usize| capitale(&en_lettres(x, false));
    match (critiques, points, sources) {
        (1, ..) => "Une alarme critique.".into(),
        (c, ..) if c > 1 => format!("{} alarmes critiques.", n(c)),
        (_, 0, _) => "Tout va bien.".into(),
        (_, 1, 1) => "Une source ne répond plus.".into(),
        (_, p, s) if p == s => format!("{} sources ne répondent plus.", n(s)),
        (_, 1, _) => "Un point à regarder.".into(),
        (_, p, _) => format!("{} points à regarder.", n(p)),
    }
}

/// Fenêtre conseillée du plan : `[debut, fin[`.
#[derive(Clone, Copy)]
pub struct Fenetre {
    pub debut: i64,
    pub fin: i64,
    pub solaire_pct: f64,
    pub evite_wh: f64,
}

impl Fenetre {
    /// Fenêtres d'une liste du plan, par heure de début.
    pub fn lire(liste: &Value) -> Vec<Self> {
        let mut l: Vec<_> = liste.as_array().into_iter().flatten()
            .filter_map(|x| Some(Self { debut: x["debut_ts"].as_i64()?, fin: x["fin_ts"].as_i64()?, solaire_pct: x["solaire_pct"].as_f64()?, evite_wh: x["ecretage_evite_wh"].as_f64()? }))
            .collect();
        l.sort_by_key(|f| f.debut);
        l
    }
}

/// Titre, détail et fenêtre du conseil de départ du lave-linge.
pub fn conseil_lave_linge(fenetres: &[Fenetre], puissance: Option<f64>, maintenant: i64) -> Option<(String, String, Fenetre)> {
    let h = heure_du_jour(maintenant);
    if puissance.is_none_or(|p| p >= 10.0) || !(7..22).contains(&h) {
        return None;
    }
    fenetres.iter().find_map(|f| {
        if f.debut <= maintenant && maintenant < f.fin {
            let part = if f.solaire_pct >= 95.0 { "entièrement solaire".into() } else { format!("solaire à {} %", entier(f.solaire_pct)) };
            let perte = if f.evite_wh >= 200.0 { format!(" et éviterait de perdre {} kWh de production", virgule(f.evite_wh / 1000.0)) } else { String::new() };
            return Some(("Lave-linge : partez maintenant".into(), format!("Départ conseillé avant {}. Le cycle serait {part}{perte}.", heure(f.fin)), *f));
        }
        (maintenant < f.debut && f.debut < maintenant + 18 * 3600).then(|| {
            let demain = if jours_apres(f.debut, maintenant) != 0 { "demain " } else { "" };
            (format!("Lave-linge : attendez {demain}{}", heure(f.debut)), format!("Meilleur départ entre {} et {}.", heure(f.debut), heure(f.fin)), *f)
        })
    })
}

/// Grammes d'eau par m³ d'air (formule de Magnus).
pub fn humidite_absolue(t: f64, rh: f64) -> f64 {
    216.7 * (rh / 100.0 * 6.112 * (17.62 * t / (243.12 + t)).exp()) / (273.15 + t)
}

/// « Chambre 1 » dans une phrase : « la chambre 1 ».
pub fn avec_article(nom: &str) -> String {
    let n = nom.chars().next().map_or_else(String::new, |c| c.to_lowercase().chain(nom.chars().skip(1)).collect());
    let mot = n.split(' ').next().unwrap_or("");
    let article = match mot {
        "chambre" | "cuisine" | "cantina" | "terrasse" | "salle" => "la ",
        _ if mot.starts_with(['a', 'e', 'é', 'i', 'o', 'u', 'h']) => "l’",
        _ => "le ",
    };
    format!("{article}{n}")
}

/// Titre et détail du conseil d'aérer, pour la pièce qui y gagne le plus (rang dans `pieces` : nom, °C, %).
pub fn conseil_aerer(pieces: &[(String, f64, f64)], dehors: (f64, f64), maintenant: i64) -> Option<(usize, String, String)> {
    if !(8..20).contains(&heure_du_jour(maintenant)) || dehors.0 < 2.0 {
        return None;
    }
    let ext = humidite_absolue(dehors.0, dehors.1);
    let (i, ecart) = pieces.iter().enumerate().filter(|(_, p)| p.2 >= 70.0).map(|(i, p)| (i, humidite_absolue(p.1, p.2) - ext)).max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (nom, _, rh) = &pieces[i];
    (ecart >= 1.0).then(|| {
        (i, format!("Aérer assécherait {nom}"), format!("{} % d’humidité dedans. L’air du dehors contient {} g d’eau de moins par m³ : ouvrez en grand quelques minutes.", entier(*rh), virgule(ecart)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn t0() -> i64 {
        horloge::minuit(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()) + 13 * 3600
    }
    fn plan() -> Plan {
        let suite = |n: usize, a: f64, b: f64| (0..192).map(|k| if k < n { a } else { b }).collect::<Vec<_>>();
        Plan {
            ts: (0..192).map(|k| t0() + (k + 1) * QUART).collect(),
            pv_w: suite(8, 4000.0, 0.0),
            conso_w: suite(0, 0.0, 700.0),
            ecrete_w: suite(0, 0.0, 0.0),
            soc_pct: (0..192).map(|k| if k < 10 { 90.0 + f64::from(k) } else { 99.0 - f64::from(k - 10) * 0.1 }).collect(),
        }
    }
    const fn etat(soc: f64, solaire: f64, maison: f64, batterie: f64) -> Etat {
        Etat { soc, solaire, maison, batterie }
    }

    #[test]
    fn flux_et_usages() {
        assert_eq!(flux(4820.0, 1240.0, 3380.0), json!({"soleil_maison": 1240, "soleil_batterie": 3380, "batterie_maison": 0, "pertes": 200}));
        assert_eq!(flux(0.0, 700.0, -760.0), json!({"soleil_maison": 0, "soleil_batterie": 0, "batterie_maison": 700, "pertes": 60}));
        assert_eq!(flux(500.0, 700.0, -230.0)["batterie_maison"], 200);
        assert_eq!(flux(3000.0, 700.0, 2400.0)["soleil_batterie"], 2300, "jamais plus que le soleil disponible");
        assert_eq!(autres(1240.0, &[Some(438.0), Some(510.0), Some(92.0), Some(64.0)]), 136.0);
        assert_eq!(autres(500.0, &[None, Some(510.0)]), 0.0);
    }

    #[test]
    fn energie_disponible() {
        let (t, p) = (t0(), plan());
        let e = etat(94.0, 4820.0, 1240.0, 3380.0);
        assert_eq!(disponible(e, 0.0, &p, t).0, "suffisante");
        let perdu = Plan { ecrete_w: (0..192).map(|k| if (6..12).contains(&k) { 1200.0 } else { 0.0 }).collect(), ..p.clone() };
        assert_eq!(disponible(e, 0.0, &perdu, t), ("abondante", "jusqu’à 15:00 environ".into()));
        assert_eq!(disponible(etat(60.0, 0.0, 700.0, -760.0), 1.0, &p, t).0, "abondante", "chargeurs bridés");
        assert_eq!(disponible(etat(35.0, 0.0, 700.0, -760.0), 0.0, &p, t), ("a_economiser", "batterie à 35 %".into()));
        assert_eq!(disponible(etat(60.0, 0.0, 700.0, -760.0), 0.0, &Plan::default(), t).0, "suffisante");
    }

    #[test]
    fn phrases() {
        let (t, p) = (t0(), plan());
        let r = pleine_et_bas(&p, 90.0, t - 1);
        assert_eq!((heure(r.pleine.unwrap()).as_str(), r.haut.unwrap().0), ("15:30", 99.0));
        assert_eq!(phrase_energie(etat(94.0, 4820.0, 1240.0, 3380.0), r, t), "La batterie se remplit : pleine vers 15:30.");
        let sans = Reperes { pleine: None, ..r };
        assert!(phrase_energie(etat(25.0, 0.0, 700.0, -760.0), sans, t).starts_with("Batterie à 25 %"));
        assert_eq!(phrase_energie(etat(99.0, 900.0, 700.0, 20.0), sans, t), "La batterie est pleine et le soleil couvre la maison.");
        assert_eq!(phrase_energie(etat(80.0, 350.0, 700.0, -380.0), sans, t), "Le soleil couvre 50 % de la maison.");
        assert_eq!(phrase_energie(etat(80.0, 0.0, 700.0, -760.0), Reperes { bas: Some((71.6, t + 86_000)), ..sans }, t), "La maison vit sur la batterie : au plus bas 72 % demain vers 12:53.");
        assert_eq!([titre(0, 0, 0), titre(1, 3, 0), titre(0, 2, 1), titre(0, 1, 1), titre(0, 1, 0), titre(2, 2, 0)],
            ["Tout va bien.", "Une alarme critique.", "Deux points à regarder.", "Une source ne répond plus.", "Un point à regarder.", "Deux alarmes critiques."]);
    }

    #[test]
    fn aerer() {
        // Mêmes cas que docs/dashboards/outils/reference_calculs.py.
        let (t, p) = (t0(), |n: &str, c: f64, rh: f64| (n.to_string(), c, rh));
        assert_eq!([(14.8, 70.0), (9.4, 59.0), (20.0, 50.0)].map(|(c, rh)| virgule(humidite_absolue(c, rh))), ["8,8", "5,3", "8,6"]);
        let l = [p("la chambre 2", 14.8, 70.0), p("la chambre 1", 15.6, 78.0)];
        let (i, titre, detail) = conseil_aerer(&l, (9.4, 59.0), t).unwrap();
        assert_eq!((i, titre.as_str()), (1, "Aérer assécherait la chambre 1"));
        assert_eq!(detail, "78 % d’humidité dedans. L’air du dehors contient 5,0 g d’eau de moins par m³ : ouvrez en grand quelques minutes.");
        assert!(conseil_aerer(&l[..1], (14.5, 95.0), t).is_none(), "l'air du dehors est plus humide");
        assert!(conseil_aerer(&[p("la chambre 2", 14.8, 60.0)], (9.4, 59.0), t).is_none(), "pièce sèche");
        assert!(conseil_aerer(&l, (1.9, 59.0), t).is_none() && conseil_aerer(&l, (9.4, 59.0), t + 8 * 3600).is_none() && conseil_aerer(&[], (9.4, 59.0), t).is_none(), "trop froid, trop tard, rien de mesuré");
        assert_eq!(["Chambre 1", "Bain 3", "Entrée", "Séjour 1"].map(avec_article), ["la chambre 1", "le bain 3", "l’entrée", "le séjour 1"]);
    }

    #[test]
    fn production_et_conseil() {
        let t = t0();
        assert_eq!(production_restante(&[t + 300, t + 1200, t + 90_000], &[3600.0, 4000.0, 9000.0], t, t + 39_600), 1.3);
        let f = [Fenetre { debut: t - 3600, fin: t + 3600, solaire_pct: 100.0, evite_wh: 700.0 }];
        assert_eq!(conseil_lave_linge(&f, Some(0.4), t).unwrap().1, "Départ conseillé avant 14:00. Le cycle serait entièrement solaire et éviterait de perdre 0,7 kWh de production.");
        assert!(conseil_lave_linge(&f, Some(400.0), t).is_none() && conseil_lave_linge(&f, Some(0.4), t + 10 * 3600).is_none() && conseil_lave_linge(&f, None, t).is_none());
        let demain = [Fenetre { debut: t + 17 * 3600, fin: t + 21 * 3600, ..f[0] }];
        assert_eq!(conseil_lave_linge(&demain, Some(0.0), t).unwrap().0, "Lave-linge : attendez demain 06:00");
    }
}
