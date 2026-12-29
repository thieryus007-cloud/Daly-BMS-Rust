use super::*;

#[test]
fn cadence_reveil_et_reprise() {
    let s = Suivi { essai: 10_000, ..Suivi::default() };
    assert!(!due(&s, 2_000, 11_900) && due(&s, 2_000, 12_000));
    let r = Suivi { reveil: Some(10_300), ..s };
    assert!(!due(&r, 15_000, 10_250) && !due(&r, 15_000, 10_350) && due(&r, 15_000, 10_400), "au plus un relevé toutes les 400 ms");
    assert!(!due(&Suivi { en_cours: true, ..r }, 2_000, 99_000));
    assert!(due(&Suivi { echec: true, ..s }, 300_000, 15_000), "un échec se retente vite");
}

#[test]
fn chemins_dates() {
    assert_eq!(chemin("/a?debut={debut}000&fin={quart}&m={maintenant}", 1_798_376_460_123), "/a?debut=1798203600000&fin=1798376400&m=1798376460");
    assert_eq!(chemin("/api/lieux", 0), "/api/lieux");
}

#[test]
fn filtres_mqtt() {
    assert!(correspond("santuario/matter/node/+/state", "santuario/matter/node/2/state"));
    assert!(!correspond("santuario/matter/node/+/state", "santuario/matter/node/2/event/x"));
    assert!(correspond("santuario/em/water_heater/#", "santuario/em/water_heater/a/b") && !correspond("santuario/ats/+", "santuario/ats"));
}

#[test]
fn chaque_route_a_un_nom_et_un_sujet() {
    let mut cles: Vec<_> = ROUTES.iter().map(|r| r.cle).collect();
    cles.sort_unstable();
    cles.dedup();
    assert_eq!(cles.len(), ROUTES.len());
    for r in ROUTES {
        assert!(!r.pour.is_empty() && r.pour.iter().all(|(s, a, repos)| crate::direct::SUJETS.contains(s) && a <= repos), "{}", r.cle);
    }
}
