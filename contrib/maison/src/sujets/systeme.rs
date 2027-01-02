//! Sujet `systeme` (docs/dashboards/ecrans/11-systeme.md, 02-donnees.md § 8) : le Pi5, les services, les réseaux radio.
//! Rien n'est supposé en marche : un service sans preuve ne figure pas, et celui qu'on ne voit qu'à travers un service
//! muet est « inconnu », pas en panne. Aucune adresse, aucun identifiant de routeur ne passe.

use serde_json::{json, Value};

use super::{frais, texte, vieux, Amonts};
use crate::amont::Source;
use crate::config::Config;
use crate::releves::ROUTES;
use crate::synthese::{capitale, en_lettres, entier};

/// Ce qui montre qu'un service vit.
enum Preuve {
    /// Il répond à nos relevés.
    Source(Source),
    /// home-rules relaie sa réponse sur cette route.
    Relais(&'static str),
    /// daly-bms-server suit cette passerelle.
    Passerelle(&'static str),
    /// Il a émis un plan il y a moins de 2 h.
    Plan,
    /// Noms suivis par le moniteur du Pi5.
    Moniteur(&'static [&'static str]),
}

/// Ordre d'affichage ; noms en clair dans `[maison.services]`.
const SERVICES: &[(&str, Preuve)] = &[
    ("daly-bms-server", Preuve::Source(Source::Daly)),
    ("home-rules", Preuve::Source(Source::HomeRules)),
    ("energy-manager", Preuve::Source(Source::EnergyManager)),
    ("matter-gateway", Preuve::Passerelle("matter")),
    ("ble-gateway", Preuve::Passerelle("ble")),
    ("santuario-planificateur", Preuve::Plan),
    ("santuario-collecteur", Preuve::Relais("memoire")),
    ("santuario-musique", Preuve::Relais("lecteur")),
    ("santuario-radars", Preuve::Source(Source::Radars)),
    ("mosquitto", Preuve::Moniteur(&["mosquitto", "mosquitto-broker"])),
    ("venus-mqtt", Preuve::Moniteur(&["venus-mqtt"])),
    ("go2rtc", Preuve::Moniteur(&["go2rtc"])),
    ("remootio-mqtt-rs", Preuve::Moniteur(&["remootio-mqtt-rs"])),
    ("santuario-mcp", Preuve::Moniteur(&["santuario-mcp"])),
    ("smbd", Preuve::Moniteur(&["smbd"])),
    ("grafana-server", Preuve::Moniteur(&["grafana-server"])),
    ("nginx", Preuve::Moniteur(&["nginx"])),
    ("chrony", Preuve::Moniteur(&["chrony"])),
];

type Etat = (&'static str, Option<i64>);
const INCONNU: Etat = ("inconnu", None);
const fn selon(vit: bool, vu: Option<i64>) -> Etat {
    (if vit { "repond" } else { "muet" }, vu)
}

/// État du service et dernière fois où il a donné signe de vie ; `None` : aucune preuve, il ne figure pas.
fn etat(a: &Amonts, p: &Preuve, maintenant: i64) -> Option<Etat> {
    let ts = |cle: &str| a.docs.get(cle).map(|d| d.ts);
    Some(match p {
        Preuve::Source(s) => match a.muettes.iter().find(|(x, _)| x == s) {
            Some((_, vu)) => selon(false, Some(*vu)),
            None => selon(true, Some(ROUTES.iter().filter(|r| r.source == *s).filter_map(|r| ts(r.cle)).max()?)),
        },
        Preuve::Relais(_) | Preuve::Plan if a.muette(Source::HomeRules) => INCONNU,
        Preuve::Passerelle(_) | Preuve::Moniteur(_) if a.muette(Source::Daly) => INCONNU,
        Preuve::Relais(cle) => match a.pannes.get(cle) {
            Some(vu) => selon(false, *vu),
            None => selon(true, Some(ts(cle)?)),
        },
        Preuve::Plan => {
            let emis = &a.json("plan")?["emis_ts"];
            selon(frais(emis, maintenant) && !a.pannes.contains_key("plan"), emis.as_i64().map(|t| t * 1000))
        }
        Preuve::Passerelle(cle) => {
            let g = a.json(cle)?.get("gateway")?;
            selon(g["status"] == "online", g["stats"]["at"].as_i64().map(|t| t * 1000))
        }
        Preuve::Moniteur(noms) => {
            let suivis: Vec<_> = ["services", "network_services"].iter().flat_map(|l| a.liste("moniteur", &format!("/monitor/{l}"))).filter(|s| noms.contains(&texte(s, "name"))).collect();
            if suivis.is_empty() {
                return None;
            }
            let vit = suivis.iter().all(|s| s["active"] == true);
            selon(vit, a.json("moniteur").filter(|_| vit).and_then(|m| vieux(&m["monitor"]["timestamp"], maintenant, 0).0))
        }
    })
}

/// Force du signal en mots, d'après le niveau reçu en dBm.
fn signal(dbm: &Value) -> &'static str {
    match dbm.as_f64() {
        Some(x) if x >= -65.0 => "signal bon",
        Some(x) if x >= -80.0 => "signal moyen",
        Some(_) => "signal faible",
        None => "",
    }
}

fn radio(a: &Amonts) -> Vec<Value> {
    let muette = a.muette(Source::Daly);
    let un = |nom: String, genre: &str, vit: bool, lieu: Option<&str>, detail: String, vu: Option<i64>| {
        json!({"nom": nom, "genre": genre, "etat": if muette { "inconnu" } else if vit { "repond" } else { "muet" }, "lieu": lieu, "detail": detail, "vu_ts": vu})
    };
    let secondes = |v: &Value| v.as_i64().map(|t| t * 1000);
    let mut l = vec![];
    if let Some(g) = a.json("matter").and_then(|m| m.get("gateway")) {
        let s = &g["stats"];
        let detail = s["available"].as_i64().zip(s["nodes"].as_i64()).map_or_else(String::new, |(n, t)| format!("{n} appareils sur {t}"));
        l.push(un("Appareils Matter".into(), "matter", g["status"] == "online", None, detail, secondes(&s["at"])));
    }
    for r in a.liste("matter", "/otbr") {
        l.push(un(texte(r, "name").into(), "thread", r["online"] == true, Some(texte(r, "location")).filter(|t| !t.is_empty()), String::new(), secondes(&r["last_ok"])));
    }
    for r in a.liste("ble", "/relays") {
        let (nom, vit) = (texte(r, "name"), r["status"] == "online");
        let nom = nom.rsplit('-').next().filter(|n| n.chars().all(|c| c.is_ascii_digit())).map_or_else(|| nom.to_string(), |n| format!("Relais {n}"));
        l.push(un(nom, "ble", vit, None, if vit { signal(&r["wifi_rssi"]).into() } else { String::new() }, vieux(&r["updated_at"], 0, 0).0));
    }
    l
}

/// « Tout fonctionne. », sinon la première chose qui ne va pas.
fn phrase(services: &[Value], radio: &[Value], pi5: &Value, nvme_absent: bool, sauvegardes: Option<String>) -> String {
    let muets: Vec<_> = services.iter().filter(|s| s["etat"] == "muet").collect();
    let radios = |genre: &str| radio.iter().filter(|r| r["genre"] == genre && r["etat"] == "muet").count();
    let dire = |n: usize, un: &str, des: &str| format!("{} {} plus.", capitale(&en_lettres(n, false)), if n == 1 { format!("{un} ne répond") } else { format!("{des} ne répondent") });
    let au_dela = |cle: &str, seuil: f64| pi5[cle].as_f64().filter(|x| *x > seuil);
    match (muets.as_slice(), radios("thread"), radios("ble")) {
        ([s], ..) => format!("« {} » ne répond plus.", texte(s, "nom")),
        ([_, _, ..], ..) => dire(muets.len(), "service", "services"),
        (_, n, _) if n > 0 => dire(n, "routeur Thread", "routeurs Thread"),
        (.., n) if n > 0 => dire(n, "relais Bluetooth", "relais Bluetooth"),
        _ if nvme_absent => "Le disque NVMe du Pi5 ne répond plus.".into(),
        _ => match (au_dela("disque_pct", 90.0), au_dela("nvme_pct", 90.0), au_dela("cpu_c", 80.0)) {
            (Some(x), ..) => format!("Le disque du Pi5 est plein à {} %.", entier(x)),
            (_, Some(x), _) => format!("Le disque NVMe du Pi5 est plein à {} %.", entier(x)),
            (.., Some(x)) => format!("Le Pi5 est trop chaud : {} °C.", entier(x)),
            _ => sauvegardes.unwrap_or_else(|| "Tout fonctionne.".into()),
        },
    }
}

pub fn construire(a: &Amonts, c: &Config, maintenant: i64) -> Option<Value> {
    let muette = a.muette(Source::Daly);
    if a.json("moniteur").is_none() && !muette {
        return None;
    }
    let vide = Value::Null;
    let x = a.json("moniteur").map_or(&vide, |m| &m["monitor"]);
    let nombre = |cle: &str| x[cle].as_f64().map(f64::round);
    let q = if x.is_null() { "absente" } else if muette || a.pannes.contains_key("moniteur") { "perimee" } else { "mesuree" };
    let nvme = x["disks"].as_array().into_iter().flatten().find(|d| d["mount"] == "/mnt/nvme");
    let pi5 = json!({
        "cpu_pct": nombre("cpu_percent"), "cpu_c": nombre("cpu_temp_c"), "memoire_pct": nombre("memory_percent"), "disque_pct": nombre("disk_percent"),
        "nvme_pct": nvme.filter(|d| d["mounted"] == true).and_then(|d| d["percent"].as_f64()).map(f64::round),
        "charge": x["load_avg"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(super::centieme).collect::<Vec<_>>(), "depuis_s": x["uptime_secs"].as_i64(), "q": q,
    });
    let services: Vec<Value> = SERVICES.iter().filter_map(|(id, p)| {
        let (etat, vu) = etat(a, p, maintenant)?;
        Some(json!({"nom": c.maison.services.get(*id).map_or(*id, String::as_str), "etat": etat, "vu_ts": vu}))
    }).collect();
    let radio = radio(a);
    let mut sauvegardes = a.json("sauvegardes").cloned().unwrap_or(Value::Null);
    if sauvegardes.is_object() {
        sauvegardes["libre_octets"] = json!(nvme.and_then(|d| d["free_gb"].as_f64()).map(|g| (g * 1e9) as i64));
    }
    let dite = crate::sauvegardes::phrase(&sauvegardes, maintenant);
    Some(json!({"phrase": phrase(&services, &radio, &pi5, nvme.is_some_and(|d| d["mounted"] == false), dite), "pi5": pi5, "services": services, "radio": radio, "sauvegardes": sauvegardes, "reseau": a.json("reseau"), "appareils": super::derives::appareils(a, maintenant)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sujets::contrat::jeu;

    fn lire(a: &Amonts, t: i64) -> Value {
        construire(a, &crate::config::essai(), t).unwrap()
    }
    fn etats(d: &Value, l: &str) -> Vec<String> {
        d[l].as_array().unwrap().iter().map(|s| format!("{} {}", s["nom"].as_str().unwrap(), s["etat"].as_str().unwrap())).collect()
    }

    #[test]
    fn tout_fonctionne() {
        let (a, t) = jeu("calme");
        let d = lire(&a, t);
        assert_eq!(d["phrase"], "Tout fonctionne.");
        assert_eq!(etats(&d, "services"), ["Mesures et alarmes repond", "Automatismes repond", "Règles d’énergie repond", "Appareils Matter repond", "Capteurs Bluetooth repond", "Plan d’énergie repond", "Mémoire des événements repond", "Musique repond", "Messagerie interne repond", "Boîtier Victron repond", "Vidéo des caméras repond", "Garage repond", "Accès de Claude repond", "Dossier partagé de musique repond", "Courbes Grafana repond", "Accès web repond", "Heure repond"]);
        assert_eq!(etats(&d, "radio"), ["Appareils Matter repond", "otbr-1 repond", "otbr-2 repond", "otbr-3 repond", "otbr-4 repond", "Relais 1 repond", "Relais 2 repond", "Relais 3 repond", "Relais 4 repond"]);
        assert_eq!((&d["radio"][1]["lieu"], &d["radio"][3]["lieu"], &d["radio"][0]["detail"], &d["radio"][5]["detail"]), (&json!("RDC"), &Value::Null, &json!("25 appareils sur 30"), &json!("signal bon")));
        assert!(d["services"].as_array().unwrap().iter().all(|s| s["vu_ts"].as_i64().is_some_and(|x| x <= t && t - x < 7_200_000)), "{}", d["services"]);
    }

    #[test]
    fn un_service_se_tait() {
        let (calme, t) = jeu("calme");
        // home-rules coupé : ceux qu'on ne voit qu'à travers lui sont inconnus, pas en panne.
        let mut a = calme.clone();
        a.muettes = vec![(Source::HomeRules, t - 60_000)];
        let d = lire(&a, t);
        assert_eq!((d["phrase"].as_str().unwrap(), &d["services"][1]["vu_ts"]), ("« Automatismes » ne répond plus.", &json!(t - 60_000)));
        assert_eq!(d["services"].as_array().unwrap().iter().filter(|s| s["etat"] == "inconnu").count(), 3);
        // Le service des mesures coupé : l'état du Pi5 est ancien, les radios inconnues.
        a.muettes = vec![(Source::Daly, t - 60_000)];
        let d = lire(&a, t);
        assert_eq!((d["phrase"].as_str().unwrap(), &d["pi5"]["q"]), ("« Mesures et alarmes » ne répond plus.", &json!("perimee")));
        assert!(d["radio"].as_array().unwrap().iter().all(|r| r["etat"] == "inconnu"));
        // La musique seule, derrière home-rules.
        let mut a = calme.clone();
        a.pannes.insert("lecteur", Some(t - 5_000));
        assert_eq!(lire(&a, t)["phrase"], "« Musique » ne répond plus.");
        a.pannes.insert("memoire", None);
        assert_eq!(lire(&a, t)["phrase"], "Deux services ne répondent plus.");
        // Rien encore reçu : pas de document.
        assert!(construire(&Amonts::default(), &crate::config::essai(), t).is_none());
    }

    #[test]
    fn radios_disque_et_chaleur() {
        let (mut a, t) = jeu("calme");
        let mettre = |a: &mut Amonts, cle: &'static str, chemin: &str, v: Value| {
            let mut j = a.docs[cle].json.clone();
            *j.pointer_mut(chemin).unwrap() = v;
            a.docs.insert(cle, std::sync::Arc::new(crate::sujets::Doc { json: j, ts: t }));
        };
        mettre(&mut a, "moniteur", "/monitor/cpu_temp_c", json!(81.2));
        assert_eq!(lire(&a, t)["phrase"], "Le Pi5 est trop chaud : 81 °C.");
        assert_eq!(lire(&a, t)["pi5"]["nvme_pct"], json!(52.0));
        mettre(&mut a, "moniteur", "/monitor/disks/1/percent", json!(93));
        assert_eq!(lire(&a, t)["phrase"], "Le disque NVMe du Pi5 est plein à 93 %.");
        mettre(&mut a, "moniteur", "/monitor/disks/1/mounted", json!(false));
        let d = lire(&a, t);
        assert_eq!((d["phrase"].as_str().unwrap(), &d["pi5"]["nvme_pct"]), ("Le disque NVMe du Pi5 ne répond plus.", &Value::Null));
        mettre(&mut a, "moniteur", "/monitor/disks/1/mounted", json!(true));
        mettre(&mut a, "moniteur", "/monitor/disks/1/percent", json!(52));
        mettre(&mut a, "moniteur", "/monitor/disk_percent", json!(91));
        assert_eq!(lire(&a, t)["phrase"], "Le disque du Pi5 est plein à 91 %.");
        mettre(&mut a, "ble", "/relays/1/status", json!("offline"));
        assert_eq!(lire(&a, t)["phrase"], "Un relais Bluetooth ne répond plus.");
        mettre(&mut a, "matter", "/otbr/0/online", json!(false));
        mettre(&mut a, "matter", "/otbr/2/online", json!(false));
        assert_eq!(lire(&a, t)["phrase"], "Deux routeurs Thread ne répondent plus.");
        mettre(&mut a, "moniteur", "/monitor/network_services/0/active", json!(false));
        let d = lire(&a, t);
        assert_eq!((d["phrase"].as_str().unwrap(), &d["services"][8]["vu_ts"]), ("« Messagerie interne » ne répond plus.", &Value::Null));
        assert_eq!([-50, -65, -66, -80, -81].map(|x| signal(&json!(x))), ["signal bon", "signal bon", "signal moyen", "signal moyen", "signal faible"]);
    }
}
