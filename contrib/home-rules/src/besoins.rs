//! Pré-liste des besoins (docs/ETUDE-pre-listes-automatismes.md § 4) : calculée en direct à partir
//! du catalogue, des lieux, des prises non essentielles et des automatismes en place. Un besoin
//! couvert par un automatisme actif disparaît ; couvert seulement par un automatisme en
//! observation, il reste affiché « en observation ». Les modèles nommés (`modele`) sont ceux de
//! la page Automatismes (exemples/modele-*.json et modèles intégrés).

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::automatisme::{Declencheur, Etat, Genre, Meta};
use crate::config::Controle;
use crate::lieux::Lieux;
use crate::objets::{Catalogue, Objet};

/// Ce que le calcul lit d'un automatisme en place.
pub struct AutVue<'a> {
    pub meta: &'a Meta,
    pub genre: Genre,
    pub contenu: &'a Value,
}

const FAMILLES: [&str; 6] = ["Éclairage", "Boutons", "Confort", "Appareils", "Surveillance", "Présence"];
const ETATS: [&str; 5] = ["possible", "a_preciser", "en_observation", "en_essai", "bloque"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Couverture {
    Aucune,
    Inactif,
    Observation,
    Actif,
}

fn couverture(etat: Etat) -> Couverture {
    match etat {
        Etat::Inactif => Couverture::Inactif,
        Etat::Observation => Couverture::Observation,
        Etat::Actif => Couverture::Actif,
    }
}

struct Calcul<'a> {
    catalogue: &'a Catalogue,
    lieux: &'a Lieux,
    controle: &'a Controle,
    auts: &'a [AutVue<'a>],
    sortie: Vec<Value>,
}

struct Besoin {
    id: String,
    famille: &'static str,
    titre: String,
    raison: String,
    etat: &'static str,
    detail: Option<String>,
    modele: Option<&'static str>,
    objets: BTreeMap<String, String>,
    declencheurs: Option<Vec<Value>>,
    reglages: Option<Value>,
    lieu: Option<String>,
    appareils: Vec<String>,
    couvrants: Vec<usize>,
}

impl Besoin {
    fn new(id: String, famille: &'static str, titre: String, raison: String, etat: &'static str) -> Self {
        Self {
            id,
            famille,
            titre,
            raison,
            etat,
            detail: None,
            modele: None,
            objets: BTreeMap::new(),
            declencheurs: None,
            reglages: None,
            lieu: None,
            appareils: Vec::new(),
            couvrants: Vec::new(),
        }
    }
}

impl<'a> Calcul<'a> {
    fn nom(&self, o: &Objet) -> String {
        self.lieux.nom_de(&o.id).unwrap_or(&o.nom).to_string()
    }

