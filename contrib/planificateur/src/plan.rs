//! Plan 48 h en ombre (phase 5) : programmation dynamique à rebours au pas de 15 min sur
//! l'état de charge (pas de 0,5 %) et le nombre de quarts d'heure de chauffe déjà faits dans
//! la journée. Une seule décision par quart d'heure : chauffe-eau en marche ou non, et en
//! marche seulement là où la règle d'energy-manager le laisserait faire (SOC et irradiance à
//! ses seuils, PV qui couvre la chauffe) : un jour peut rester sans chauffe. Le plan
//! n'envoie aucune commande ; le même simulateur rejoue un jour passé. Une charge lancée à
//! la main (lave-linge) n'entre pas dans l'optimisation : chaque départ possible est rejoué
//! sur le plan obtenu, et le moins cher donne la fenêtre de départ conseillée. Le préchauffage
//! des Shorai est rejoué de même : le plus tard des préchauffages couverts par le PV en surplus
//! et sans coût pour le plan.

use serde::{Deserialize, Serialize};

/// Coût d'un kWh tiré sous la réserve de sûreté (€) : le plan l'évite à tout prix.
const PENALITE_RESERVE: f64 = 5.0;
/// Coût d'un kWh de consommation non servie, batterie vide (€).
const PENALITE_NON_SERVI: f64 = 10.0;
/// Coût d'un quart d'heure de chauffe manquant à l'échéance, en multiple de sa valeur.
const PENALITE_CHAUFFE: f64 = 2.0;
/// Coût d'un démarrage du chauffe-eau (€) : entre des placements de coût voisin, le plan garde
/// une chauffe d'un seul tenant (une pompe à chaleur supporte mal les relances). Interne à
/// l'optimisation : il n'entre pas dans les coûts rejoués.
const DEMARRAGE_EUR: f64 = 0.10;
const PAS_SOC: f64 = 0.5;
const NB_SOC: usize = 201;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Parametres {
    pub capacite_wh: f64,
    pub reserve_pct: f64,
    pub cible_soir_pct: f64,
    pub charge_max_w: f64,
    pub rendement_charge: f64,
    pub rendement_decharge: f64,
    pub eur_kwh: f64,
    pub usure_eur_kwh: f64,
    /// Puissance du chauffe-eau (W) ; 0 : pas de charge différable.
    pub chauffe_w: f64,
    /// Quarts d'heure de chauffe à faire par jour.
    pub chauffe_quarts: usize,
}

