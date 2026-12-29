use super::*;
use crate::sujets::contrat::jeu;

/// Contextes enregistrés dans la maison (scripts/maison-bench/donnees/calme/traces.json).
fn trace(nom: &str) -> Value {
    let t: Value = serde_json::from_str(include_str!("../../../scripts/maison-bench/donnees/calme/traces.json")).unwrap();
    assert!(t[nom].is_object(), "trace {nom}");
    t[nom].clone()
}
fn dits(l: &[Etape]) -> Vec<&str> {
    l.iter().map(|e| e.texte.as_str()).collect()
}

#[test]
fn climatiseur_qui_chauffe() {
    let l = clim(&trace("toshiba:Shorai-32"), 1_798_376_400_000);
    assert_eq!(dits(&l), ["La pièce était à 15,0 °C.", "L’automatisme a décidé : créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C.", "Demandé : chauffage Éco 50 %, 20 °C.",
        "Unité extérieure : 493 W en moyenne, pour 900 W permis.", "Commande envoyée : consigne 20 °C.", "Le climatiseur a confirmé en 0,6 s."]);
}

#[test]
fn climatiseur_en_manuel_puis_en_attente() {
    let l = clim(&trace("toshiba:Shorai-33"), 1_798_376_400_000);
    assert_eq!(dits(&l), ["La pièce était à 12,0 °C, d’après l’unité.", "L’automatisme a décidé : arrêt prévu par le créneau de 00:00.", "Demandé : arrêt.", "Unité extérieure : 477 W en moyenne, pour 900 W permis.",
        "Réglage manuel en cours, jusqu’au créneau de 00:00.", "Commande envoyée par un programme de la maison : consigne 18 °C.", "Le climatiseur a confirmé en 0,7 s.",
        "Réglage changé par un programme de la maison : suspension : aucune → jusqu’au créneau suivant."]);
    let l = clim(&trace("toshiba:Shorai-31"), 1_798_376_400_000);
    assert!(dits(&l).contains(&"Mise en attente : le budget était atteint."), "{l:?}");
}

#[test]
fn contexte_vide_et_raisons() {
    let vide = json!({"changement": null, "commande": null, "decision_home_rules": null, "decision_regle": null, "etat_regle": null, "relecture": null});
    assert!(clim(&vide, 0).is_empty() && chaude(&vide, None, 0).is_empty());
    assert_eq!(dits(&chaude(&vide, Some(&json!({"raison": "Attend plus de soleil.", "lu_ts": 5})), 0)), ["Attend plus de soleil."], "à défaut de trace, la raison du moment");
    let f = raison_clim;
    assert_eq!([f("créneau 00:00 on sans relance (shorai-32-programme)"), f("créneau 17:00 on"), f("hors saison : unité libre")],
        ["créneau de 00:00, pas de relance : la pièce est à la température voulue", "marche prévue par le créneau de 17:00", "hors saison : unité libre"]);
    assert_eq!(f("créneau 00:00 on en relance (sous 16 °C, jusqu’à 18 °C) ; préchauffage du plan : consigne 22 °C"), "créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C ; préchauffage du plan : consigne 22 °C");
}

#[test]
fn eau_et_micro_onduleurs() {
    let x = trace("lg:chauffe-eau");
    assert_eq!(dits(&chaude(&x, None, 0)), ["Attend que la batterie se remplisse.", "Demandé : en veille."]);
    let l = chaude(&x, Some(&json!({"raison": "Attend que la batterie atteigne 95 %."})), 0);
    assert_eq!((dits(&l)[0], l[0].ts.is_some()), ("Attend que la batterie atteigne 95 %.", true));
    let m = |en: Option<bool>, par: Option<&str>| micro(&json!({"en_service": en, "coupee_par": par, "frequence_hz": 51.1, "seuil_hz": 51.0}));
    assert_eq!(dits(&m(Some(false), Some("fréquence"))), ["Coupés : fréquence trop haute (51,1 Hz, seuil 51,0 Hz)."]);
    assert_eq!((dits(&m(Some(false), Some("batterie pleine"))), m(None, None).len()), (vec!["Coupés : la batterie est pleine."], 0));
}

