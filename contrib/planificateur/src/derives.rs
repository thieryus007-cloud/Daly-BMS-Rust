//! Pannes lentes : chaque appareil est comparé à lui-même.
//!
//! Un nombre par jour résume son comportement. Ses dernières valeurs sont comparées à la médiane des jours d'avant ;
//! l'écart compte s'il dépasse le seuil du genre et trois fois ce qui varie d'habitude.

use std::collections::BTreeMap;

use chrono::NaiveDate;

/// Jours de référence exigés, et jours laissés de côté avant les derniers quand il y en a assez : une dérive de deux
/// semaines ne doit pas entrer dans sa propre référence.
const REFERENCE_MIN: usize = 7;
const RETRAIT: i64 = 14;
/// Part du meilleur jour à partir de laquelle un jour est ensoleillé, et jours où chercher ce meilleur jour.
const PART_SOLEIL: f64 = 0.65;
const MEILLEUR_SUR: i64 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genre {
    /// Chaîne solaire, rapportée à ses jumelles du même toit.
    Jumeau,
    /// Champ solaire seul : watts produits par W/m² reçu.
    Champ,
    /// Réfrigérateur ou congélateur : kWh par jour.
    Froid,
    /// Consommation de la maison quand rien ne tourne (W).
    Talon,
    /// Pièce chauffée : degrés tenus au-dessus du dehors.
    Piece,
    /// Cellule de batterie : mV par rapport aux autres du pack.
    Cellule,
    /// Capteur : quarts d'heure mesurés dans la journée.
    Capteur,
}

pub struct Regle {
    /// Derniers jours réunis en une valeur.
    recents: usize,
    /// Écart qui compte vers le bas et vers le haut ; en part de la normale si `relatif`.
    bas: f64,
    haut: f64,
    relatif: bool,
    /// Jours de référence au plus : longs pour ce que la saison ne change pas, courts pour le reste.
    reference: usize,
    /// Sans valeur depuis ce nombre de jours, l'appareil n'est plus jugé.
    silence: i64,
}

const JAMAIS: f64 = f64::INFINITY;

impl Genre {
    pub fn regle(self) -> Regle {
        let r = |recents, bas, haut, relatif, reference, silence| Regle { recents, bas, haut, relatif, reference, silence };
        match self {
            Genre::Jumeau => r(3, 0.08, JAMAIS, true, 200, 30),
            Genre::Champ => r(3, 0.20, JAMAIS, true, 45, 30),
            Genre::Froid => r(3, 0.50, 0.25, true, 60, 3),
            Genre::Talon => r(3, JAMAIS, 0.30, true, 45, 3),
            Genre::Piece => r(3, 1.5, JAMAIS, false, 45, 3),
            Genre::Cellule => r(3, 8.0, 8.0, false, 365, 10),
            Genre::Capteur => r(1, 0.60, JAMAIS, true, 60, 3),
        }
    }

    /// « 0,36 kWh par jour ».
    pub fn valeur(self, x: f64) -> String {
        match self {
            Genre::Jumeau => format!("{:.0} % des chaînes voisines", 100.0 * x),
            Genre::Champ => format!("{x:.2} W par W/m² reçu"),
            Genre::Froid => format!("{x:.2} kWh par jour"),
            Genre::Talon => format!("{x:.0} W la nuit"),
            Genre::Piece => format!("{x:+.1} °C dus au chauffage et à la maison"),
            Genre::Cellule => format!("{x:+.0} mV"),
            Genre::Capteur => format!("{x:.0} relevés par jour"),
        }
        .replace('.', ",")
        .replace('-', "−")
    }