/// Un quart d'heure du plan (fin du quart : `ts`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pas {
    pub ts: i64,
    pub pv_w: f64,
    /// Consommation non différable (talon et autres charges pilotées).
    pub conso_w: f64,
    /// Chauffe permise sur ce quart d'heure (fenêtre de la journée, irradiance du site au seuil
    /// de la règle).
    pub chauffe_permise: bool,
    /// Règle du chauffe-eau d'energy-manager en vigueur sur ce quart d'heure : une chauffe n'y
    /// est placée que s'il commence à ce SOC au moins (%)…
    pub chauffe_soc_min_pct: f64,
    /// … et si le PV couvre la consommation et la chauffe, à cette décharge près (W) : la règle
    /// ne prend pas d'énergie à la batterie pour le chauffe-eau. Sans règle : 0 % et 1e9 W.
    pub chauffe_decharge_max_w: f64,
    /// Dernier quart d'heure de la fenêtre de chauffe : la chauffe due est comptée après lui.
    pub echeance: bool,
    /// Dernier quart d'heure de la journée locale : le compte de chauffe repart de zéro.
    pub minuit: bool,
    /// Le SOC visé du soir s'applique à la fin de ce quart d'heure.
    pub soir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Ligne {
    pub ts: i64,
    pub pv_w: f64,
    pub conso_w: f64,
    pub chauffe_w: f64,
    /// Positif : charge ; négatif : décharge (côté bus AC/DC, avant rendement).
    pub batterie_w: f64,
    pub soc_pct: f64,
    pub ecrete_w: f64,
    /// PV qui aurait été écrêté sans la chauffe de ce quart d'heure.
    pub ecretage_evite_w: f64,
    pub etat: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resultat {
    pub lignes: Vec<Ligne>,
    pub cout_eur: f64,
    pub ecrete_kwh: f64,
    pub debit_batterie_kwh: f64,
    pub soc_min_pct: f64,
    pub chauffe_kwh: f64,
    /// Quarts d'heure de chauffe manquants aux échéances.
    pub chauffe_manquante: usize,
    /// Fin (`ts`) des quarts d'heure d'échéance où de la chauffe manquait.
    #[serde(default)]
    pub echeances_manquees: Vec<i64>,
    pub sous_reserve: bool,
}

struct Effet {
    soc: f64,
    cout: f64,
    ecrete_wh: f64,
    batterie_w: f64,
    debit_wh: f64,
}

fn effet(p: &Parametres, pas: &Pas, soc: f64, chauffe_w: f64) -> Effet {
    let cap = p.capacite_wh;
    let e = (pas.pv_w - pas.conso_w - chauffe_w) * 0.25;
    let mut non_servi = 0.0;
    let (soc_fin, ecrete, debit, batterie) = if e >= 0.0 {
        let place = ((100.0 - soc) / 100.0 * cap / p.rendement_charge).max(0.0);
        let accepte = e.min(p.charge_max_w * 0.25).min(place);
        (soc + accepte * p.rendement_charge / cap * 100.0, e - accepte, accepte, accepte * 4.0)
    } else {
        let dispo = (soc / 100.0 * cap).max(0.0);
        let mut tire = -e / p.rendement_decharge;
        if tire > dispo {
            non_servi = (tire - dispo) * p.rendement_decharge;
            tire = dispo;
        }
        (soc - tire / cap * 100.0, 0.0, tire, -tire * p.rendement_decharge * 4.0)
    };
    let mut cout = ecrete / 1000.0 * p.eur_kwh + debit / 1000.0 * p.usure_eur_kwh + non_servi / 1000.0 * PENALITE_NON_SERVI;
    // Énergie tirée sous la réserve pendant ce quart d'heure (pas de « remboursement » à la recharge).
    let sous = (soc.min(p.reserve_pct) - soc_fin).max(0.0);
    cout += sous / 100.0 * cap / 1000.0 * PENALITE_RESERVE;
    if pas.soir && soc_fin < p.cible_soir_pct {
        cout += (p.cible_soir_pct - soc_fin) / 100.0 * cap / 1000.0 * p.eur_kwh;
    }
    Effet { soc: soc_fin.clamp(0.0, 100.0), cout, ecrete_wh: ecrete, batterie_w: batterie, debit_wh: debit }
}

fn penalite_echeance(p: &Parametres, faits: usize) -> f64 {
    p.chauffe_quarts.saturating_sub(faits) as f64 * p.chauffe_w * 0.25 / 1000.0 * p.eur_kwh * PENALITE_CHAUFFE
}

/// Compte de chauffe après un quart d'heure (échéance : verrouillé ; minuit : remis à zéro).
fn compte_suivant(p: &Parametres, pas: &Pas, faits: usize) -> usize {
    if pas.minuit {
        0
    } else if pas.echeance {
        p.chauffe_quarts
    } else {
        faits
    }
}

fn terminal(p: &Parametres, soc: f64) -> f64 {
    (p.cible_soir_pct - soc).max(0.0) / 100.0 * p.capacite_wh / 1000.0 * p.eur_kwh
}

fn interpoler(v: &[f64], soc: f64) -> f64 {
    let x = (soc / PAS_SOC).clamp(0.0, (NB_SOC - 1) as f64);
    let i = x.floor() as usize;
    let j = (i + 1).min(NB_SOC - 1);
    v[i] + (v[j] - v[i]) * (x - i as f64)
}

/// Plan optimal à partir de `soc0` (%) et de `faits0` quarts d'heure de chauffe déjà faits
/// aujourd'hui, chauffe-eau à l'arrêt.
pub fn planifier(p: &Parametres, pas: &[Pas], soc0: f64, faits0: usize) -> Resultat {
    planifier_depuis(p, pas, soc0, faits0, false)
}

/// Plan optimal ; `en_marche0` : chauffe en cours au quart d'heure qui précède le plan (la
/// continuer n'est pas un démarrage).
pub fn planifier_depuis(p: &Parametres, pas: &[Pas], soc0: f64, faits0: usize, en_marche0: bool) -> Resultat {
    let q = p.chauffe_quarts;
    let actif = p.chauffe_w > 0.0 && q > 0;
    let nq = if actif { q + 1 } else { 1 };
    let n = pas.len();
    // valeur[i][f][m][s] : coût minimal de la fin du plan à partir du pas i, avec f quarts de
    // chauffe faits et le chauffe-eau en marche (m = 1) ou non au pas précédent.
    let mut valeur = vec![vec![vec![vec![0.0; NB_SOC]; 2]; nq]; n + 1];
    for parf in valeur[n].iter_mut() {
        for ligne in parf.iter_mut() {
            for (s, v) in ligne.iter_mut().enumerate() {
                *v = terminal(p, s as f64 * PAS_SOC);
            }
        }
    }
    for i in (0..n).rev() {
        let (avant, apres) = valeur.split_at_mut(i + 1);
        let suivante = &apres[0];
        for (f, parf) in avant[i].iter_mut().enumerate() {
            for (m, ligne) in parf.iter_mut().enumerate() {
                for (s, v) in ligne.iter_mut().enumerate() {
                    *v = meilleure_action(p, &pas[i], s as f64 * PAS_SOC, f, m == 1, actif, suivante).1;
                }
            }
        }
    }
    let mut chauffe = Vec::with_capacity(n);
    let (mut soc, mut f, mut m) = (soc0.clamp(0.0, 100.0), if actif { faits0.min(q) } else { 0 }, en_marche0);
    for (i, x) in pas.iter().enumerate() {
        let (marche, _) = meilleure_action(p, x, soc, f, m, actif, &valeur[i + 1]);
        let e = effet(p, x, soc, if marche { p.chauffe_w } else { 0.0 });
        soc = e.soc;
        f = compte_suivant(p, x, f + usize::from(marche));
        m = marche;
        chauffe.push(if marche { p.chauffe_w } else { 0.0 });
    }
    simuler(p, pas, soc0, faits0, &chauffe)
}

/// Chauffe que la règle d'energy-manager laisserait faire sur ce quart d'heure : SOC au seuil au
/// début du quart, et PV prévu qui couvre la consommation et la chauffe (décharge tolérée près).
fn chauffe_admise(p: &Parametres, x: &Pas, soc: f64) -> bool {
    soc + 1e-9 >= x.chauffe_soc_min_pct && x.pv_w - x.conso_w - p.chauffe_w >= -x.chauffe_decharge_max_w
}

fn meilleure_action(p: &Parametres, x: &Pas, soc: f64, f: usize, en_marche: bool, actif: bool, suivante: &[Vec<Vec<f64>>]) -> (bool, f64) {
    let mut meilleur = (false, f64::INFINITY);
    let possible = actif && x.chauffe_permise && f < p.chauffe_quarts && chauffe_admise(p, x, soc);
    for marche in [false, true] {
        if marche && !possible {
            continue;
        }
        let e = effet(p, x, soc, if marche { p.chauffe_w } else { 0.0 });
        let faits = f + usize::from(marche);
        let mut cout = e.cout;
        if marche && !en_marche {
            cout += DEMARRAGE_EUR;
        }
        if actif && x.echeance {
            cout += penalite_echeance(p, faits);
        }
        let g = if actif { compte_suivant(p, x, faits) } else { 0 };
        cout += interpoler(&suivante[g.min(suivante.len() - 1)][usize::from(marche)], e.soc);
        if cout < meilleur.1 - 1e-9 {
            meilleur = (marche, cout);
        }
    }
    meilleur
}

/// Rejoue une suite de quarts d'heure avec une charge différable donnée (W par quart d'heure).
pub fn simuler(p: &Parametres, pas: &[Pas], soc0: f64, faits0: usize, chauffe: &[f64]) -> Resultat {
    let mut lignes = Vec::with_capacity(pas.len());
    // Quarts d'heure de chauffe de la journée, comptés à l'énergie fournie (une chauffe à
    // puissance partielle compte au prorata de la puissance nominale).
    let (mut soc, mut f) = (soc0.clamp(0.0, 100.0), faits0 as f64);
    let (mut cout, mut ecrete, mut debit, mut chauffe_wh) = (0.0, 0.0, 0.0, 0.0);
    let (mut soc_min, mut manquante, mut sous_reserve) = (soc, 0, false);
    let mut echeances_manquees = Vec::new();
    let actif = p.chauffe_w > 0.0 && p.chauffe_quarts > 0;
    for (i, x) in pas.iter().enumerate() {
        let c = chauffe.get(i).copied().unwrap_or(0.0).max(0.0);
        let sans = effet(p, x, soc, 0.0);
        let e = effet(p, x, soc, c);
        cout += e.cout;
        ecrete += e.ecrete_wh;
        debit += e.debit_wh;
        chauffe_wh += c * 0.25;
        if actif {
            f += c / p.chauffe_w;
            if x.echeance {
                let faits = f.round().max(0.0) as usize;
                cout += penalite_echeance(p, faits);
                manquante += p.chauffe_quarts.saturating_sub(faits);
                if faits < p.chauffe_quarts {
                    echeances_manquees.push(x.ts);
                }
            }
            if x.minuit {
                f = 0.0;
            } else if x.echeance {
                f = p.chauffe_quarts as f64;
            }
        }
        soc_min = soc_min.min(e.soc);
        sous_reserve |= e.soc < p.reserve_pct;
        let evite = (sans.ecrete_wh - e.ecrete_wh).max(0.0) * 4.0;
        let etat = if c > 0.0 && evite > 1.0 {
            "Écrêtage évité"
        } else if c > 0.0 {
            "Chauffe-eau"
        } else if e.ecrete_wh > 0.25 {
            "Écrêtage"
        } else if e.batterie_w >= 0.0 {
            "Solaire"
        } else if e.soc <= p.reserve_pct {
            "Réserve"
        } else {
            "Batterie"
        };
        lignes.push(Ligne {
            ts: x.ts,
            pv_w: x.pv_w,
            conso_w: x.conso_w,
            chauffe_w: c,
            batterie_w: e.batterie_w,
            soc_pct: e.soc,
            ecrete_w: e.ecrete_wh * 4.0,
            ecretage_evite_w: evite,
            etat: etat.into(),
        });
        soc = e.soc;
    }
    if let Some(d) = pas.last() {
        let _ = d;
        cout += terminal(p, soc);
    }
    Resultat {
        lignes,
        cout_eur: cout,
        ecrete_kwh: ecrete / 1000.0,
        debit_batterie_kwh: debit / 1000.0,
        soc_min_pct: soc_min,
        chauffe_kwh: chauffe_wh / 1000.0,
        chauffe_manquante: manquante,
        echeances_manquees,
        sous_reserve,
    }
}

/// Un départ possible d'un cycle lancé à la main.
#[derive(Debug, Clone, PartialEq)]
pub struct Depart {
    /// Premier quart d'heure du cycle (indice dans les pas du plan).
    pub i: usize,
    /// Coût ajouté au plan par le cycle (€).
    pub cout_eur: f64,
    /// Part de l'énergie du cycle couverte par le PV en surplus du plan (%).
    pub solaire_pct: f64,
    /// PV que le cycle évite d'écrêter (Wh).
    pub ecretage_evite_wh: f64,
}

/// Rejoue le plan (chauffe `chauffe` comprise) avec un cycle de profil `profil` (W par quart
/// d'heure depuis le départ) lancé à chacun des `candidats` ; un départ dont le cycle
/// dépasse l'horizon est écarté.
pub fn departs(p: &Parametres, pas: &[Pas], soc0: f64, faits0: usize, chauffe: &[f64], profil: &[f64], candidats: &[usize]) -> Vec<Depart> {
    let base = simuler(p, pas, soc0, faits0, chauffe);
    let total: f64 = profil.iter().sum();
    candidats
        .iter()
        .copied()
        .filter(|&i| !profil.is_empty() && i + profil.len() <= pas.len())
        .map(|i| {
            let mut avec = pas.to_vec();
            let mut couvert = 0.0;
            for (k, w) in profil.iter().enumerate() {
                let l = &base.lignes[i + k];
                couvert += (l.pv_w - l.conso_w - l.chauffe_w).max(0.0).min(*w);
                avec[i + k].conso_w += w;
            }
            let r = simuler(p, &avec, soc0, faits0, chauffe);
            Depart {
                i,
                cout_eur: r.cout_eur - base.cout_eur,
                solaire_pct: if total > 0.0 { couvert / total * 100.0 } else { 0.0 },
                ecretage_evite_wh: ((base.ecrete_kwh - r.ecrete_kwh) * 1000.0).max(0.0),
            }
        })
        .collect()
}

/// Fenêtre de départ conseillée parmi des départs : le moins cher (à égalité de coût, la plus
/// grande part solaire, puis le plus tôt), étendu aux départs consécutifs voisins dont le coût
/// ne dépasse pas le sien de plus de `marge_eur`. Indices dans `d` : (premier, meilleur,
/// dernier).
pub fn fenetre(d: &[Depart], marge_eur: f64) -> Option<(usize, usize, usize)> {
    let mut m = 0;
    for (j, x) in d.iter().enumerate().skip(1) {
        let b = &d[m];
        if x.cout_eur < b.cout_eur - 1e-9 || ((x.cout_eur - b.cout_eur).abs() <= 1e-9 && x.solaire_pct > b.solaire_pct + 1e-9) {
            m = j;
        }
    }
    let seuil = d.get(m)?.cout_eur + marge_eur + 1e-9;
    let (mut a, mut z) = (m, m);
    while a > 0 && d[a - 1].i + 1 == d[a].i && d[a - 1].cout_eur <= seuil {
        a -= 1;
    }
    while z + 1 < d.len() && d[z].i + 1 == d[z + 1].i && d[z + 1].cout_eur <= seuil {
        z += 1;
    }
    Some((a, m, z))
}

/// Préchauffage : le départ retenu le plus tard parmi `d` (dans l'ordre des quarts d'heure),
/// couvert au moins à `solaire_min_pct` % par le PV en surplus du plan et n'ajoutant pas plus de
/// `cout_max_eur` au plan. Indice dans `d`.
pub fn plus_tard(d: &[Depart], solaire_min_pct: f64, cout_max_eur: f64) -> Option<usize> {
    d.iter().rposition(|x| x.solaire_pct + 1e-9 >= solaire_min_pct && x.cout_eur <= cout_max_eur + 1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Parametres {
        Parametres {
            capacite_wh: 10_000.0,
            reserve_pct: 20.0,
            cible_soir_pct: 50.0,
            charge_max_w: 10_000.0,
            rendement_charge: 1.0,
            rendement_decharge: 1.0,
            eur_kwh: 0.40,
            usure_eur_kwh: 0.03,
            chauffe_w: 2000.0,
            chauffe_quarts: 4,
        }
    }

    /// Une journée : PV en cloche de 08:00 à 16:00 (pic 6 kW), talon 500 W, chauffe permise
    /// de 08:00 à 18:00, soir à 21:00 ; seuils de la règle neutres (les tests portent sur les
    /// coûts seuls, sauf `la_chauffe_suit_la_regle`).
    fn journee() -> Vec<Pas> {
        (1..=96)
            .map(|i| {
                let h = (i - 1) as f64 / 4.0;
                let pv = if (8.0..16.0).contains(&h) { 6000.0 * ((h - 8.0) / 8.0 * std::f64::consts::PI).sin() } else { 0.0 };
                Pas {
                    ts: i * 900,
                    pv_w: pv,
                    conso_w: 500.0,
                    chauffe_permise: (32..72).contains(&(i - 1)),
                    chauffe_soc_min_pct: 0.0,
                    chauffe_decharge_max_w: 1e9,
                    echeance: i - 1 == 71,
                    minuit: i == 96,
                    soir: i == 84,
                }
            })
            .collect()
    }

    #[test]
    fn la_chauffe_va_sur_le_pic_quand_la_batterie_est_pleine() {
        let p = params();
        let pas = journee();
        let r = planifier(&p, &pas, 90.0, 0);
        let marche: Vec<usize> = r.lignes.iter().enumerate().filter(|(_, l)| l.chauffe_w > 0.0).map(|(i, _)| i).collect();
        assert_eq!(marche.len(), 4, "{marche:?}");
        // Sur la plage où le PV dépasse talon + chauffe et où la batterie serait pleine.
        assert!(marche.iter().all(|&i| r.lignes[i].pv_w >= 2000.0), "{marche:?}");
        assert_eq!(r.chauffe_manquante, 0);
        assert!(!r.sous_reserve);
        // Mieux (ou aussi bien) que la chauffe à 08:00, au début de la fenêtre.
        let mut tot = vec![0.0; pas.len()];
        for c in tot.iter_mut().skip(32).take(4) {
            *c = 2000.0;
        }
        let matin = simuler(&p, &pas, 90.0, 0, &tot);
        assert!(r.cout_eur <= matin.cout_eur + 1e-6, "{} {}", r.cout_eur, matin.cout_eur);
        // Chauffe de 16:00 à 17:00, sans soleil : prise sur la batterie, strictement plus chère.
        let mut soir = vec![0.0; pas.len()];
        for c in soir.iter_mut().skip(64).take(4) {
            *c = 2000.0;
        }
        let tard = simuler(&p, &pas, 90.0, 0, &soir);
        assert!(r.cout_eur < tard.cout_eur - 0.01, "{} {}", r.cout_eur, tard.cout_eur);
        assert!(r.lignes[83].soc_pct > tard.lignes[83].soc_pct + 15.0);
        // Batterie pleine et PV en excès : la chauffe absorbe ce qui serait écrêté.
        let plein = planifier(&p, &pas, 100.0, 0);
        assert!(plein.lignes.iter().any(|l| l.etat == "Écrêtage évité"), "{:?}", plein.lignes.iter().filter(|l| l.chauffe_w > 0.0).collect::<Vec<_>>());
    }

    /// Démarrages du chauffe-eau (passages de l'arrêt à la marche).
    fn demarrages(r: &Resultat) -> usize {
        r.lignes.windows(2).filter(|w| w[0].chauffe_w <= 0.0 && w[1].chauffe_w > 0.0).count() + usize::from(r.lignes[0].chauffe_w > 0.0)
    }

    #[test]
    fn une_chauffe_d_un_seul_tenant() {
        // Journée d'hiver du site : soleil de 10:30 à 15:30 (pic 5 kW), talon 800 W, batterie
        // de 30 kWh à 77 % qui absorbe tout le surplus (aucun écrêtage) : les placements de la
        // chauffe ont des coûts voisins.
        let p = Parametres { capacite_wh: 30_000.0, rendement_charge: 0.95, rendement_decharge: 0.95, cible_soir_pct: 70.0, chauffe_w: 2300.0, chauffe_quarts: 6, ..params() };
        let pas: Vec<Pas> = journee()
            .into_iter()
            .enumerate()
            .map(|(i, x)| {
                let h = i as f64 / 4.0;
                let pv = if (10.5..15.5).contains(&h) { 5000.0 * ((h - 10.5) / 5.0 * std::f64::consts::PI).sin() } else { 0.0 };
                Pas { pv_w: pv, conso_w: 800.0, ..x }
            })
            .collect();
        let r = planifier(&p, &pas, 77.0, 0);
        assert_eq!(r.lignes.iter().filter(|l| l.chauffe_w > 0.0).count(), 6);
        assert_eq!(demarrages(&r), 1, "{:?}", r.lignes.iter().enumerate().filter(|(_, l)| l.chauffe_w > 0.0).map(|(i, _)| i).collect::<Vec<_>>());
        // Chauffe en cours au début du plan (2 quarts faits) : elle continue.
        let suite = planifier_depuis(&p, &pas[48..], 85.0, 2, true);
        assert!(suite.lignes[0].chauffe_w > 0.0 && demarrages(&suite) == 1);
    }

    #[test]
    fn la_chauffe_suit_la_regle() {
        // Seuils en service le 27/12 : SOC 95 %, décharge tolérée 50 W ; batterie de 30 kWh.
        let p = Parametres { capacite_wh: 30_000.0, ..params() };
        let sans = journee();
        let pas: Vec<Pas> = sans.iter().map(|x| Pas { chauffe_soc_min_pct: 95.0, chauffe_decharge_max_w: 50.0, ..x.clone() }).collect();
        let admise = |r: &Resultat, i: usize, soc0: f64| {
            let soc = if i == 0 { soc0 } else { r.lignes[i - 1].soc_pct };
            soc + 1e-9 >= 95.0 && r.lignes[i].pv_w - r.lignes[i].conso_w - 2000.0 >= -50.0
        };
        // Depuis 08:00 à 50 % : la chauffe attend que la batterie passe 95 %, au soleil.
        let r = planifier(&p, &pas[32..], 50.0, 0);
        let marche: Vec<usize> = (0..r.lignes.len()).filter(|&i| r.lignes[i].chauffe_w > 0.0).collect();
        assert_eq!(marche.len(), 4, "{marche:?}");
        assert!(marche.iter().all(|&i| admise(&r, i, 50.0)), "{marche:?}");
        assert!(r.echeances_manquees.is_empty() && r.chauffe_manquante == 0);
        // Cas du 27/12 : 16:00, 88 %, plus de soleil, chauffe du jour pas faite. Sans les seuils,
        // le plan chauffe sur la batterie ; avec eux, rien, et l'échéance de 18:00 est manquée.
        assert!(planifier(&p, &sans[64..], 88.0, 0).lignes.iter().any(|l| l.chauffe_w > 0.0));
        let r = planifier(&p, &pas[64..], 88.0, 0);
        assert!(r.lignes.iter().all(|l| l.chauffe_w == 0.0));
        assert_eq!((r.chauffe_manquante, r.echeances_manquees.clone()), (4, vec![pas[71].ts]));
        // Batterie pleine mais sans soleil : pas de chauffe sur la batterie non plus.
        assert!(planifier(&p, &pas[64..], 99.0, 0).lignes.iter().all(|l| l.chauffe_w == 0.0));
        // Soleil trop faible pour couvrir talon et chauffe (pic 1,8 kW) : aucun quart admis.
        let faible: Vec<Pas> = pas.iter().cloned().map(|mut x| { x.pv_w *= 0.3; x }).collect();
        let r = planifier(&p, &faible[32..], 96.0, 0);
        assert!(r.lignes.iter().all(|l| l.chauffe_w == 0.0) && r.chauffe_manquante == 4);
        // Irradiance sous le seuil (quart d'heure non permis) : rien non plus.
        let couvert: Vec<Pas> = pas.iter().cloned().map(|mut x| { x.chauffe_permise = false; x }).collect();
        assert!(planifier(&p, &couvert[32..], 100.0, 0).lignes.iter().all(|l| l.chauffe_w == 0.0));
    }

    /// Cycle de lave-linge relevé sur la prise (W par quart d'heure depuis le départ).
    const CYCLE: [f64; 5] = [910.0, 1550.0, 70.0, 80.0, 110.0];

    #[test]
    fn depart_du_lave_linge() {
        let p = params();
        let pas = journee();
        let r = planifier(&p, &pas, 60.0, 0);
        let chauffe: Vec<f64> = r.lignes.iter().map(|l| l.chauffe_w).collect();
        // Départs de 08:00 à 17:45 (indices 32 à 71).
        let candidats: Vec<usize> = (32..72).collect();
        let d = departs(&p, &pas, 60.0, 0, &chauffe, &CYCLE, &candidats);
        assert_eq!(d.len(), 40);
        let (a, m, z) = fenetre(&d, 0.01).unwrap();
        assert!(a <= m && m <= z);
        // Le meilleur départ est couvert par le soleil ; un départ à 16:00, sans soleil, coûte plus.
        assert!(d[m].solaire_pct > 99.0, "{:?}", d[m]);
        let tard = d.iter().find(|x| x.i == 64).unwrap();
        assert!(tard.solaire_pct < 1.0 && tard.cout_eur > d[m].cout_eur + 0.01, "{tard:?} {:?}", d[m]);
        // Toute la fenêtre est dans la marge et au soleil ; ses voisins immédiats, hors marge.
        assert!(d[a..=z].iter().all(|x| x.cout_eur <= d[m].cout_eur + 0.01 + 1e-9 && pas[x.i].pv_w > 0.0), "{:?}", &d[a..=z]);
        if a > 0 {
            assert!(d[a - 1].cout_eur > d[m].cout_eur + 0.01);
        }
        if z + 1 < d.len() {
            assert!(d[z + 1].cout_eur > d[m].cout_eur + 0.01);
        }
        // Batterie pleine, PV écrêté : le cycle en absorbe une partie, coût marginal négatif.
        let plein = planifier(&p, &pas, 100.0, 4);
        let ch: Vec<f64> = plein.lignes.iter().map(|l| l.chauffe_w).collect();
        let d = departs(&p, &pas, 100.0, 4, &ch, &CYCLE, &candidats);
        let (_, m, _) = fenetre(&d, 0.01).unwrap();
        assert!(d[m].ecretage_evite_wh > 100.0 && d[m].cout_eur < 0.0, "{:?}", d[m]);
        // Départs dont le cycle dépasse l'horizon : écartés ; aucun départ : pas de fenêtre.
        assert_eq!(departs(&p, &pas, 60.0, 0, &chauffe, &CYCLE, &[93, 94]).len(), 0);
        assert_eq!(fenetre(&[], 0.01), None);
    }

    #[test]
    fn fenetre_contigue_et_egalites() {
        let d = |i: usize, c: f64, s: f64| Depart { i, cout_eur: c, solaire_pct: s, ecretage_evite_wh: 0.0 };
        // Égalité de coût : la plus grande part solaire ; fenêtre arrêtée au trou d'indices.
        let v = vec![d(10, 0.05, 50.0), d(11, 0.02, 80.0), d(12, 0.02, 100.0), d(13, 0.025, 100.0), d(15, 0.02, 100.0)];
        assert_eq!(fenetre(&v, 0.01), Some((1, 2, 3)));
        assert_eq!(fenetre(&v, 0.0), Some((1, 2, 2)));
        assert_eq!(fenetre(&v, 1.0), Some((0, 2, 3)));
    }

    #[test]
    fn prechauffage_le_plus_tard_retenu() {
        let d = |i: usize, c: f64, s: f64| Depart { i, cout_eur: c, solaire_pct: s, ecretage_evite_wh: 0.0 };
        let v = vec![d(40, -0.2, 100.0), d(41, -0.1, 100.0), d(42, 0.0, 95.0), d(43, -0.05, 80.0), d(44, 0.02, 100.0)];
        assert_eq!(plus_tard(&v, 90.0, 0.0), Some(2), "43 : trop peu de solaire ; 44 : coûte au plan");
        assert_eq!(plus_tard(&v, 90.0, 0.05), Some(4));
        assert_eq!(plus_tard(&v, 99.0, -0.15), Some(0));
        assert_eq!(plus_tard(&v, 100.0, -0.3), None);
        assert_eq!(plus_tard(&[], 0.0, 1.0), None);
    }

    #[test]
    fn chauffe_deja_faite_et_reserve() {
        let p = params();
        let pas = journee();
        let r = planifier(&p, &pas, 90.0, 4);
        assert!(r.lignes.iter().all(|l| l.chauffe_w == 0.0));
        // Sans soleil et batterie basse : jamais de chauffe qui ferait passer sous la réserve
        // si l'échéance peut être manquée à moindre coût.
        let nuit: Vec<Pas> = pas.iter().cloned().map(|mut x| { x.pv_w = 0.0; x }).collect();
        let r = planifier(&p, &nuit, 25.0, 0);
        assert!(r.sous_reserve, "le talon seul vide la batterie");
        assert!(r.lignes.iter().all(|l| l.chauffe_w == 0.0));
        assert_eq!(r.chauffe_manquante, 4);
        // Chauffe réelle à puissance partielle : 6 quarts à 1 400 W = 4,2 quarts nominaux → 4, rien ne manque.
        let mut partielle = vec![0.0; pas.len()];
        for c in partielle.iter_mut().skip(40).take(6) {
            *c = 1400.0;
        }
        assert_eq!(simuler(&p, &pas, 90.0, 0, &partielle).chauffe_manquante, 0);
    }
}