    fn zone(&self, o: &Objet) -> Option<&'a str> {
        self.lieux.affectations.get(&o.id).map(String::as_str)
    }

    fn nom_zone(&self, zone: &str) -> String {
        let Some(z) = self.lieux.zones.iter().find(|z| z.id == zone) else { return zone.to_string() };
        match z.etage.as_deref().and_then(|e| self.lieux.etages.iter().find(|x| x.id == e)) {
            Some(e) => format!("{}, {}", z.nom, e.nom),
            None => z.nom.clone(),
        }
    }

    fn commandable(&self, o: &Objet) -> bool {
        self.controle.commandable(o)
    }

    fn protege(&self, o: &Objet) -> bool {
        self.controle.proteges.contains(&o.id)
    }

    fn dans_zone(&self, zone: &str) -> impl Iterator<Item = &'a Objet> + '_ {
        let zone = zone.to_string();
        self.catalogue.values().filter(move |o| self.lieux.affectations.get(&o.id) == Some(&zone))
    }

    fn lampes(&self, zone: &str) -> Vec<&'a Objet> {
        self.dans_zone(zone).filter(|o| o.genre == "lampe" && self.commandable(o)).collect()
    }

    fn zones_occupees(&self) -> Vec<&'a str> {
        let mut z: Vec<&str> = self.lieux.affectations.values().map(String::as_str).collect();
        z.sort();
        z.dedup();
        z
    }

    fn reference(&self, i: usize, id: &str) -> bool {
        self.auts[i].meta.objets.values().any(|v| v == id)
    }

    /// Un déclencheur `etat` de l'automatisme porte sur l'objet et l'une des clés ; un
    /// programme qui lit l'objet compte aussi (il tourne en continu).
    fn surveille(&self, i: usize, id: &str, cles: &[&str]) -> bool {
        let a = &self.auts[i];
        if !self.reference(i, id) {
            return false;
        }
        if a.genre == Genre::Programme {
            return true;
        }
        a.meta.declencheurs.iter().any(|d| match d {
            Declencheur::Etat { objet, cle, .. } => {
                a.meta.resoudre(objet).as_deref() == Some(id) && cle.as_deref().is_some_and(|c| cles.contains(&c))
            }
            _ => false,
        })
    }

    fn indices(&self, f: impl Fn(usize) -> bool) -> Vec<usize> {
        (0..self.auts.len()).filter(|&i| f(i)).collect()
    }

    fn meilleure(&self, couvrants: &[usize]) -> Couverture {
        couvrants.iter().map(|&i| couverture(self.auts[i].meta.etat)).max().unwrap_or(Couverture::Aucune)
    }

    /// Ajoute le besoin sauf s'il est couvert par un automatisme actif.
    fn ajouter(&mut self, mut b: Besoin) {
        match self.meilleure(&b.couvrants) {
            Couverture::Actif => return,
            Couverture::Observation => b.etat = "en_observation",
            _ => {}
        }
        let couvert_par: Vec<Value> = b
            .couvrants
            .iter()
            .map(|&i| {
                let m = self.auts[i].meta;
                json!({"id": m.id, "nom": m.nom, "etat": m.etat.nom(), "brouillon": m.brouillon.is_some()})
            })
            .collect();
        let mut v = json!({
            "id": b.id, "famille": b.famille, "titre": b.titre, "raison": b.raison, "etat": b.etat,
            "appareils": b.appareils, "couvert_par": couvert_par,
        });
        let m = v.as_object_mut().expect("objet");
        if let Some(d) = b.detail {
            m.insert("detail".into(), json!(d));
        }
        if let Some(x) = b.modele {
            m.insert("modele".into(), json!(x));
            m.insert("objets".into(), json!(b.objets));
        }
        if let Some(d) = b.declencheurs {
            m.insert("declencheurs".into(), json!(d));
        }
        if let Some(r) = b.reglages {
            m.insert("reglages".into(), r);
        }
        if let Some(l) = b.lieu {
            m.insert("lieu".into(), json!(l));
        }
        self.sortie.push(v);
    }

    fn eclairage(&mut self) {
        for zone in self.zones_occupees() {
            let presences: Vec<&Objet> = self.dans_zone(zone).filter(|o| o.genre == "presence").collect();
            let Some(p) = presences.first() else { continue };
            for l in self.lampes(zone) {
                let couvrants = self.indices(|i| self.reference(i, &l.id) && presences.iter().any(|p| self.reference(i, &p.id)));
                let mut b = Besoin::new(
                    format!("presence-lampe:{}", l.id),
                    "Éclairage",
                    format!("Présence → lampe : {}", self.nom_zone(zone)),
                    format!("{} et {} sont dans la même pièce ; aucun automatisme actif ne les relie.", self.nom(p), self.nom(l)),
                    "possible",
                );
                b.modele = Some("presence-lampe");
                b.objets = BTreeMap::from([("presence".into(), p.id.clone()), ("lampe".into(), l.id.clone())]);
                b.lieu = Some(zone.into());
                b.appareils = vec![p.id.clone(), l.id.clone()];
                b.couvrants = couvrants;
                self.ajouter(b);
            }
        }

        // Passage : deux zones « escalier » qui se suivent (rangées par identifiant), chacune avec
        // un détecteur ; une lampe de chaque côté s'allume dès que l'un des deux voit quelqu'un.
        // Un automatisme qui suit les deux détecteurs le couvre.
        let escaliers: Vec<(&str, &Objet)> = self
            .zones_occupees()
            .into_iter()
            .filter(|z| z.contains("escalier"))
            .filter_map(|z| self.dans_zone(z).find(|o| o.genre == "presence").map(|p| (z, p)))
            .collect();
        for w in escaliers.windows(2) {
            let ((z1, d1), (z2, d2)) = (w[0], w[1]);
            let (l1, l2) = (self.lampes(z1), self.lampes(z2));
            let couvrants = self.indices(|i| self.surveille(i, &d1.id, &["occupied"]) && self.surveille(i, &d2.id, &["occupied"]));
            let mut b = Besoin::new(
                format!("passage:{z1}:{z2}"),
                "Éclairage",
                format!("Passage éclairé : {} ↔ {}", self.nom_zone(z1), self.nom_zone(z2)),
                format!(
                    "{} et {} se suivent : une lampe de chaque côté s'allume dès que l'un des deux voit quelqu'un, en montant comme en descendant.",
                    self.nom(d1),
                    self.nom(d2)
                ),
                "possible",
            );
            b.modele = Some("passage");
            b.objets = BTreeMap::from([("detecteur1".into(), d1.id.clone()), ("detecteur2".into(), d2.id.clone())]);
            b.appareils = vec![d1.id.clone(), d2.id.clone()];
            for (role, l) in [("lampe1", l1.first()), ("lampe2", l2.first())] {
                if let Some(l) = l {
                    b.objets.insert(role.into(), l.id.clone());
                    b.appareils.push(l.id.clone());
                }
            }
            let sans: Vec<String> = [(z1, &l1), (z2, &l2)].iter().filter(|(_, l)| l.is_empty()).map(|(z, _)| self.nom_zone(z)).collect();
            if !sans.is_empty() {
                b.etat = "a_preciser";
                b.detail = Some(format!(
                    "aucune lampe commandable dans {} : choisir les lampes à la création, ou les affecter dans la page Lieux",
                    sans.join(" ni ")
                ));
            }
            b.lieu = Some(z1.into());
            b.couvrants = couvrants;
            self.ajouter(b);
        }

        // Extinction à heure fixe : un automatisme à déclencheur horaire qui commande les lampes
        // d'une zone ou d'un étage la couvre.
        let mut par_etage: BTreeMap<&str, usize> = BTreeMap::new();
        for o in self.catalogue.values().filter(|o| o.genre == "lampe" && self.commandable(o)) {
            if let (_, Some(e)) = self.lieux.lieu_de(&o.id) {
                *par_etage.entry(e).or_default() += 1;
            }
        }
        if let Some((etage, _)) = par_etage.iter().max_by_key(|(e, n)| (**n, std::cmp::Reverse(**e))) {
            let couvrants = self.indices(|i| {
                let a = &self.auts[i];
                a.meta.declencheurs.iter().any(|d| matches!(d, Declencheur::Heure { .. })) && commande_groupe_lampes(a.contenu)
            });
            let mut b = Besoin::new(
                "extinction-lampes".into(),
                "Éclairage",
                "Extinction des lampes à heure fixe".into(),
                format!("{} lampes commandables ; aucune extinction à heure fixe.", par_etage.values().sum::<usize>()),
                "possible",
            );
            b.detail = Some("choisir l'étage ou la pièce, puis l'heure dans l'éditeur (23:30 par défaut)".into());
            b.modele = Some("extinction");
            b.reglages = Some(json!({"zone": etage}));
            b.couvrants = couvrants;
            self.ajouter(b);
        }

        let chambres: Vec<&Objet> = self
            .zones_occupees()
            .into_iter()
            .filter(|z| z.contains("chambre"))
            .flat_map(|z| self.lampes(z))
            .collect();
        if !chambres.is_empty() {
            let mut b = Besoin::new(
                "reveil-progressif".into(),
                "Éclairage",
                "Réveil progressif dans une chambre".into(),
                format!("Lampes de chambre : {}.", chambres.iter().map(|o| self.nom(o)).collect::<Vec<_>>().join(", ")),
                "a_preciser",
            );
            b.detail = Some("heures de réveil et paliers de luminosité à choisir".into());
            b.appareils = chambres.iter().map(|o| o.id.clone()).collect();
            self.ajouter(b);
        }
    }

    fn boutons(&mut self) {
        let boutons: Vec<&Objet> = self.catalogue.values().filter(|o| o.genre == "bouton").collect();
        for btn in boutons {
            let Some(zone) = self.zone(btn) else { continue };
            let lampes = self.lampes(zone);
            let Some(premiere) = lampes.first() else { continue };
            let refs = self.indices(|i| self.reference(i, &btn.id));
            if btn.est_molette_bilresa() {
                // Canaux couverts : (canal → automatismes) ; un déclencheur sans canal les couvre tous.
                let mut canaux: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
                for &i in &refs {
                    let a = &self.auts[i];
                    for d in &a.meta.declencheurs {
                        if let Declencheur::Evenement { objet, canal, .. } = d {
                            if a.meta.resoudre(objet).as_deref() == Some(btn.id.as_str()) {
                                for c in canal.map_or(vec![1, 2, 3], |c| vec![c]) {
                                    canaux.entry(c).or_default().push(i);
                                }
                            }
                        }
                    }
                }
                let c1 = canaux.get(&1).cloned().unwrap_or_default();
                if self.meilleure(&c1) == Couverture::Actif {
                    let libres: Vec<u64> = [2, 3].into_iter().filter(|c| self.meilleure(canaux.get(c).map_or(&[][..], |v| v)) != Couverture::Actif).collect();
                    if !libres.is_empty() {
                        let mut b = Besoin::new(
                            format!("molette-canaux:{}", btn.id),
                            "Boutons",
                            format!("{} : canal {} libre", self.nom(btn), libres.iter().map(u64::to_string).collect::<Vec<_>>().join(" et ")),
                            format!("Le canal 1 de {} est relié ; les autres canaux ne commandent rien.", self.nom(btn)),
                            "a_preciser",
                        );
                        b.detail = Some("scènes voulues (éteindre l'étage, mode nuit…) ou autre lampe".into());
                        b.modele = Some("molette-lampe");
                        b.objets = BTreeMap::from([("molette".into(), btn.id.clone()), ("lampe".into(), premiere.id.clone())]);
                        b.reglages = Some(json!({"canal": libres[0]}));
                        b.lieu = Some(zone.into());
                        b.appareils = vec![btn.id.clone()];
                        b.couvrants = libres.iter().flat_map(|c| canaux.get(c).cloned().unwrap_or_default()).collect();
                        self.ajouter(b);
                    }
                    continue;
                }
                // Lampe déjà choisie par un brouillon ou un automatisme inactif, sinon la première.
                let lampe = c1
                    .iter()
                    .find_map(|&i| self.auts[i].meta.objets.values().find(|v| lampes.iter().any(|l| &l.id == *v)).cloned())
                    .unwrap_or_else(|| premiere.id.clone());
                let nom_lampe = self.catalogue.get(&lampe).map_or(lampe.clone(), |o| self.nom(o));
                let mut b = Besoin::new(
                    format!("molette-lampe:{}", btn.id),
                    "Boutons",
                    format!("{}, canal 1 → {}", self.nom(btn), nom_lampe),
                    format!("{} et {} sont dans la même pièce ; la molette ne commande rien.", self.nom(btn), nom_lampe),
                    "possible",
                );
                b.modele = Some("molette-lampe");
                b.objets = BTreeMap::from([("molette".into(), btn.id.clone()), ("lampe".into(), lampe.clone())]);
                b.reglages = Some(json!({"canal": 1}));
                b.lieu = Some(zone.into());
                b.appareils = vec![btn.id.clone(), lampe];
                b.couvrants = c1;
                self.ajouter(b);
            } else {
                let mut b = Besoin::new(
                    format!("bouton-lampe:{}", btn.id),
                    "Boutons",
                    format!("{} → {}", self.nom(btn), self.nom(premiere)),
                    format!("{} et {} sont dans la même pièce ; le bouton ne commande rien.", self.nom(btn), self.nom(premiere)),
                    "possible",
                );
                b.modele = Some("bouton-lampe");
                b.objets = BTreeMap::from([("bouton".into(), btn.id.clone()), ("lampe".into(), premiere.id.clone())]);
                b.lieu = Some(zone.into());
                b.appareils = vec![btn.id.clone(), premiere.id.clone()];
                b.couvrants = refs;
                self.ajouter(b);
            }
        }
    }

    /// Sonde d'une zone pour une clé : de préférence un objet dont le genre principal est
    /// `climat`.
    fn sonde(&self, zone: &str, cle: &str) -> Option<&'a Objet> {
        let mut s: Vec<&Objet> = self.dans_zone(zone).filter(|o| o.a_genre("climat") && o.valeurs.contains_key(cle)).collect();
        s.sort_by_key(|o| (o.genre != "climat", o.id.clone()));
        s.first().copied()
    }

    fn confort(&mut self) {
        for zone in self.zones_occupees() {
            for (cle, modele, titre, etat, detail) in [
                ("temperature_c", "froid-nuit", "Trop froid la nuit", "possible", None),
                ("humidity_pct", "humidite", "Humidité élevée → « aérer »", "a_preciser", Some("seuil de 70 % pendant 30 min à confirmer")),
            ] {
                let Some(s) = self.sonde(zone, cle) else { continue };
                let sondes: Vec<String> = self.dans_zone(zone).filter(|o| o.valeurs.contains_key(cle)).map(|o| o.id.clone()).collect();
                let couvrants = self.indices(|i| sondes.iter().any(|id| self.surveille(i, id, &[cle])));
                let mut b = Besoin::new(
                    format!("{modele}:{zone}"),
                    "Confort",
                    format!("{titre} : {}", self.nom_zone(zone)),
                    format!("{} mesure {} ; aucun message n'est prévu.", self.nom(s), if cle == "temperature_c" { "la température" } else { "l'humidité" }),
                    etat,
                );
                b.detail = detail.map(str::to_string);
                b.modele = Some(modele);
                b.objets = BTreeMap::from([("sonde".into(), s.id.clone())]);
                b.lieu = Some(zone.into());
                b.appareils = vec![s.id.clone()];
                b.couvrants = couvrants;
                self.ajouter(b);
            }
            let portes: Vec<&Objet> = self.dans_zone(zone).filter(|o| o.source == "ble" && o.valeurs.contains_key("pitch")).collect();
            let clims: Vec<&Objet> = self.dans_zone(zone).filter(|o| o.genre == "climat" && o.id.starts_with("toshiba:")).collect();
            if let (Some(p), Some(c)) = (portes.first(), clims.first()) {
                let mut b = Besoin::new(
                    format!("porte-chauffage:{zone}"),
                    "Confort",
                    format!("Porte ouverte pendant le chauffage : {}", self.nom_zone(zone)),
                    format!("{} et {} sont dans la même pièce.", self.nom(p), self.nom(c)),
                    "en_essai",
                );
                b.detail = Some("porte ouverte déduite de l'orientation (angle porte fermée de chaque porte) ; capteurs encore en essai".into());
                b.lieu = Some(zone.into());
                b.appareils = vec![p.id.clone(), c.id.clone()];
                self.ajouter(b);
            }
        }
    }

    fn appareils(&mut self) {
        let prises: Vec<&Objet> = self
            .catalogue
            .values()
            .filter(|o| o.source == "matter" && o.genre == "prise" && !self.protege(o) && o.valeurs.contains_key("power_w"))
            .collect();
        for p in &prises {
            let couvrants = self.indices(|i| self.surveille(i, &p.id, &["power_w"]));
            let mut b = Besoin::new(
                format!("fin-cycle:{}", p.id),
                "Appareils",
                format!("Fin de cycle : {}", self.nom(p)),
                format!("{} mesure la puissance ; aucun message de fin de cycle.", self.nom(p)),
                "a_preciser",
            );
            b.detail = Some("seuils de marche (50 W) et de fin (3 W pendant 3 min) selon l'appareil branché".into());
            b.modele = Some("fin-cycle");
            b.objets = BTreeMap::from([("prise".into(), p.id.clone())]);
            b.lieu = self.zone(p).map(str::to_string);
            b.appareils = vec![p.id.clone()];
            b.couvrants = couvrants;
            self.ajouter(b);
        }

        let non_ess: Vec<&Objet> = self
            .catalogue
            .values()
            .filter(|o| self.lieux.non_essentiel(&o.id) && o.genre == "prise" && !crate::objets::est_depart(&o.id) && self.commandable(o) && !self.protege(o))
            .collect();
        if non_ess.is_empty() {
            let mut b = Besoin::new(
                "non-essentielles".into(),
                "Appareils",
                "Délestage et marche sur surplus solaire".into(),
                "Aucune prise n'est marquée non essentielle.".into(),
                "bloque",
            );
            b.detail = Some("cocher « Non essentielle » dans la fiche d'une prise (page Appareils)".into());
            self.ajouter(b);
            return;
        }
        let ids: Vec<String> = non_ess.iter().map(|o| o.id.clone()).collect();
        let noms = non_ess.iter().map(|o| self.nom(o)).collect::<Vec<_>>().join(", ");
        let mut objets: BTreeMap<String, String> =
            ids.iter().enumerate().map(|(n, id)| (format!("prise{}", n + 1), id.clone())).collect();
        let premier = |genre: &str, prefere: &str| -> Option<String> {
            if self.catalogue.contains_key(prefere) {
                return Some(prefere.to_string());
            }
            self.catalogue.values().find(|o| o.genre == genre).map(|o| o.id.clone())
        };
        let batterie = premier("batterie", "victron:smartshunt");
        let mppt = premier("solaire", "victron:mppt");
        let lit = |i: usize, genre: &str| self.auts[i].meta.objets.values().any(|v| self.catalogue.get(v).is_some_and(|o| o.genre == genre));

        let couvrants = self.indices(|i| ids.iter().any(|id| self.reference(i, id)) && lit(i, "batterie") && !lit(i, "solaire"));
        let mut b = Besoin::new(
            "delestage-nuit".into(),
            "Appareils",
            "Délestage la nuit sous un SOC".into(),
            format!("Prises non essentielles : {noms}."),
            if batterie.is_some() { "possible" } else { "bloque" },
        );
        b.detail = Some("seuil de 40 % entre 21:00 et 07:00, remise en marche à 08:00 (réglables dans l'éditeur)".into());
        b.modele = Some("delestage");
        if let Some(x) = &batterie {
            objets.insert("batterie".into(), x.clone());
        }
        b.objets = objets.clone();
        b.appareils = ids.clone();
        b.couvrants = couvrants;
        self.ajouter(b);

        let couvrants = self.indices(|i| ids.iter().any(|id| self.reference(i, id)) && lit(i, "solaire"));
        let mut b = Besoin::new(
            "surplus-solaire".into(),
            "Appareils",
            "Marche sur surplus solaire".into(),
            format!("Prises non essentielles : {noms}."),
            if batterie.is_some() && mppt.is_some() { "possible" } else { "bloque" },
        );
        b.detail = Some("batterie à 95 % et chargeurs bridés : une prise de plus toutes les 5 min ; arrêt sous 90 % ou en décharge".into());
        b.modele = Some("surplus");
        if let Some(x) = &mppt {
            objets.insert("mppt".into(), x.clone());
        }
        b.objets = objets;
        b.appareils = ids.clone();
        b.couvrants = couvrants;
        self.ajouter(b);

        let mut b = Besoin::new(
            "veille".into(),
            "Appareils",
            "Veille anormale ou coupure de veille".into(),
            format!("Prises non essentielles : {noms}."),
            "a_preciser",
        );
        b.detail = Some("seuil de veille selon l'appareil branché".into());
        b.appareils = ids;
        self.ajouter(b);
    }

    /// Besoin de surveillance à plusieurs objets : ceux qu'un automatisme actif surveille déjà
    /// sont retirés ; ceux d'un brouillon en observation aussi, et le besoin passe « en
    /// observation » s'il ne reste rien.
    #[allow(clippy::too_many_arguments)]
    fn surveillance(&mut self, id: &str, titre: &str, raison: &str, modele: &'static str, candidats: Vec<&Objet>, cles: &[&str], declencheur: impl Fn(&Objet, &str) -> Value) {
        let mut libres = Vec::new();
        let mut couvrants = Vec::new();
        let mut en_obs = false;
        for o in candidats {
            let c = self.indices(|i| self.surveille(i, &o.id, cles));
            match self.meilleure(&c) {
                Couverture::Actif => continue,
                Couverture::Observation => en_obs = true,
                _ => libres.push(o),
            }
            couvrants.extend(c);
        }
        couvrants.sort();
        couvrants.dedup();
        if libres.is_empty() && !en_obs {
            return;
        }
        let mut b = Besoin::new(id.into(), "Surveillance", titre.into(), raison.into(), "possible");
        if libres.is_empty() {
            b.etat = "en_observation";
            b.couvrants = couvrants;
        } else {
            // Des objets restent libres : le besoin n'est pas réduit au brouillon en cours.
            b.couvrants = couvrants.into_iter().filter(|&i| self.auts[i].meta.etat != Etat::Observation).collect();
        }
        b.modele = Some(modele);
        let mut decl = Vec::new();
        for (n, o) in libres.iter().enumerate() {
            let role = format!("capteur{}", n + 1);
            decl.push(declencheur(o, &role));
            b.objets.insert(role, o.id.clone());
        }
        b.declencheurs = Some(decl);
        b.appareils = libres.iter().map(|o| o.id.clone()).collect();
        if b.etat == "en_observation" {
            // Rien à créer : le brouillon couvre tout.
            b.modele = None;
            b.objets.clear();
            b.declencheurs = None;
        }
        let n = b.appareils.len();
        if n > 0 {
            b.raison = format!("{raison} ({n} appareil{})", if n > 1 { "s" } else { "" });
        }
        self.ajouter(b);
    }

    /// Détecteurs de fumée, de CO et d'eau : message, annonce, et pour la fumée lumières et
    /// arrêt des climatiseurs. Un détecteur neuf non suivi par une règle active redevient un besoin.
    fn alarmes(&mut self) {
        let clims: Vec<&Objet> = self.catalogue.values().filter(|o| crate::objets::est_clim(&o.id)).collect();
        let enceinte = self.catalogue.values().find(|o| o.genre == crate::musique::GENRE);
        for (id, titre, modele, genre, cles) in [
            ("detecteurs-fumee", "Fumée ou monoxyde de carbone : alerte", "alarme-fumee", "fumee", &["smoke", "co"][..]),
            ("detecteurs-fuite", "Fuite d'eau ou gel : alerte", "alarme-fuite", "fuite", &["leak", "freeze"][..]),
        ] {
            let det: Vec<&Objet> = self.catalogue.values().filter(|o| o.a_genre(genre)).collect();
            if det.is_empty() {
                continue;
            }
            // Couvert seulement si tous les détecteurs le sont : une règle à qui il en manque un
            // ne fait pas disparaître le besoin.
            let couvrants = self.indices(|i| det.iter().all(|o| self.surveille(i, &o.id, cles)));
            let n = det.len();
            let mut b = Besoin::new(id.into(), "Sécurité", titre.into(), format!("{n} détecteur{} en place.", if n > 1 { "s" } else { "" }), "possible");
            b.modele = Some(modele);
            let mut decl = Vec::new();
            for (k, o) in det.iter().enumerate() {
                let role = format!("capteur{}", k + 1);
                for cle in cles.iter().filter(|c| o.valeurs.contains_key(**c)) {
                    for egal in [true, false] {
                        decl.push(json!({"type": "etat", "objet": role, "cle": cle, "egal": egal}));
                    }
                }
                if o.valeurs.contains_key("testing") {
                    decl.push(json!({"type": "etat", "objet": role, "cle": "testing", "egal": true}));
                }
                b.objets.insert(role, o.id.clone());
            }
            b.declencheurs = Some(decl);
            if let Some(e) = enceinte {
                b.objets.insert("enceinte".into(), e.id.clone());
            }
            if genre == "fumee" {
                b.objets.extend(clims.iter().enumerate().map(|(k, o)| (format!("clim{}", k + 1), o.id.clone())));
            }
            b.appareils = det.iter().map(|o| o.id.clone()).collect();
            b.couvrants = couvrants;
            self.ajouter(b);
        }
    }

    fn surveillances(&mut self) {
        let matter: Vec<&Objet> = self.catalogue.values().filter(|o| o.source == "matter" && !self.protege(o)).collect();
        self.surveillance(
            "injoignables",
            "Appareils Matter injoignables plus de 30 min",
            "Aucun message quand une lampe, un détecteur, un bouton ou une prise devient injoignable",
            "injoignable",
            matter,
            &["disponible"],
            |_, r| json!({"type": "etat", "objet": r, "cle": "disponible", "egal": false, "pendant_s": 1800}),
        );
        let piles: Vec<&Objet> = self
            .catalogue
            .values()
            .filter(|o| o.valeurs.contains_key("battery_pct") || o.valeurs.contains_key("battery_low"))
            .collect();
        self.surveillance(
            "piles-faibles",
            "Pile faible",
            "Aucun message quand la pile d'un capteur ou d'un bouton faiblit",
            "pile-faible",
            piles,
            &["battery_pct", "battery_low", "battery"],
            |o, r| {
                if o.valeurs.contains_key("battery_pct") {
                    json!({"type": "etat", "objet": r, "cle": "battery_pct", "en_dessous": 15})
                } else {
                    json!({"type": "etat", "objet": r, "cle": "battery_low", "egal": 1})
                }
            },
        );
        // Capteurs BLE : `disponible` reste vrai, seul l'âge de la dernière valeur dit s'il est
        // muet ; un automatisme du modèle « muet » les lit tous à intervalle.
        let ble: Vec<&Objet> = self.catalogue.values().filter(|o| o.source == "ble").collect();
        let mut libres = Vec::new();
        let mut couvrants = Vec::new();
        for o in &ble {
            let c = self.indices(|i| {
                self.reference(i, &o.id) && self.auts[i].meta.declencheurs.iter().any(|d| matches!(d, Declencheur::Intervalle { .. }))
            });
            if self.meilleure(&c) == Couverture::Actif {
                continue;
            }
            libres.push(*o);
            couvrants.extend(c);
        }
        if !libres.is_empty() {
            let mut b = Besoin::new(
                "ble-muets".into(),
                "Surveillance",
                "Capteurs BLE muets plus d'une heure".into(),
                format!("Aucun message quand un capteur BLE se tait ({} capteur{})", libres.len(), if libres.len() > 1 { "s" } else { "" }),
                "possible",
            );
            b.modele = Some("muet");
            b.objets = libres.iter().enumerate().map(|(n, o)| (format!("capteur{}", n + 1), o.id.clone())).collect();
            b.declencheurs = Some(vec![json!({"type": "intervalle", "secondes": 900})]);
            b.appareils = libres.iter().map(|o| o.id.clone()).collect();
            couvrants.sort();
            couvrants.dedup();
            b.couvrants = couvrants;
            self.ajouter(b);
        }
    }

    fn presence(&mut self) {
        let det: Vec<&Objet> = self.catalogue.values().filter(|o| o.genre == "presence").collect();
        if det.len() < 2 {
            return;
        }
        // Un automatisme « maison vide » suit la plupart des détecteurs (pas une pièce à deux
        // détecteurs comme presence-sdb2).
        let minimum = det.len().div_ceil(2).max(3);
        let couvrants = self.indices(|i| det.iter().filter(|o| self.surveille(i, &o.id, &["occupied"])).count() >= minimum);
        let mut b = Besoin::new(
            "maison-vide".into(),
            "Présence",
            "Maison vide depuis plusieurs heures".into(),
            format!("{} détecteurs de présence.", det.len()),
            "a_preciser",
        );
        b.detail = Some("message après 2 h sans présence (durée à changer dans le graphe) ; mode éco à choisir".into());
        b.modele = Some("maison-vide");
        let mut decl = Vec::new();
        for (n, o) in det.iter().enumerate() {
            let role = format!("capteur{}", n + 1);
            decl.push(json!({"type": "etat", "objet": role, "cle": "occupied", "egal": true}));
            b.objets.insert(role, o.id.clone());
        }
        decl.push(json!({"type": "intervalle", "secondes": 900}));
        b.declencheurs = Some(decl);
        b.appareils = det.iter().map(|o| o.id.clone()).collect();
        b.couvrants = couvrants;
        self.ajouter(b);
    }
}