#[test]
fn quatre_origines_d_une_lampe() {
    let (a, t) = jeu("calme");
    let r = registre::construire(&a, &crate::config::essai()).unwrap();
    let lampe = r.objets.iter().find(|o| o.id == "matter:2").unwrap();
    let action = json!([{"objet": "matter:2", "decision": "envoyee", "action": "on"}]);
    let journal = |ts: i64, automatisme: &str, d: Value| json!({"ts": ts, "automatisme": automatisme, "declencheur": d, "actions": action});
    let dire = |c: &[Value], j: &[Value]| {
        let (l, note) = geste(lampe, Some((true, t)), &cause("matter:2", t, c, j), &a, &r, &crate::config::essai());
        (l.into_iter().map(|e| e.texte).collect::<Vec<_>>(), note)
    };
    let molette = journal(t - 400, "molette-b1-canal1", json!({"type": "evenement", "geste": "rotation_horaire", "objet_id": "matter:27"}));
    assert_eq!(dire(&[], std::slice::from_ref(&molette)).0, ["Molette B1 : tournée.", "L’automatisme « Molette B1, chambre 1 » l’a demandé.", "La lampe a répondu en 0,4 s."]);
    let presence = journal(t - 900, "presence-sdb3", json!({"type": "etat", "cle": "occupied", "valeur": true, "objet_id": "matter:16"}));
    assert_eq!(dire(&[], &[presence]).0[0], "Quelqu’un est entré : Bain 3.");
    let ecran = json!({"ts": t - 800, "etat": "confirmee", "par": "page /pieces/etage-3-chambre-1, 192.0.2.1, Safari (iOS)"});
    assert_eq!(dire(std::slice::from_ref(&ecran), &[]).0, ["Allumée depuis l’écran Chambre 1.", "La lampe a répondu en 0,8 s."]);
    // À la main : rien d'assez proche, ou une action refusée, ou un autre appareil.
    let main = (vec!["Allumée.".to_string()], Some("Allumée à la main ou par un appareil Matter. L’origine n’est pas enregistrée.".to_string()));
    let vieille = json!({"ts": t - 11_000, "etat": "confirmee", "par": "page /"});
    let refusee = json!({"ts": t - 100, "etat": "refusee", "par": "page /"});
    let autre = json!({"ts": t - 100, "automatisme": "x", "declencheur": {}, "actions": [{"objet": "matter:7", "decision": "envoyee"}]});
    assert_eq!(dire(&[vieille, refusee], &[autre]), main);
    // Deux causes possibles : la plus proche du changement.
    assert_eq!(dire(std::slice::from_ref(&ecran), &[molette]).0[0], "Molette B1 : tournée.");
    // Un programme qui décide seul n'a pas de déclencheur à dire.
    let programme = journal(t - 200, "bouilloire-programme", json!({"type": "programme", "bloc": "x"}));
    assert_eq!(dire(&[], &[programme]).0[0], "Le programme « Bouilloire » l’a demandé.");
    assert_eq!(geste(lampe, None, &cause("matter:2", t, &[], &[]), &a, &r, &crate::config::essai()).1.unwrap(), "Aucun changement dans les 14 derniers jours.");
}

#[test]
fn questions_accordees() {
    assert_eq!(question("clim", Some(true), "heat", None), "Pourquoi chauffe-t-elle ?");
    assert_eq!(question("clim", Some(false), "", Some("03:00")), "Pourquoi était-elle arrêtée à 03:00 ?");
    assert_eq!(question("eau", Some(false), "", None), "Pourquoi l’eau ne chauffe-t-elle pas ?");
    assert_eq!(question("lampe", Some(true), "", None), "Pourquoi est-elle allumée ?");
    assert_eq!(question("lampe", None, "", Some("03:00")), "Que s’est-il passé vers 03:00 ?");
}

#[test]
fn declencheurs_en_phrases() {
    let (a, _) = jeu("calme");
    let r = registre::construire(&a, &crate::config::essai()).unwrap();
    let f = |d: Value| declencheur(&d, &r).map(|x| x.1);
    assert_eq!(f(json!({"type": "heure", "a": "07:00"})).unwrap(), "Heure prévue : 07:00.");
    assert_eq!(f(json!({"type": "soleil", "evenement": "coucher", "decalage_min": 0})).unwrap(), "Coucher du soleil.");
    assert_eq!(f(json!({"type": "soleil", "evenement": "lever", "decalage_min": -30})).unwrap(), "30 min avant le lever du soleil.");
    assert_eq!(f(json!({"type": "evenement", "geste": "double_appui", "objet_id": "matter:28"})).unwrap(), "Molette B2 : double appui.");
    assert_eq!(f(json!({"type": "etat", "cle": "occupied", "valeur": false, "objet_id": "matter:11"})).unwrap(), "Plus personne : Bain 2.");
    assert_eq!(f(json!({"type": "table"})), None);
}