    pub fn nom(self) -> &'static str {
        match self {
            Genre::Jumeau | Genre::Champ => "solaire",
            Genre::Froid => "froid",
            Genre::Talon => "talon",
            Genre::Piece => "chauffage",
            Genre::Cellule => "batterie",
            Genre::Capteur => "capteur",
        }
    }

    /// Ce qui s'écarte, la cause probable, et quoi faire. `ecart` : part de la normale, ou °C et mV.
    pub fn phrases(self, ecart: f64) -> (String, &'static str, &'static str) {
        let pct = format!("{:.0} %", 100.0 * ecart.abs());
        match self {
            Genre::Jumeau => (format!("produit {pct} de moins que d’habitude, par rapport aux chaînes du même toit"), "Panneaux sales, ombre nouvelle, ou un panneau ou connecteur défaillant.", "Regarder les panneaux de cette chaîne, puis leurs connecteurs."),
            Genre::Champ => (format!("produit {pct} de moins que d’habitude pour le même soleil"), "Panneaux sales, ombre nouvelle, ou défaut dans la chaîne.", "Regarder les panneaux, puis l’historique du régulateur."),
            Genre::Froid if ecart > 0.0 => (format!("consomme {pct} de plus que d’habitude"), "Porte mal fermée, joint usé, givre, ou grille arrière encombrée.", "Vérifier la porte et le joint, dégivrer, dégager l’arrière."),
            Genre::Froid => (format!("consomme {pct} de moins que d’habitude"), "Appareil éteint, prise coupée, ou compresseur en panne.", "Vérifier tout de suite qu’il fait encore froid."),
            Genre::Talon => (format!("consomme {pct} de plus que d’habitude quand rien ne tourne"), "Un appareil resté allumé, ou un nouvel appareil en veille.", "Comparer les départs du tableau dans Énergie, la nuit."),
            Genre::Piece => (format!("tient {:.1} °C de moins que d’habitude pour le même chauffage", ecart.abs()).replace('.', ","), "Fenêtre ou porte ouverte, filtre encrassé, ou climatiseur qui faiblit.", "Vérifier les ouvertures, puis nettoyer le filtre de l’unité."),
            Genre::Cellule => (format!("s’est écartée de {:.0} mV des autres", ecart.abs()), "Cellule qui faiblit, ou connexion desserrée.", "Suivre l’écart ; batterie hors tension, resserrer les barres de connexion."),
            Genre::Capteur => ("ne donne presque plus de mesures".into(), "Pile faible, capteur hors de portée ou bloqué.", "Changer la pile, puis le rapprocher."),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Jugement {
    /// Jours de mesures acquis, et exigés.
    Apprend(usize, usize),
    Muet,
    Normal { normal: f64, actuel: f64, ecart: f64 },
    Derive { normal: f64, actuel: f64, ecart: f64, depuis: NaiveDate },
}

fn mediane(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

/// Garde les jours ensoleillés : (énergie du jour, valeur). Par temps couvert, une chaîne saine s'écarte de ses jumelles
/// de 10 à 20 % et un champ de son modèle davantage encore.
pub fn ensoleilles(jours: &BTreeMap<NaiveDate, (f64, f64)>) -> BTreeMap<NaiveDate, f64> {
    let meilleur = |j: NaiveDate| jours.range(j - chrono::Duration::days(MEILLEUR_SUR)..=j).map(|(_, x)| x.0).fold(0.0, f64::max);
    jours.iter().filter(|(j, x)| x.0 > 0.0 && x.0 >= PART_SOLEIL * meilleur(**j)).map(|(j, x)| (*j, x.1)).collect()
}

/// Juge les valeurs de chaque jour ; `hier` : dernier jour complet.
pub fn juger(valeurs: &BTreeMap<NaiveDate, f64>, r: &Regle, hier: NaiveDate) -> Jugement {
    let v: Vec<(NaiveDate, f64)> = valeurs.range(..=hier).map(|(j, x)| (*j, *x)).collect();
    let faut = REFERENCE_MIN + r.recents;
    if v.len() < faut {
        return Jugement::Apprend(v.len(), faut);
    }
    let (avant, recents) = v.split_at(v.len() - r.recents);
    let dernier = recents[recents.len() - 1].0;
    if (hier - dernier).num_days() >= r.silence {
        return Jugement::Muet;
    }
    let loin = avant.iter().take_while(|(j, _)| (recents[0].0 - *j).num_days() > RETRAIT).count();
    let reference = &avant[..if loin >= REFERENCE_MIN { loin } else { avant.len() }];
    let reference = &reference[reference.len().saturating_sub(r.reference)..];
    let normal = mediane(reference.iter().map(|x| x.1).collect());
    let bruit = 1.4826 * mediane(reference.iter().map(|x| (x.1 - normal).abs()).collect());
    let echelle = if r.relatif { normal.abs().max(1e-9) } else { 1.0 };
    let (ecarter, actuel) = (|x: f64| (x - normal) / echelle, mediane(recents.iter().map(|x| x.1).collect()));
    let ecart = ecarter(actuel);
    let seuil = (if ecart < 0.0 { r.bas } else { r.haut }).max(3.0 * bruit / echelle);
    if ecart.abs() < seuil {
        return Jugement::Normal { normal, actuel, ecart };
    }
    // Début : premier des derniers jours, d'affilée, à s'écarter d'au moins la moitié.
    let depuis = v.iter().rev().take_while(|(_, x)| ecarter(*x) * ecart.signum() >= ecart.abs() / 2.0).last().map_or(dernier, |x| x.0);
    Jugement::Derive { normal, actuel, ecart, depuis }
}

/// Jours avant que le disque soit plein à `plein` %, au rythme des derniers jours ; rien s'il ne se remplit pas.
pub fn jours_avant_plein(valeurs: &BTreeMap<NaiveDate, f64>, plein: f64) -> Option<f64> {
    let v: Vec<(f64, f64)> = {
        let fin = *valeurs.keys().next_back()?;
        valeurs.range(fin - chrono::Duration::days(14)..).map(|(j, x)| ((*j - fin).num_days() as f64, *x)).collect()
    };
    if v.len() < 5 {
        return None;
    }
    let n = v.len() as f64;
    let (mx, my) = (v.iter().map(|p| p.0).sum::<f64>() / n, v.iter().map(|p| p.1).sum::<f64>() / n);
    let pente = v.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / v.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    (pente > 0.01).then(|| ((plein - v[v.len() - 1].1) / pente).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jour(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 14).unwrap() + chrono::Duration::days(n)
    }
    fn suite(l: &[f64]) -> BTreeMap<NaiveDate, f64> {
        l.iter().enumerate().map(|(i, x)| (jour(i as i64), *x)).collect()
    }
    /// Chaîne 290 rapportée à ses deux jumelles, tous les jours relevés à batterie non pleine du 9/12/2026 au 2/1/2027 :
    /// jour (depuis le 14/11), énergie moyenne des jumelles (Wh), rapport. Les jours couverts descendent à 0,77.
    const CHAINE: [(i64, f64, f64); 23] = [
        (25, 2267.0, 0.93), (26, 1618.0, 0.83), (27, 2536.0, 0.97), (28, 2428.0, 0.96), (29, 2437.0, 0.96), (30, 2175.0, 0.94),
        (31, 2277.0, 0.97), (32, 870.0, 0.81), (33, 1063.0, 0.80), (34, 460.0, 0.77), (35, 778.0, 0.90), (38, 1253.0, 0.90),
        (39, 2252.0, 0.95), (40, 2091.0, 0.94), (41, 1772.0, 0.98), (42, 1351.0, 1.01), (43, 1315.0, 0.91), (44, 1840.0, 0.95),
        (45, 1675.0, 0.95), (46, 916.0, 0.79), (47, 2437.0, 0.98), (48, 1528.0, 0.89), (49, 1554.0, 0.95),
    ];
    fn chaine(jusqu_a: i64) -> BTreeMap<NaiveDate, (f64, f64)> {
        CHAINE.iter().filter(|x| x.0 <= jusqu_a).map(|x| (jour(x.0), (x.1, x.2))).collect()
    }

    #[test]
    fn jamais_de_fausse_alerte_sur_les_mesures_reelles() {
        let mut juges = 0;
        for n in 25..=49 {
            match juger(&ensoleilles(&chaine(n)), &Genre::Jumeau.regle(), jour(n)) {
                Jugement::Normal { .. } => juges += 1,
                Jugement::Apprend(..) => {}
                autre => panic!("jour {n} : {autre:?}"),
            }
        }
        assert!(juges >= 5, "{juges} jours jugés");
        // Sans le tri des jours ensoleillés, le temps couvert passerait pour une panne.
        let tous: BTreeMap<_, _> = chaine(34).into_iter().map(|(j, x)| (j, x.1)).collect();
        assert!(matches!(juger(&tous, &Genre::Jumeau.regle(), jour(34)), Jugement::Derive { .. }));
    }

    #[test]
    fn panneaux_qui_s_encrassent() {
        // Un demi-point perdu par jour ensoleillé : repéré avant d'avoir perdu quinze points.
        let mut l = ensoleilles(&chaine(49));
        let sains: Vec<f64> = l.values().copied().collect();
        let vu = (1..40).find(|n| {
            l.insert(jour(49 + n), sains[*n as usize % sains.len()] - 0.005 * *n as f64);
            matches!(juger(&l, &Genre::Jumeau.regle(), jour(49 + n)), Jugement::Derive { .. })
        });
        assert!((10..=30).contains(&vu.unwrap()), "{vu:?}");
        // Une chaîne à moitié coupée : repérée en deux jours de soleil, et datée.
        let mut l = ensoleilles(&chaine(49));
        l.extend([(jour(50), 0.5), (jour(51), 0.48)]);
        let Jugement::Derive { depuis, ecart, .. } = juger(&l, &Genre::Jumeau.regle(), jour(51)) else { panic!() };
        assert_eq!(depuis, jour(50));
        assert!(ecart < -0.4);
    }

    #[test]
    fn froid_dans_les_deux_sens() {
        let mut l = vec![0.36, 0.38, 0.37, 0.35, 0.38, 0.35, 0.33, 0.36, 0.37];
        assert!(matches!(juger(&suite(&l), &Genre::Froid.regle(), jour(8)), Jugement::Apprend(9, 10)));
        l.extend([0.5, 0.52, 0.49]);
        assert!(matches!(juger(&suite(&l), &Genre::Froid.regle(), jour(11)), Jugement::Derive { ecart, .. } if ecart > 0.3));
        let n = l.len();
        l[n - 3..].copy_from_slice(&[0.02, 0.0, 0.0]);
        let Jugement::Derive { ecart, .. } = juger(&suite(&l), &Genre::Froid.regle(), jour(11)) else { panic!() };
        assert!(Genre::Froid.phrases(ecart).2.contains("encore froid"));
    }

    #[test]
    fn cellule_et_silence() {
        let v = [-4.1, -4.5, -5.6, -5.6, -5.2, -4.1, -3.9, -4.4, -4.0, -4.2, -14.0, -15.0, -15.5];
        assert!(matches!(juger(&suite(&v), &Genre::Cellule.regle(), jour(12)), Jugement::Derive { depuis, .. } if depuis == jour(10)));
        assert!(matches!(juger(&suite(&v[..10]), &Genre::Cellule.regle(), jour(9)), Jugement::Normal { .. }));
        assert_eq!(juger(&suite(&v), &Genre::Cellule.regle(), jour(22)), Jugement::Muet);
    }

    #[test]
    fn disque() {
        let v = suite(&[39.0, 40.0, 41.0, 42.0, 43.0, 44.0]);
        assert!((jours_avant_plein(&v, 95.0).unwrap() - 51.0).abs() < 1e-6);
        assert_eq!(jours_avant_plein(&suite(&[39.0, 39.0, 38.9, 39.0, 39.0]), 95.0), None);
    }

    #[test]
    fn phrases() {
        assert!(Genre::Piece.phrases(-1.72).0.starts_with("tient 1,7 °C"));
        assert_eq!(Genre::Froid.valeur(0.362), "0,36 kWh par jour");
        assert!(Genre::Jumeau.phrases(-0.123).0.starts_with("produit 12 %"));
        assert!(!["%", "mV"].iter().any(|x| Genre::Capteur.phrases(-1.0).0.contains(x)));
    }
}