/// Le graphe commande-t-il un groupe de lampes (`zone` + `genre` = `lampe`) ?
fn commande_groupe_lampes(contenu: &Value) -> bool {
    contenu.get("nodes").and_then(Value::as_array).is_some_and(|n| {
        n.iter().any(|x| {
            let c = &x["content"];
            c["kind"] == "appareil.commande" && c["config"]["genre"] == "lampe" && c["config"]["zone"].is_string()
        })
    })
}

pub fn calculer(catalogue: &Catalogue, lieux: &Lieux, controle: &Controle, auts: &[AutVue]) -> Vec<Value> {
    let mut c = Calcul { catalogue, lieux, controle, auts, sortie: Vec::new() };
    c.eclairage();
    c.boutons();
    c.confort();
    c.appareils();
    c.alarmes();
    c.surveillances();
    c.presence();
    let rang = |v: &Value, k: &str, l: &[&str]| l.iter().position(|x| v[k] == *x).unwrap_or(l.len());
    c.sortie.sort_by(|a, b| {
        (rang(a, "famille", &FAMILLES), rang(a, "etat", &ETATS), a["titre"].as_str())
            .cmp(&(rang(b, "famille", &FAMILLES), rang(b, "etat", &ETATS), b["titre"].as_str()))
    });
    c.sortie
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automatisme::analyser;
    use serde_json::Map;

    fn objet(id: &str, nom: &str, genre: &str, source: &'static str, valeurs: Value) -> Objet {
        Objet {
            id: id.into(),
            nom: nom.into(),
            genre: genre.into(),
            genres: vec![genre.into()],
            source,
            disponible: true,
            valeurs: valeurs.as_object().cloned().unwrap_or_else(Map::new),
            maj_s: 0,
            vendor_id: None,
            product_id: None,
            autorise: None,
        }
    }

    fn maison() -> (Catalogue, Lieux, Controle) {
        let mut c = Catalogue::new();
        let mut ajouter = |o: Objet| {
            c.insert(o.id.clone(), o);
        };
        ajouter(objet("matter:9", "Présence-chambre", "presence", "matter", json!({"occupied": false, "battery_pct": 80})));
        ajouter(objet("matter:26", "Lampe chambre", "lampe", "matter", json!({"on": false})));
        ajouter(objet("matter:16", "Présence-sdb", "presence", "matter", json!({"occupied": false, "battery_pct": 90})));
        ajouter(objet("matter:18", "Lampe sdb", "lampe", "matter", json!({"on": false})));
        let mut molette = objet("matter:28", "B2", "bouton", "matter", json!({"battery_pct": 70}));
        molette.vendor_id = Some(0x117C);
        molette.product_id = Some(0x8000);
        ajouter(molette);
        ajouter(objet("matter:31", "Temperature-31", "climat", "matter", json!({"temperature_c": 14.0, "humidity_pct": 60})));
        ajouter(objet("matter:22", "P1", "prise", "matter", json!({"on": true, "power_w": 40})));
        ajouter(objet("matter:8", "Frigo", "prise", "matter", json!({"on": true, "power_w": 90})));
        ajouter(objet("ble:essai-porte", "Capteur de porte", "capteur", "ble", json!({"pitch": 1.0, "battery_low": 0})));
        ajouter(objet("toshiba:Shorai-31", "Shorai-31", "climat", "config", json!({"power": true})));
        ajouter(objet("victron:smartshunt", "SmartShunt", "batterie", "config", json!({"soc_pct": 80})));
        ajouter(objet("victron:mppt", "MPPT", "solaire", "config", json!({"bridees": 0})));
        let lieux: Lieux = serde_json::from_value(json!({
            "etages": [{"id": "etage-2", "nom": "Étage 2", "niveau": 2}, {"id": "etage-3", "nom": "Étage 3", "niveau": 3}],
            "zones": [{"id": "etage-2-chambre", "nom": "Chambre", "etage": "etage-2"},
                      {"id": "etage-3-sdb", "nom": "Salle de bain", "etage": "etage-3"},
                      {"id": "etage-3-chambre-1", "nom": "Chambre 1", "etage": "etage-3"}],
            "affectations": {"matter:9": "etage-2-chambre", "matter:26": "etage-2-chambre", "matter:16": "etage-3-sdb",
                             "matter:18": "etage-3-sdb", "matter:28": "etage-3-sdb", "matter:31": "etage-3-chambre-1",
                             "ble:essai-porte": "etage-3-chambre-1", "toshiba:Shorai-31": "etage-3-chambre-1",
                             "matter:22": "etage-2-chambre"}
        }))
        .unwrap();
        let controle: Controle = toml::from_str(
            r#"proprietaire = ["matter:26", "matter:18", "matter:22", "matter:8"]
               proteges = ["matter:8"]"#,
        )
        .unwrap();
        (c, lieux, controle)
    }

    fn aut(etat: &str, objets: Value, declencheurs: Value) -> crate::automatisme::Automatisme {
        analyser(json!({
            "nodes": [{"id": "e", "type": "inputNode", "name": "E", "position": {"x": 0, "y": 0}, "content": {}},
                      {"id": "s", "type": "outputNode", "name": "S", "position": {"x": 200, "y": 0}, "content": {}}],
            "edges": [{"id": "e1", "type": "edge", "sourceId": "e", "targetId": "s"}],
            "santuario": {"id": format!("essai-{}", objets.as_object().unwrap().len()), "nom": "essai", "etat": etat,
                          "objets": objets, "declencheurs": declencheurs}
        }))
        .unwrap()
    }

    fn calcul(auts: &[crate::automatisme::Automatisme], lieux: &Lieux) -> Vec<Value> {
        let (c, _, controle) = maison();
        let vues: Vec<AutVue> = auts.iter().map(|a| AutVue { meta: &a.meta, genre: a.genre, contenu: &a.contenu }).collect();
        calculer(&c, lieux, &controle, &vues)
    }

    fn trouver<'v>(b: &'v [Value], id: &str) -> Option<&'v Value> {
        b.iter().find(|x| x["id"] == id)
    }

    #[test]
    fn presence_lampe_dans_la_meme_piece() {
        let (_, lieux, _) = maison();
        let b = calcul(&[], &lieux);
        let x = trouver(&b, "presence-lampe:matter:26").expect("besoin chambre");
        assert_eq!((x["etat"].as_str(), x["modele"].as_str()), (Some("possible"), Some("presence-lampe")));
        assert_eq!(x["objets"], json!({"presence": "matter:9", "lampe": "matter:26"}));
        assert_eq!(x["titre"], "Présence → lampe : Chambre, Étage 2");
    }

    #[test]
    fn passage_entre_deux_escaliers_qui_se_suivent() {
        let (mut c, lieux, _) = maison();
        for (id, nom) in [("matter:14", "Présence-escalier-1"), ("matter:4", "Présence-escalier-2"), ("matter:17", "Présence-couloir-3")] {
            c.insert(id.into(), objet(id, nom, "presence", "matter", json!({"occupied": false})));
        }
        c.insert("matter:40".into(), objet("matter:40", "Lampe escalier 1", "lampe", "matter", json!({"on": false})));
        let mut l = serde_json::to_value(&lieux).unwrap();
        for n in 1..=3 {
            l["zones"].as_array_mut().unwrap().push(json!({"id": format!("escalier-{n}"), "nom": format!("Escalier {n}"), "genre": "exterieur"}));
        }
        for (o, z) in [("matter:14", "escalier-1"), ("matter:4", "escalier-2"), ("matter:17", "escalier-3"), ("matter:40", "escalier-1")] {
            l["affectations"][o] = json!(z);
        }
        let lieux: Lieux = serde_json::from_value(l).unwrap();
        let controle: Controle = toml::from_str(r#"proprietaire = ["matter:26", "matter:18", "matter:22", "matter:40"]"#).unwrap();
        let suit = aut("actif", json!({"d1": "matter:14", "d2": "matter:4"}),
            json!([{"type": "etat", "objet": "d1", "cle": "occupied", "egal": true}, {"type": "etat", "objet": "d2", "cle": "occupied", "egal": true}]));
        let vues = |auts: &[&crate::automatisme::Automatisme]| -> Vec<Value> {
            let v: Vec<AutVue> = auts.iter().map(|a| AutVue { meta: &a.meta, genre: a.genre, contenu: &a.contenu }).collect();
            calculer(&c, &lieux, &controle, &v)
        };
        let b = vues(&[]);
        let x = trouver(&b, "passage:escalier-1:escalier-2").expect("passage 1-2");
        assert_eq!((x["etat"].as_str(), x["modele"].as_str()), (Some("a_preciser"), Some("passage")));
        assert_eq!(x["objets"], json!({"detecteur1": "matter:14", "detecteur2": "matter:4", "lampe1": "matter:40"}));
        assert!(x["detail"].as_str().unwrap().contains("Escalier 2"));
        assert!(trouver(&b, "passage:escalier-2:escalier-3").is_some());
        assert!(trouver(&b, "passage:escalier-1:escalier-3").is_none());
        // Deux détecteurs suivis : le passage est couvert, la maison vide ne l'est pas.
        let b = vues(&[&suit]);
        assert!(trouver(&b, "passage:escalier-1:escalier-2").is_none());
        assert!(trouver(&b, "passage:escalier-2:escalier-3").is_some());
        assert!(trouver(&b, "maison-vide").is_some());
    }

    #[test]
    fn couvert_par_un_actif_disparait_par_un_brouillon_reste_en_observation() {
        let (_, lieux, _) = maison();
        let actif = aut("actif", json!({"presence": "matter:9", "lampe": "matter:26"}), json!([]));
        let obs = aut("observation", json!({"p": "matter:16", "l": "matter:18", "x": "matter:31"}), json!([]));
        let b = calcul(&[actif, obs], &lieux);
        assert!(trouver(&b, "presence-lampe:matter:26").is_none());
        let x = trouver(&b, "presence-lampe:matter:18").unwrap();
        assert_eq!(x["etat"], "en_observation");
        assert_eq!(x["couvert_par"][0]["etat"], "observation");
    }

    #[test]
    fn molette_canal_1_puis_canaux_libres() {
        let (_, lieux, _) = maison();
        let b = calcul(&[], &lieux);
        let x = trouver(&b, "molette-lampe:matter:28").unwrap();
        assert_eq!(x["objets"], json!({"molette": "matter:28", "lampe": "matter:18"}));
        assert_eq!(x["reglages"], json!({"canal": 1}));
        let actif = aut("actif", json!({"molette": "matter:28", "lampe": "matter:18"}), json!([{"type": "evenement", "objet": "molette", "canal": 1}]));
        let b = calcul(&[actif], &lieux);
        assert!(trouver(&b, "molette-lampe:matter:28").is_none());
        let x = trouver(&b, "molette-canaux:matter:28").unwrap();
        assert_eq!((x["etat"].as_str(), x["reglages"]["canal"].as_u64()), (Some("a_preciser"), Some(2)));
    }

    #[test]
    fn prises_non_essentielles() {
        let (_, mut lieux, _) = maison();
        let b = calcul(&[], &lieux);
        assert_eq!(trouver(&b, "non-essentielles").unwrap()["etat"], "bloque");
        assert!(trouver(&b, "delestage-nuit").is_none());
        // La prise protégée n'entre jamais dans le délestage.
        lieux.non_essentiels = ["matter:22".to_string(), "matter:8".to_string()].into();
        let b = calcul(&[], &lieux);
        assert!(trouver(&b, "non-essentielles").is_none());
        let d = trouver(&b, "delestage-nuit").unwrap();
        assert_eq!(d["objets"], json!({"prise1": "matter:22", "batterie": "victron:smartshunt"}));
        let s = trouver(&b, "surplus-solaire").unwrap();
        assert_eq!(s["objets"], json!({"prise1": "matter:22", "batterie": "victron:smartshunt", "mppt": "victron:mppt"}));
        assert!(trouver(&b, "fin-cycle:matter:22").is_some());
        assert!(trouver(&b, "fin-cycle:matter:8").is_none());
    }

    #[test]
    fn surveillance_retire_les_objets_deja_surveilles() {
        let (_, lieux, _) = maison();
        let piles = aut(
            "observation",
            json!({"a": "matter:9", "b": "matter:16"}),
            json!([{"type": "etat", "objet": "a", "cle": "battery_pct", "en_dessous": 15},
                   {"type": "etat", "objet": "b", "cle": "battery_pct", "en_dessous": 15}]),
        );
        let b = calcul(&[piles], &lieux);
        let x = trouver(&b, "piles-faibles").unwrap();
        assert_eq!(x["etat"], "possible");
        assert_eq!(x["objets"], json!({"capteur1": "ble:essai-porte", "capteur2": "matter:28"}));
        assert_eq!(x["declencheurs"][0], json!({"type": "etat", "objet": "capteur1", "cle": "battery_low", "egal": 1}));
        assert_eq!(x["declencheurs"][1], json!({"type": "etat", "objet": "capteur2", "cle": "battery_pct", "en_dessous": 15}));
        let inj = trouver(&b, "injoignables").unwrap();
        assert!(inj["appareils"].as_array().unwrap().iter().all(|v| v != "matter:8"), "prise protégée exclue");
        assert_eq!(trouver(&b, "ble-muets").unwrap()["objets"], json!({"capteur1": "ble:essai-porte"}));
    }

    #[test]
    fn maison_vide_pas_couverte_par_une_piece() {
        let (mut c, lieux, controle) = maison();
        for n in [40, 41, 42] {
            let id = format!("matter:{n}");
            c.insert(id.clone(), objet(&id, "Présence", "presence", "matter", json!({"occupied": false})));
        }
        // 5 détecteurs : une pièce qui en suit 2 ne couvre pas, un automatisme qui en suit 3 couvre.
        let piece = aut("actif", json!({"a": "matter:9", "b": "matter:16"}),
            json!([{"type": "etat", "objet": "a", "cle": "occupied", "egal": true}, {"type": "etat", "objet": "b", "cle": "occupied", "egal": true}]));
        let maison = aut("actif", json!({"a": "matter:40", "b": "matter:41", "c": "matter:42"}),
            json!([{"type": "etat", "objet": "a", "cle": "occupied", "egal": false}, {"type": "etat", "objet": "b", "cle": "occupied", "egal": false},
                   {"type": "etat", "objet": "c", "cle": "occupied", "egal": false}]));
        let vues = |auts: &[&crate::automatisme::Automatisme]| -> Vec<Value> {
            let v: Vec<AutVue> = auts.iter().map(|a| AutVue { meta: &a.meta, genre: a.genre, contenu: &a.contenu }).collect();
            calculer(&c, &lieux, &controle, &v)
        };
        let b = vues(&[&piece]);
        let x = trouver(&b, "maison-vide").expect("maison vide");
        assert_eq!(x["modele"], "maison-vide");
        // Un rôle par détecteur (5), un déclencheur de présence chacun, plus l'intervalle.
        assert_eq!(x["objets"].as_object().unwrap().len(), 5);
        assert_eq!(x["declencheurs"].as_array().unwrap().len(), 6);
        assert_eq!(x["declencheurs"][5], json!({"type": "intervalle", "secondes": 900}));
        assert!(trouver(&vues(&[&piece, &maison]), "maison-vide").is_none());
    }

    #[test]
    fn confort_et_portes() {
        let (_, lieux, _) = maison();
        let b = calcul(&[], &lieux);
        assert_eq!(trouver(&b, "froid-nuit:etage-3-chambre-1").unwrap()["objets"], json!({"sonde": "matter:31"}));
        assert_eq!(trouver(&b, "humidite:etage-3-chambre-1").unwrap()["etat"], "a_preciser");
        let p = trouver(&b, "porte-chauffage:etage-3-chambre-1").unwrap();
        assert_eq!(p["etat"], "en_essai");
        assert!(p.get("modele").is_none());
    }

    /// Les modèles proposés à la création (exemples/modele-*.json, graphes) réussissent leurs
    /// cas de test, et chaque modèle nommé par un besoin existe.
    #[tokio::test]
    async fn modeles_passent_leurs_tests() {
        let moteur = crate::moteur::Moteur::demarrer().unwrap();
        let dossier = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("exemples");
        let mut noms = Vec::new();
        for f in std::fs::read_dir(&dossier).unwrap().flatten() {
            let nom = f.file_name().to_string_lossy().to_string();
            // Avec les modèles, les automatismes livrés avec eux : musique, mode de la maison.
            let musical = nom.starts_with("annonce-") || nom == "molette-b2-musique.json" || nom == "mode-maison.json";
            let m = nom.strip_prefix("modele-").and_then(|n| n.strip_suffix(".json"));
            if m.is_none() && !musical {
                continue;
            }
            let a = analyser(serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap()).unwrap();
            noms.extend(m.map(String::from));
            if a.genre == Genre::Programme {
                continue;
            }
            let r = crate::runtime::tests(&moteur, &a).await;
            assert!(!r.is_empty(), "{nom} : aucun cas de test");
            assert!(r.iter().all(|t| t["ok"] == json!(true)), "{nom} : {r:?}");
        }
        // Modèles intégrés à la page (graphes construits par modeles.ts).
        noms.extend(["bouton-lampe", "molette-lampe"].map(String::from));
        let (_, mut lieux, _) = maison();
        lieux.non_essentiels = ["matter:22".to_string()].into();
        for b in calcul(&[], &lieux) {
            if let Some(m) = b["modele"].as_str() {
                assert!(noms.iter().any(|n| n == m), "modèle inconnu : {m}");
                assert!(crate::modeles::contenu(m).is_some(), "modèle non servi par /api/modeles : {m}");
            }
        }
    }

    #[test]
    fn un_detecteur_neuf_demande_son_alerte() {
        let (mut c, lieux, controle) = maison();
        for (id, nom, genre, v) in [
            ("matter:60", "Fumée cuisine", "fumee", json!({"smoke": false, "co": false, "testing": false})),
            ("matter:61", "Fumée chambre", "fumee", json!({"smoke": false, "testing": false})),
            ("matter:62", "Fuite chauffe-eau", "fuite", json!({"leak": false})),
            ("musique:enceinte", "Enceinte", "enceinte", json!({"lecture": false})),
        ] {
            c.insert(id.into(), objet(id, nom, genre, if id.starts_with("musique") { "musique" } else { "matter" }, v));
        }
        let calcul = |auts: &[crate::automatisme::Automatisme]| {
            let vues: Vec<AutVue> = auts.iter().map(|a| AutVue { meta: &a.meta, genre: a.genre, contenu: &a.contenu }).collect();
            calculer(&c, &lieux, &controle, &vues)
        };
        let b = calcul(&[]);
        let f = trouver(&b, "detecteurs-fumee").unwrap();
        assert_eq!((&f["modele"], &f["etat"]), (&json!("alarme-fumee"), &json!("possible")));
        assert_eq!(f["objets"], json!({"capteur1": "matter:60", "capteur2": "matter:61", "enceinte": "musique:enceinte", "clim1": "toshiba:Shorai-31"}));
        assert_eq!(f["declencheurs"].as_array().unwrap().len(), 5 + 3, "fumée, CO et essai ; fumée et essai");
        let e = trouver(&b, "detecteurs-fuite").unwrap();
        assert_eq!(e["objets"], json!({"capteur1": "matter:62", "enceinte": "musique:enceinte"}));
        // Une règle active à qui il manque un détecteur ne suffit pas.
        let partielle = aut("actif", json!({"a": "matter:60"}), json!([{"type": "etat", "objet": "a", "cle": "smoke", "egal": true}]));
        assert!(trouver(&calcul(&[partielle]), "detecteurs-fumee").is_some());
        let entiere = aut("actif", json!({"a": "matter:60", "b": "matter:61"}), json!([{"type": "etat", "objet": "a", "cle": "smoke", "egal": true}, {"type": "etat", "objet": "b", "cle": "smoke", "egal": true}]));
        assert!(trouver(&calcul(&[entiere]), "detecteurs-fumee").is_none());
    }

    #[test]
    fn extinction_couverte_par_un_graphe_horaire_de_groupe() {
        let (_, lieux, _) = maison();
        assert_eq!(trouver(&calcul(&[], &lieux), "extinction-lampes").unwrap()["reglages"], json!({"zone": "etage-2"}));
        let mut f: Value = serde_json::from_str(include_str!("../exemples/modele-extinction.json")).unwrap();
        f["santuario"]["etat"] = json!("actif");
        let a = analyser(f).unwrap();
        assert!(trouver(&calcul(&[a], &lieux), "extinction-lampes").is_none());
    }
}
