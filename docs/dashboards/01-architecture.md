# 01 — Architecture : le service `santuario-maison`

Ce document fixe le service qui alimente les tableaux de bord et le contrat entre ce service et
l'interface. Il se lit avant tout lot. Les données elles-mêmes (origine, formules, libellés) sont
dans [02-donnees.md](02-donnees.md).

**Références éprouvées** (compilées et testées) : à copier dans le projet, pas à réécrire.

| Fichier | Rôle | Destination |
|---|---|---|
| [reference/types.ts](reference/types.ts) | Forme de chaque sujet, des commandes et de leur suivi | `ui/src/types.ts` (structures Rust de mêmes noms) |
| [reference/direct.rs](reference/direct.rs) | Flux direct côté service, arrondis, abonnés | `src/direct.rs` |
| [reference/direct.ts](reference/direct.ts) + [test](reference/direct.test.mjs) | Flux direct côté page, reprise, onglet caché | `ui/src/direct.ts` |
| [reference/commande.ts](reference/commande.ts) + [test](reference/commande.test.mjs) | Commande côté page : demande, confirmation, échec, gestes regroupés | `ui/src/commande.ts` |
| [reference/crochets.ts](reference/crochets.ts) | Crochets React : valeurs, commandes, heure du Pi5, courbes | `ui/src/crochets.ts` |
| [reference/commandes.rs](reference/commandes.rs) | Commandes permises, protections, relecture attendue | `src/commandes.rs` |
| [reference/installer-maison.patch](reference/installer-maison.patch) | Service ajouté au script d'installation commun | `scripts/installer-binaire-pi5.sh` |
| [outils/reference_calculs.py](outils/reference_calculs.py) | Synthèse, flux, agrégats du jour : textes et nombres attendus | tests de `synthese.rs` et `energie.rs` |
| [outils/controle.py](outils/controle.py) | Vérifie sur la maison chaque source citée par les documents | à lancer avant chaque lot |

---

## 1. Rôle et principes

`santuario-maison` réunit ce que les services actuels publient déjà, le met en forme pour des
écrans, et transmet les commandes au service qui possède l'appareil. Il ne décide de rien : ni
règle, ni alarme, ni plan d'énergie.

```mermaid
flowchart LR
  subgraph Pi5
    D[daly-bms-server :8080] --> M[santuario-maison :8100]
    H[home-rules :8092] --> M
    E[energy-manager :8081] --> M
    B[(Mosquitto :1883)] -. réveil .-> M
    G[go2rtc, boucle locale] -. lot 9 .-> M
    M --> S[(maison.db)]
  end
  M == un flux direct par onglet ==> P[Navigateurs]
  P -- commandes --> M
```

1. **Rien d'existant n'est modifié.** Les pages, services, automatismes et sujets MQTT actuels
   restent tels quels. Si `santuario-maison` s'arrête, la maison ne perd que ces écrans.
2. **Une page ne parle qu'à `santuario-maison`** (même origine). Jamais directement au port 8080,
   8092 ou 9001. Seule exception : l'iframe du synoptique existant et les liens vers les pages
   actuelles.
3. **Le navigateur ne publie jamais en MQTT**, et le service n'y publie rien (seule exception
   prévue, une fois rempli le préalable de 05-cameras-portier.md § 6 : le garage et la gâche).
4. **Une valeur inconnue s'affiche « — », jamais 0.** Chaque valeur garde sa qualité (§ 5).
5. **Une commande est vraie quand l'appareil l'a relue**, pas quand elle est partie.
6. **Le calcul est dans le service, testé en Rust.** L'interface met en forme, elle ne déduit pas.
7. **Aucun identifiant matériel vers le navigateur ni dans le dépôt** : le service choisit les
   champs qu'il transmet (§ 6), il ne relaie jamais un document amont entier. Exceptions : l'état
   du lecteur de musique, qui n'en contient pas, et l'identifiant d'objet BLE du registre, utilisé
   comme clé sur le réseau local et jamais écrit dans le dépôt, un journal ou une capture.
8. **Le Pi5 passe avant les écrans** : service borné, prioritairement interruptible, sans travail
   de fond quand personne ne regarde.

## 2. Emplacements

| Quoi | Où |
|---|---|
| Sources | `contrib/maison/` (hors du workspace, `Cargo.lock` à part, comme `contrib/musique`) |
| Banc d'essai | `scripts/maison-bench/` |
| Travail | copie de travail `C:\Daly-maison`, branche `feat/maison` (jamais la branche de `C:\Daly-BMS-Rust`) |
| Binaire, unité, utilisateur | `/usr/local/bin/santuario-maison`, `santuario-maison.service`, `santuario-maison` |
| Configuration | `/etc/santuario-maison/config.toml` |
| Données | `/var/lib/santuario-maison/maison.db` |
| Interface | `/usr/local/share/santuario-maison/ui` |
| Plans et maquette | `/usr/local/share/santuario-maison/plans`, jamais dans le dépôt (ecrans/16-maquette.md) |
| Port | **8100** ; instance d'essai **8101** (8093 est réservé à celle de home-rules) |

```
contrib/maison/
  .gitattributes            * text eol=lf
  Cargo.toml  Cargo.lock  README.md  config.example.toml  config.dev.toml
  santuario-maison.service  santuario-maison.sysusers
  src/
    main.rs        démarrage, tâches, arrêt propre
    config.rs      lecture et contrôle de la configuration
    horloge.rs     heure du service, jours locaux (23, 24 ou 25 h)
    amont.rs       client HTTP des services actuels, délais, état de chaque source
    releves.rs     cadence de chaque sujet, réveil, rafraîchissement accéléré après une commande
    eveil.rs       abonnements MQTT (lecture seule) → sujet à relever
    sujets/        un fichier par sujet : fonction pure « documents amont → document du contrat »
      points.rs registre.rs ruban.rs alarmes.rs batteries.rs solaire.rs clim.rs eau.rs reseaux.rs
      plan.rs automatismes.rs musique.rs acces.rs cameras.rs systeme.rs meteo.rs radars.rs
      synthese.rs a_traiter.rs pieces.rs   l'Accueil et ses pastilles
      memoire.rs   derniers changements et débuts d'absence, que l'amont ne date pas
      contrat.rs   tests : champs de types.ts, aucun identifiant matériel, sur les jeux du banc
    synthese.rs    calculs purs : flux, énergie disponible, phrases, conseil (reference_calculs.py)
    energie.rs     flux, usages, agrégats journaliers
    historique.rs  courbes à la demande (lot 2)
    reglages.rs    réglages d'un programme (lot 4)
    pourquoi.rs    chaîne de décision mise en phrases (lot 5)   evenements.rs  journal de la maison (lot 5)
    journal.rs     derniers déclenchements (lot 6)              lecteur.rs     flux du lecteur, pochettes, bibliothèque
    direct.rs      (référence) flux vers les pages
    commandes.rs   (référence) traduction des commandes
    suivi.rs       envoi, relecture, journal des commandes
    cameras.rs     dernière image, directs relayés (lot 9)
    radars.rs      ajout, réglages et lectures des radars, transmis à santuario-radars (lot 14)
    plans.rs       plans et maquette, lus dans un dossier du Pi5 (lot 15)
    https.rs       adresse sécurisée (lot 10)
    notifications.rs webpush.rs   alarmes critiques vers les téléphones (lot 10)
    preferences.rs base.rs web.rs
  https/certificat.sh   go2rtc/
  ui/
    index.html  package.json  package-lock.json  tsconfig.json  vite.config.ts  contrat.json (engendré)
    scripts/       contrat.mjs budget.mjs
    public/        manifest.webmanifest, icônes, service-worker.js, hors-ligne.html, hors-ligne.js
    src/main.tsx  App.tsx  routes.ts  types.ts  direct.ts  commande.ts  crochets.ts  api.ts  format.ts
    src/styles/    jetons.css base.css structure.css composants.css ecrans.css
    src/composants/  src/dessins/  src/ecrans/
```

## 3. Dépendances

**Rust** (versions déjà utilisées dans le dépôt) : `tokio` 1, `axum` 0.8 (`http1`, `json`, `tokio`,
`query`), `reqwest` 0.12 (`rustls-tls`, `json`, `stream`, sans défauts), `rumqttc` 0.25 (sans
défauts), `rusqlite` 0.31 `bundled`, `tower-http` ≥ 0.6.8 (`fs`, `compression-gzip`,
avec `tower` 0.5 `util`), `chrono` 0.4 (`clock`, `std`, `serde`), `serde`, `serde_json`, `toml` 0.8, `tracing`,
`tracing-subscriber`, `anyhow`, `futures-util` 0.3, `tokio-rustls` 0.26, `rustls-pki-types` 1, `ring` 0.17, `base64` 0.22 (déjà
amenés par `reqwest` : rien de plus à compiler), `socle = { path = "../../crates/socle" }`.
`rust-version = "1.88"`, `[workspace]` vide, profil `release` de `contrib/musique/Cargo.toml`.

**Interface** : `react` et `react-dom` 18.3.1, `echarts` 5.5.0 (chargé à la demande, lot 2),
`three` 0.188.0 (chargé à la demande, lot 15),
`lucide-react` 1.96.0, `@radix-ui/react-dialog` 1.3.8, `-slider` 1.7.3, `-tabs` 1.2.8,
`-tooltip` 1.5.3 ; développement : `vite` 8.4.4, `typescript` 5.9.3, `@vitejs/plugin-react` 6.3.1,
`@types/three` 0.188.0, `@types/react` 18.3.18, `@types/react-dom` 18.3.5, `vitest` 5.1.2. Rien d'autre : pas
d'antd, de routeur, de gestionnaire d'état ni de bibliothèque CSS. Versions exactes dans
`package.json` (sans `^`).

## 4. Configuration

`config.example.toml`, embarqué dans le binaire, donne toutes les valeurs par défaut ; le fichier passé en
argument ne contient que ce qui diffère (une table se complète, toute autre valeur remplace) :

```toml
[http]
ecoute = "0.0.0.0:8100"
ui = "/usr/local/share/santuario-maison/ui"

[https]
ecoute = ""                     # vide : pas en service ; "0.0.0.0:8443" sur le Pi5
dossier = "/etc/santuario-maison/tls"   # autorite.crt, serveur.crt, serveur.key

[notifications]
contact = "mailto:maison@example.com"   # demandé par la norme ; jamais une vraie adresse
hotes = ["fcm.googleapis.com", "push.services.mozilla.com", "push.apple.com", "notify.windows.com"]

[donnees]
fichier = "/var/lib/santuario-maison/maison.db"
jours_commandes = 90

[amont]
daly = "http://127.0.0.1:8080"
home_rules = "http://127.0.0.1:8092"
energy_manager = "http://127.0.0.1:8081"
delai_ms = 4000            # par requête
jours_brut = 7             # profondeur des courbes ; 60 quand l'historique sera sur le NVMe

[mqtt]
actif = true               # faux : relevés à leur cadence, sans réveil
hote = "127.0.0.1"
port = 1883
client_id = "santuario-maison"   # propre au service, jamais celui d'un autre

[commandes]
actives = false            # lecture seule ; vrai à partir du lot 3
proteges = ["matter:8", "matter:25"]
pausables = ["annonce-batterie", "annonce-lave-linge", "bouton-chambre", "chambre2-froid-nuit",
             "lave-linge-fin", "molette-b1-canal1", "molette-b2-canal1", "molette-b2-musique",
             "molette-b3-canal1", "presence-sdb2", "presence-sdb3", "reveil-musique-semaine",
             "veilleuse-nanoleaf"]     # jamais un prioritaire ni un programme : le service refuse de démarrer
reglables = ["bouilloire-programme", "chauffe-eau-programme", "lave-linge-programme",
             "shorai-31-programme", "shorai-32-programme", "shorai-33-programme",
             "toshiba-reglages-programme"]

[maison]
intermittents = ["matter:6"]     # souvent coupée à l'interrupteur : jamais une anomalie
favoris = ["matter:2", "matter:7", "toshiba:Shorai-32", "lg:chauffe-eau", "musique:enceinte", "matter:21"]
masques = []
hors_piece = ["matter:20"]       # sa température n'est jamais celle de sa pièce
capacite_wh = 66500
reserve_pct = 20
# … noms courts, champs solaires, usages : tables du document 02, § 3, 4 et 6
# [maison.automatismes] : nom simple, phrase et effet d'une pause, ecrans/09-automatismes.md § 1
# [maison.reglages], [maison.services] : ecrans 09 et 11
# [plans] dossier : ecrans/16-maquette.md
# [[camera]], [portier] : 05-cameras-portier.md § 4 et § 8, dans la configuration du Pi5 seulement
```

Contrôles au démarrage, chacun avec un message clair et un arrêt : adresse d'écoute valide,
dossier de l'interface présent (`index.html`), `client_id` différent de `home-rules`,
`santuario-collecteur`, `santuario-planificateur`, `santuario-musique` ; si `actives = true`,
`proteges` contient `matter:8` et `matter:25` ; `pausables` ne nomme ni un programme, ni une surveillance, ni un
automatisme prioritaire de home-rules (s'il est muet au démarrage, le contrôle se fait à chaque commande).

## 5. Flux direct

Une page ouvre **une** connexion et change ses sujets en route.

| Route | Effet |
|---|---|
| `GET /api/v1/maison/direct?sujets=points,synthese` | `text/event-stream` ; 422 si un sujet est inconnu |
| `POST /api/v1/maison/direct/{id}/sujets` `{"sujets":"clim,points"}` | 204 ; 404 si le flux n'existe plus (la page rouvre) ; 422 |

| Événement | Données | Quand |
|---|---|---|
| `bonjour` | `{"id":7,"version":"3f2a91c","ts":…,"commandes":true}` | premier, toujours. `ts` = heure du Pi5 ; `commandes` = commandes en service ; `version` = commit du binaire ; s'il change, la page propose « Nouvelle version : recharger » |
| `instantane` | `{"sujet":"synthese","ts":1798393545000,"donnees":{…}}` | à l'abonnement (alors sans `ts`), puis à chaque changement d'un sujet autre que `points` |
| `delta` | `{"sujet":"points","ts":…,"donnees":{"matter:2/on":{"v":true,"q":"mesuree","ts":…,"d":true},"ble:…/motion":null}}` | points changés seulement ; `null` = point retiré |
| `commande` | un `Suivi` ([types.ts](reference/types.ts)) | à toutes les pages, à chaque étape d'une commande |
| `source` | `{"nom":"home-rules","etat":"muette","depuis":…}` | une source amont se tait ou revient |
| `battement` | `{}` | toutes les 15 s sans autre message |

Règles :
- **Un delta part si la valeur arrondie, la qualité ou la disponibilité change**, jamais pour le
  seul horodatage (`Valeur::meme`, `arrondi`).
- L'âge n'est jamais envoyé : la page le calcule avec `ts` et l'heure du Pi5 (`decalage`).
- Une page trop lente (tampon de 256 messages dépassé) reçoit de nouveaux instantanés.
- `Cache-Control: no-store` et `X-Accel-Buffering: no` sur le flux. Pas de compression : le
  prédicat par défaut de `tower-http` ≥ 0.6.8 l'écarte ; un test le vérifie.
- 24 flux au plus ; au-delà, 503 et message « Trop d'écrans ouverts ».

Côté page, `direct.ts` donne `suivre`, `lire`, `point`, `ecouter`, `surCommande`. Les crochets React
([reference/crochets.ts](reference/crochets.ts)) s'appuient dessus par `useSyncExternalStore` :
`useSujet`, `usePoint`, `useObjet`, `useLien`, `useCommande`, `useMaintenant`, `useTaille`,
`useHistorique`.

Un composant qui affiche une valeur utilise `usePoint` : seul lui se redessine quand elle change.

## 6. Sujets

Cadences en secondes : **affiché** quand au moins une page suit le sujet, **repos** sinon. Un
réveil MQTT avance le relevé suivant, avec un anti-rebond de 200 ms (le service amont doit avoir
traité le même message) et au plus un relevé toutes les 400 ms.

| Sujet | Sources (GET) | Affiché | Repos | Réveil MQTT | Lot |
|---|---|---|---|---|---|
| `registre` | HR `/api/v1/socle/registre`, `/api/objets`, `/api/lieux` ; D `/api/v1/matter` (nœuds sans point) ; préférences | 300 | 600 | — | 0 |
| `points` | HR `/api/v1/socle/valeurs` | 2 | 15 | `santuario/matter/node/+/state`, `santuario/ble/+/state`, `santuario/radar/+/state`, `santuario/toshiba/+/state` | 0 |
| `synthese` | calcul sur les derniers documents ; D `/api/v1/venus/temperatures` (30 s) ; HR `/api/v1/plan/energie` ; agrégats du jour | 2 | 15 | — | 1 |
| `ruban` | HR `/api/v1/plan/prevision?passe_h=48`, `/api/v1/plan/energie` ; D `query_range` (eau) ; HR `/api/historique` (lave-linge) | 60 | 300 | `santuario/plan/energie` | 1 |
| `alarmes` | D `/api/v1/alerts/etat` | 5 | 15 | — | 1 |
| `automatismes` | HR `/api/automatismes` | 10 | 60 | — | 1 |
| `batteries` | D `/api/v1/bms/{1,2,3}/status`, `/api/v1/venus/smartshunt` | 5 | 60 | — | 2 |
| `solaire` | D `/api/v1/venus/mppt`, `/api/v1/irradiance/status` ; HR `/api/v1/plan/etat` ; `points`, `ruban` | 5 | 60 | — | 2 |
| `reseaux` | D `/api/v1/venus/inverter`, `/venus/inverter-rs`, `/ats/status`, `/et112`, `/tasmota`, `/shelly` ; EM `/api/rules-status` | 5 | 60 | `santuario/ats/+` | 2 |
| `plan` | HR `/api/v1/plan/energie`, `/api/v1/plan/prevision` | 60 | 300 | `santuario/plan/energie` | 2 |
| `clim` | D `/api/v1/toshiba`, `/api/v1/toshiba/rules` ; `points` | 3 | 15 | `santuario/toshiba/+/state`, `santuario/toshiba_rules/status` | 3 |
| `musique` | HR `/musique/api/v1/musique/lecteur` ; affiché : relais du flux `…/lecteur/direct`, fermé 5 s après la dernière page qui le regarde | flux | 30 | — | 3 |
| `eau` | EM `/api/rules-status` ; `points`, `plan` ; HR `/api/automatismes/chauffe-eau-programme/direct` | 5 | 60 | `santuario/em/water_heater/#` | 4 |
| `acces` | MQTT seul (garage) ; `points` (portes) | message | message | `santuario/remootio/garage/+`, `santuario/remootio/bridge/availability` | 5 |
| `systeme` | D `/api/v1/monitor/status`, `/api/v1/ble`, `/api/v1/matter` ; HR `/api/v1/plan/energie`, `/api/v1/socle/evenements?limite=1`, `/musique/api/v1/musique/lecteur` ; EM `/api/rules-status` ; état interne des sources et des relevés | 5 | 60 | — | 7 |
| `cameras` | go2rtc `/api/streams` ; dernières images | 10 | 60 | — | 9 |
| `radars` | R `/api/v1/radars` ; pièce et nom : HR `/api/lieux`, `/api/objets` | 1 | 60 | `santuario/radar/+/state` | 14 |

D = daly-bms-server, HR = home-rules, EM = energy-manager, R = santuario-radars (127.0.0.1:8102 ; `[amont] radars = ""` :
pas de radar, et aucune surveillance de ce service).

**Un sujet = une fonction pure** `construire(&Amonts, &Config, maintenant) -> Document`, sans
réseau ni horloge cachée, testée avec des documents enregistrés (07-recette.md § 2).
`Amonts` garde, par source, le dernier JSON reçu et son heure.

**Champs jamais transmis** : `scope_id`, `extended_address`, `bssid`, `ip`, `mac`, `address` BLE,
`tasmota_id`, `shelly_id`, `serial`, `custom_name`, identifiant de portail, dataset Thread. Le
test `aucun_identifiant_materiel` parcourt tous les documents construits et échoue sur
`([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}` et sur 12 chiffres hexadécimaux d'affilée ; il écarte
seulement les identifiants d'objet BLE (§ 1).

**Points écartés du flux** (bruit sans usage à l'écran) : `accel_*`, `gyroscope`, `roll`, `pitch`,
`yaw`, `rssi`, `color_x`, `color_y`, `level`, `reboot_count`, `features`, `clock_set`,
`frequency_hz` des prises, et les points de type `objet` (leurs champs utiles sont dans `clim`,
`eau`, `reseaux`). La feuille « Détails techniques » d'un appareil mène à sa fiche existante, qui
les montre tous.

### Source muette

Une requête en échec garde le document précédent. Une source est **lente** après 3 échecs de suite
ou 3 cadences sans réponse, **muette** après 45 s. Alors :
- les documents qui en dépendent sont republiés avec `q: "perimee"` partout où le champ existe ;
- l'événement `source` part, et la synthèse le dit (« Une source ne répond plus. ») après 2 min ;
- le rythme des essais passe à 15 s ; un seul essai à la fois par source.

Une source muette n'empêche jamais les autres sujets de vivre.

## 7. Commandes

```mermaid
sequenceDiagram
  participant P as Page
  participant M as santuario-maison
  participant S as Service propriétaire
  P->>M: POST /commande {objet, cle, valeur, id_client}
  M->>M: preparer() : permis ? valeur valide ?
  M-->>P: 202 {id, etat: "envoyee"}
  M->>S: requête(s), dans l'ordre
  S-->>M: 2xx, ou refus
  loop toutes les 250 ms, jusqu'au délai
    M->>S: relire les points
  end
  M-->>P: événement « commande » : confirmee, refusee ou sans_confirmation
```

`POST /api/v1/maison/commande`, corps `Commande`, en-tête `X-Santuario: 1` obligatoire :

| Réponse | Cas |
|---|---|
| 202 `{"id":42,"etat":"envoyee"}` | acceptée ; la suite arrive par le flux |
| 403 `{"erreur":"…"}` | en-tête absent, origine étrangère, commandes désactivées, appareil protégé |
| 409 | une commande identique (même objet, même clé) est en cours depuis moins de 300 ms |
| 422 | commande inconnue, valeur hors plage (message de `Refus::Invalide`) |
| 429 | plus de 20 commandes en 10 s pour une même adresse |

- **Traduction** : `preparer` ([reference/commandes.rs](reference/commandes.rs)), seule porte vers
  les appareils. Ajouter une commande = ajouter une branche **et** ses tests.
- **Ordre des requêtes** : pour un climatiseur dont la règle est en service, la suspension
  « jusqu'au prochain créneau » part **avant** le réglage ; sinon energy-manager l'annule en
  quelques minutes. L'interface l'annonce avant l'envoi (écran Confort).
- **En-têtes transmis en amont** : `Referer` et `User-Agent` de la page, et
  `X-Forwarded-For: <adresse de l'écran>`. Les services actuels décrivent l'origine avec
  `socle::origine::decrire` : le journal montre donc « page /pieces/…, 127.0.0.1, Firefox », avec
  l'adresse du relais. L'adresse réelle est dans le journal du service (`commande.par`).
- **Confirmation** : `obei` sur chaque relecture attendue, dans un relevé postérieur à l'envoi. Sans attendu
  (automatisme, alarme, couleur), la réponse 2xx suffit, et le service relit la source avant de l'annoncer.
- **Échec en amont** : un refus (4xx, 5xx avec un message) donne `refusee` et sa raison ; un délai dépassé
  ou un 504 donne `sans_confirmation`, car l'appareil a pu obéir.
- **Une nouvelle commande sur le même point remplace la précédente** : l'ancienne se clôt en
  `sans_confirmation`, message « remplacée ».
- **Journal** : table `commande`, 90 jours, avec l'origine complète.
- `GET /api/v1/maison/commandes?objet=&limite=50` : dernières commandes, pour la feuille d'un
  appareil.

**Dans l'interface** (`useCommande(objet, cle)`, [reference/commande.ts](reference/commande.ts)) :

| Étape | Ce qui se voit |
|---|---|
| Geste | l'élément prend aussitôt sa nouvelle position, la tuile passe en « demande » (barre animée) et dit l'action (« Allumage… ») |
| `confirmee` | la barre disparaît, l'état relu s'affiche ; aucune notification |
| `refusee` | l'élément revient à l'état relu ; message sur la tuile, avec la raison amont |
| `sans_confirmation` | état « Pas de réponse » avec « Réessayer » ; la valeur affichée redevient la dernière relue |
| Nouveau geste | efface l'échec précédent de l'appareil, sur quelque réglage que ce soit |
| Flux coupé | commandes grisées : « Liaison coupée » ; aucune mise en file |

- Interrupteur : état explicite (`true` ou `false`), jamais « basculer ».
- Curseur : la valeur suit le doigt, l'envoi part au relâcher ; au clavier, 300 ms après la
  dernière touche.
- Climatiseur : réglages regroupés 700 ms (« + + + » donne une seule commande).
- Une annonce `aria-live="polite"` dit le résultat (« Lampe de la chambre 1 allumée »).

## 8. Historique

`GET /api/v1/maison/historique?points=victron:smartshunt/soc_pct,matter:31/temperature_c&debut=…&fin=…&max=400`
(ms Unix ; 6 points au plus ; `max` de 50 à 1500, 400 par défaut).

```json
{"debut":1798326000000,"fin":1798393545000,"pas_s":300,
 "series":[{"point":"victron:smartshunt/soc_pct","unite":"%","type":"nombre","valeurs":[[1798326000000,84.2]]},
           {"point":"matter:15/occupied","unite":null,"type":"booleen","valeurs":[[1798326000000,false],[1798349120000,true]]}],
 "sans_historique":["victron:mppt/bridees"]}
```

- **Pas** : le plus petit de 60, 300, 900, 1800, 3600, 10800 s qui donne au plus `max` valeurs.
- **Point avec `source.serie`** : `GET {daly}/api/v1/query_range` avec
  `avg_over_time(<serie>[<pas>s])` si la série est un simple nom avec étiquettes, sinon
  `avg_over_time((<serie>)[<pas>s:60s])`. Unité `kWh` : la série seule (compteur).
- **Point sans série** : `GET {home_rules}/api/historique?objet=&cle=&debut=&fin=&limite=20000`
  (plus récent d'abord, 14 jours). Nombre : moyenne pondérée par le temps sur chaque pas, dernière
  valeur prolongée au plus 2 h. Booléen ou texte : les changements, précédés de la valeur en
  vigueur à `debut` (cherchée jusqu'à 48 h avant, `null` si inconnue).
- **Points propres au service** : `champ:273/power_w` (273, 288, 290, 291, 292) lit
  `venus_mppt_power_w{instance="273"}` ; `dehors/temperature_c` lit `venus_temp_c`.
- **Trou** : `null`, jamais relié par un trait.
- **Limite** : `debut` au plus `jours_brut` en arrière, ou 14 jours si aucun des points n'a de série (journal de
  la maison). PromQL choisit sa table selon la fenêtre de
  la fonction : au-delà de la rétention brute, ces requêtes ne rendent rien. Les vues longues
  viennent des agrégats (§ 9), jamais d'ici.
- Réponse gardée 60 s par requête identique.

## 9. Énergie jour par jour

La rétention brute est de 7 jours : les vues semaine, mois et année lisent les agrégats que le
service calcule et garde lui-même. **Cette tâche part dès le lot 0**, avant tout écran, pour que
l'historique commence au plus tôt.

- À 00:05 (heure locale) : calcul de la veille. Au démarrage et chaque nuit : tout jour manquant
  des `jours_brut` derniers jours. Un jour déjà complet n'est pas recalculé.
- Requêtes et formules : 02-donnees.md § 7, évaluées à minuit local du lendemain, avec la durée
  réelle du jour (23, 24 ou 25 h). Les clés du planificateur, prêtes un peu après minuit, sont
  reprises à 01:00 et à 06:00 si elles manquent.
- Une donnée absente s'enregistre `NULL` ; un échec réseau n'enregistre rien et sera retenté.
- Le jour en cours est calculé toutes les 5 min, en mémoire seulement.

`GET /api/v1/maison/energie/jours?debut=2026-12-21&fin=2026-12-27` →
`{"jours":[{"jour":"2026-12-26","complet":true,"valeurs":{"pv_kwh":27.76,"maison_kwh":21.09,…}}]}`
(`JourEnergie` ; 367 jours au plus, jour en cours compris avec `"complet":false` ; `premier` : premier
jour gardé qui porte une mesure).
`GET /api/v1/maison/energie/et-si?panneaux_kwc=7&batterie_ah=0&consommation_pct=100&chauffe_h=12` →
l'année refaite par le planificateur (`base` et `essai`, en tout et par mois) ; 503 tant que la météo de l'année
n'a pas été lue.

`GET /api/v1/maison/energie/mois?debut=2026-01&fin=2026-12` →
`{"mois":[{"mois":"2026-12","jours":9,"jours_du_mois":31,"valeurs":{"pv_kwh":212.4,…}}],"premier":"2026-12-21"}`
(`MoisEnergie` ; 36 mois au plus ; seuls les mois qui ont un relevé y sont ; `jours` : jours qui portent une
mesure, jour en cours compris). Une quantité s'additionne ; un minimum et un maximum restent un minimum et un
maximum (`soc_min_pct`, `soc_max_pct`, `ext_min_c`, `ext_max_c`, `pointe_w`) ; `talon_w` est une moyenne.
Les deux acceptent `&format=csv` : séparateur `;`, virgule décimale, UTF-8 avec BOM, première ligne
d'en-têtes, nom de fichier `energie-2026-12.csv` (jours) ou `energie-2026-01-2026-12.csv` (mois).

## 10. Préférences

Partagées par tous les écrans de la maison (favoris, noms courts, ordre des pièces, appareils
masqués, kiosques). Le thème et le dernier onglet d'une page restent dans le navigateur.

| Route | Effet |
|---|---|
| `GET /api/v1/maison/preferences` | `{"favoris":{"version":3,"valeur":["matter:2",…]},…}` |
| `PUT /api/v1/maison/preferences/{cle}` `{"version":3,"valeur":…}` | 200 `{"version":4}` ; 409 et la valeur en place si la version a changé ; 422 |

| Clé | Valeur | Limite |
|---|---|---|
| `favoris` | liste d'identifiants d'objets, dans l'ordre ; à défaut `[maison] favoris` | 8 |
| `courts` | `{"matter:2":"Chambre 1"}` | 14 caractères par nom |
| `masques` | liste d'objets cachés des écrans (visibles dans Appareils) | 100 |
| `intermittents` | objets dont l'absence est habituelle (s'ajoute à la configuration) | 100 |
| `pieces` | `{"etage-3":["etage-3-cuisine",…]}` | zones connues |
| `kiosque` | `{"salon":{…}}` (ecrans/12-kiosque.md § 6) | 3 profils |
| `cameras` | `{"coupees":false,"angles":{"cam-1":90}}` ; angles de 45 en 45, de 0 à 315 (05-cameras-portier.md § 5 et 9) | — |

L'interface n'en garde qu'une copie par page, relue à chaque écran. En cas de 409 : « C’est habituel » et les réglages
d'une feuille refont le geste sur la valeur relue ; les favoris et les écrans muraux la montrent et le disent.

Un objet inconnu est accepté et ignoré à l'affichage (il peut revenir). Taille d'une valeur :
16 Ko.

## 11. Autres routes

| Route | Réponse |
|---|---|
| `GET /api/v1/maison/etat` | 200 si la base répond et qu'un premier relevé a abouti, sinon 503. `{"service":"santuario-maison","commit":"…","demarre_ts":…,"commandes":false,"pages":2,"sources":[{"nom":"home-rules","etat":"ok","age_s":1,"latence_ms":9,"echecs":0}]}`. Lu par le script d'installation |
| `GET /api/v1/maison/instantane?sujets=synthese,clim` | derniers documents, sans flux (banc, diagnostic) |
| `GET /api/v1/maison/ruban?jour=2026-12-24` | un `Ruban` de ce jour, `futur` vide ; `jours_brut` en arrière au plus (lot 2) |
| `GET /api/v1/maison/pourquoi?objet=toshiba:Shorai-32&instant=…` | chaîne de décision, mise en phrases (lot 5) |
| `GET /api/v1/maison/evenements?debut=&fin=&objet=&types=&limite=` | événements du socle, champs utiles seulement (lot 5) |
| `GET /api/v1/maison/automatismes/{id}/{reglages\|journal}` | réglages d'un programme, derniers déclenchements (lot 4 et lot 6, ecrans/09-automatismes.md) |
| `GET /api/v1/maison/musique/pochette/{id}` | image d'un titre, relayée ; `id` entier, 4 Mo au plus, gardée une heure par le navigateur |
| `GET /api/v1/maison/musique/{listes\|albums\|historique}` | lectures relayées (lot 6, ecrans/08-musique.md) |
| `POST /api/v1/maison/musique/{supprimer\|remettre}/{id}` | corbeille du service de musique (ecrans/08-musique.md § 4) |
| `POST /api/v1/maison/sauvegardes/{cle}` ; `PUT …` `{"garder":5}` | demande une sauvegarde du Pi5 ; nombre de copies à garder, borné (ecrans/11-systeme.md § 3) |
| `GET /api/v1/maison/cameras/{id}/{image\|direct}` | 05-cameras-portier.md (lot 9) |
| `POST /api/v1/maison/radars/essai`, `POST …/radars` `{"adresse","nom"?,"lieu"?}` | essayer une adresse sans rien garder ; ajouter un radar et ranger sa pièce chez home-rules (lot 14) |
| `PUT`, `DELETE …/radars/{id}` ; `GET …/{points\|carte\|reglages}` ; `PUT …/{reglages\|zones\|piece}` ; `POST …/redemarrer` | transmis à santuario-radars, avec sa phrase en cas de refus ; écritures refusées (403) si les commandes ne sont pas en service |
| `GET /api/v1/maison/plans` | sommaire de la maquette, `{"niveaux":[]}` s'il n'y en a pas (lot 15, ecrans/16-maquette.md) |
| `GET /api/v1/maison/plans/{fichier}` | modèle, plan ou PDF ; `Cache-Control: no-cache`, 304 si rien n'a changé |
| `GET /api/v1/maison/https` | `{"port":8443,"expire":"2029-03-08","simple":8100}` ; `port` nul si l'adresse sécurisée n'est pas en service (lot 10) |
| `GET /maison.crt` | certificat de l'autorité de la maison, public ; 404 sans adresse sécurisée |
| `GET /api/v1/maison/notifications` | `{"cle":"…","appareils":[{"id","nom","cree_ts","recu_ts"}]}`, jamais l'adresse d'un abonnement |
| `POST /api/v1/maison/notifications` | abonner ce navigateur : `{"point","p256dh","auth"}` ; douze appareils au plus |
| `DELETE …/notifications/{id}`, `POST …/notifications/{id}/essai` | retirer un appareil ; lui envoyer un essai, un toutes les 5 s au plus |
| `GET /socle/design-tokens.css`, `/socle/inter.woff2` | `socle::interface::{JETONS_CSS, POLICE_WOFF2}` |
| `GET /assets/*` | fichiers hachés : `Cache-Control: public, max-age=31536000, immutable` |
| tout autre `GET` sans extension | `index.html`, `Cache-Control: no-cache` |
| `/api/*` inconnu, fichier inconnu | 404 en JSON, jamais `index.html` |

Erreurs : toujours `{"erreur":"phrase en français"}`.

## 12. Sécurité et vie privée

- **En-têtes de toute réponse** :
  `Content-Security-Policy: default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-src http://<hôte>:8080; object-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors 'self'`
  (`<hôte>` = nom d'hôte de la requête, contrôlé par `^[A-Za-z0-9.\-]+$`),
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin`,
  `Permissions-Policy: camera=(), geolocation=()`. **Pas de COOP ni de COEP** : ils bloqueraient
  l'iframe du synoptique.
- **Écriture** (`POST`, `PUT`) : `X-Santuario: 1`, `Content-Type: application/json`, et `Origin`,
  s'il est présent, égal à l'hôte de la requête. Aucun en-tête CORS n'est envoyé.
- **Pas de mot de passe** pour le moment (choix de l'utilisateur) : la page n'est ouverte que sur
  le réseau local et, par Tailscale, aux appareils de l'utilisateur (§ 19). Rien ne doit la rendre accessible d'Internet :
  ni port ouvert sur le routeur, ni `tailscale funnel`.
- **Corps** : 32 Ko au plus. **Adresse d'une caméra ou d'un portier** : configuration du Pi5
  seulement, jamais dans une réponse, un journal ou le dépôt.
- **Adresse sécurisée** (lot 10) : les mêmes routes en HTTPS sur 8443. Jamais d'en-tête HSTS : il vaut pour tout
  l'hôte et obligerait les autres pages du Pi5 (`:8080`, `:8092`) à passer en HTTPS. Clé de l'autorité : lisible par
  root seul ; l'autorité ne vaut que pour l'adresse et le nom du Pi5.
- **Notifications** (lot 10) : le service n'écrit qu'aux services de notification de `[notifications] hotes`, en HTTPS ;
  l'adresse d'un abonnement ne sort ni dans une réponse, ni dans un journal. Le contenu est chiffré pour l'appareil.
- **Journaux** : ni corps de requête, ni identifiant matériel.
- `index.html` n'a aucun script en ligne : tout vient de `/assets`.

## 13. Interface : structure et règles

- **Routes par chemin** (`/pieces/etage-3-chambre-2`), jamais par `#` : le navigateur n'envoie pas
  le fragment dans `Referer`, et le journal des commandes ne dirait plus de quelle page elles
  viennent. `routes.ts` : table des routes, `useRoute()`, `<Lien vers>` (`pushState`, clic du
  milieu et Ctrl respectés), retour en haut de page au changement d'écran, position rendue au
  retour arrière, titre du document (« Énergie · Maison »).
- **Une feuille est un paramètre** : `?appareil=matter:2` ou `?reglages=chauffe-eau-programme`. L'ouvrir ajoute
  une entrée à l'historique, « retour » la ferme.
- **Un écran = un fichier** dans `ecrans/`, chargé à la demande (`React.lazy`), sauf l'Accueil.
- **Une panne d'écran reste locale** : une barrière d'erreur par carte (« Cette partie n'a pas pu
  s'afficher. Réessayer »), une autre par écran.
- **Avant le premier instantané** : silhouettes grises de la forme finale, sans animation ; après
  4 s, « Le service met du temps à répondre. » Jamais de page blanche ni de roue.
- **Flux coupé** plus de 5 s : bandeau « Liaison coupée depuis 12 s. Dernières valeurs connues. »,
  valeurs gardées, commandes grisées ; plus de 2 min : valeurs affichées comme périmées.
- **Le CSS vient de la maquette** ([maquette/maquette.html](maquette/maquette.html)), découpé en
  cinq fichiers ; mêmes noms de classes. `jetons.css` ne contient que les variables `--m-*` : les
  `--s-*` viennent de `/socle/design-tokens.css`.
- **Budget** : 120 Ko compressés pour l'Accueil (JS et CSS, hors police), 200 Ko pour ECharts, à
  part ; `three` (156 Ko) ne se charge qu'avec la maquette ; un test de construction échoue au-delà.

## 14. Bornes sur le Pi5

| Mesure | Limite | Contrôle |
|---|---|---|
| Mémoire du service, 6 écrans ouverts | 60 Mo de RSS | `ps -o rss= -p <pid>` |
| Processeur, 6 écrans ouverts | 5 % d'un cœur en moyenne sur 5 min | `pidstat -p <pid> 60 5` |
| Processeur, aucun écran | 1 % | idem |
| Trafic d'un écran d'accueil calme | 3 Ko/s en moyenne | banc |
| Changement d'une lampe → écran | 700 ms au 95ᵉ centile | banc, faux amont |
| Premier affichage utile, réseau local | 1 s sur téléphone | banc |

`MemoryMax` figure dans l'unité mais reste **sans effet sur ce Pi5** (contrôleur mémoire du noyau
coupé) : la borne vient du code (tampons bornés, un document par sujet, pas d'historique en
mémoire au-delà de 60 s).

## 15. Unité systemd

Reprendre `contrib/musique/santuario-musique.service` avec ces différences :

```ini
[Unit]
Description=santuario-maison : tableaux de bord de la maison
After=network-online.target mosquitto-broker.service
Wants=network-online.target

[Service]
User=santuario-maison
Group=santuario-maison
ExecStart=/usr/local/bin/santuario-maison --config /etc/santuario-maison/config.toml
StateDirectory=santuario-maison
Nice=5
CPUQuota=100%
MemoryMax=300M
OOMScoreAdjust=600
```

Pas de `Requires=` vers un autre service : `santuario-maison` démarre et affiche ce qu'il a.
`santuario-maison.sysusers` : `u santuario-maison - "santuario-maison (tableaux de bord)" - /usr/sbin/nologin`.

## 16. Construire, essayer, installer

**Copie de travail** (une fois) :
`git -C C:/Daly-BMS-Rust worktree add C:/Daly-maison -b feat/maison`.

**Sur le PC** :

```bash
cd /c/Daly-maison/contrib/maison
CARGO_TARGET_DIR=C:/t/maison cargo test && CARGO_TARGET_DIR=C:/t/maison cargo clippy --all-targets -- -D warnings
CARGO_TARGET_DIR=C:/t/maison cargo run -- --config config.dev.toml     # 127.0.0.1:8100, amont = Pi5, lecture seule
cd ui && npm ci && npm run dev                                         # relais /api et /socle vers 127.0.0.1:8100
npm run build                                                          # contrat, tsc, vitest, vite, budget
```

`config.dev.toml` : amont `http://192.168.1.141:…`, `[mqtt] actif = false`,
`[commandes] actives = false` **toujours** (une commande depuis le PC agirait sur la vraie maison).

**Sur le Pi5**, compilation (vérifier avant : `df -h /`, au moins 3 Go libres) :

```bash
R=$(git -C /c/Daly-maison rev-parse --short HEAD)
git -C /c/Daly-maison -c core.autocrlf=false archive --format=tgz -o C:/t/ma-$R.tgz $R contrib/maison crates/socle scripts/maison-bench/donnees
scp -i ~/.ssh/id_ed25519_pi5 C:/t/ma-$R.tgz pi5compute@192.168.1.141:/tmp/
scp -r -i ~/.ssh/id_ed25519_pi5 contrib/maison/ui/dist pi5compute@192.168.1.141:emmc-rust/maison-ui.neuf
ssh -i ~/.ssh/id_ed25519_pi5 pi5compute@192.168.1.141 "cd ~/emmc-rust && rm -rf maison-ui && mv maison-ui.neuf maison-ui && sh construire-maison.sh $R"
```

`~/emmc-rust/construire-maison.sh` est une copie de
[scripts/construire-maison-pi5.sh](../../scripts/construire-maison-pi5.sh) : tests puis release, sans rien installer.

(`SANTUARIO_COMMIT` est lu à la compilation par `option_env!`, « dev » sinon : c'est la `version`
du flux.)

**Essai sur le port 8101**, avant toute installation : dossier `~/emmc-rust/essai-maison/`, copie
de la configuration avec `ecoute = "0.0.0.0:8101"`, `ui` et `fichier` dans ce dossier,
`client_id = "santuario-maison-essai"`, `[commandes] actives = false`. Lancer en tâche de fond,
noter le PID, arrêter **ce PID** seulement.

**Première installation** (le script commun suppose un binaire déjà en place). `config.toml` ne
contient que les différences avec `config.example.toml` ; les fichiers viennent de `contrib/maison/` :

```bash
sudo install -m 644 santuario-maison.sysusers /usr/lib/sysusers.d/santuario-maison.conf && sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-maison /usr/local/share/santuario-maison
sudo install -m 640 -g santuario-maison config.toml /etc/santuario-maison/config.toml
sudo cp -r ~/emmc-rust/maison-ui /usr/local/share/santuario-maison/ui && sudo chmod -R u=rwX,go=rX /usr/local/share/santuario-maison/ui
sudo install -m 755 ~/emmc-rust/target-maison/release/santuario-maison /usr/local/bin/santuario-maison
sudo install -m 644 santuario-maison.service /etc/systemd/system/ && sudo systemctl daemon-reload
sudo systemctl enable --now santuario-maison
```

**Adresse sécurisée** (lot 10), une fois, puis de nouveau avant l'échéance du certificat :

```bash
sudo sh certificat.sh /etc/santuario-maison/tls <adresse du Pi5> <nom du Pi5>.local
# la première fois, dans /etc/santuario-maison/config.toml :  [https]  ecoute = "0.0.0.0:8443"
sudo systemctl restart santuario-maison
```

Retour arrière complet : `sudo systemctl disable --now santuario-maison`. Rien d'autre ne dépend
de lui.

**Installations suivantes** : script commun, étendu une fois par
`git apply --ignore-whitespace docs/dashboards/reference/installer-maison.patch`, puis recopié dans
`~/emmc-rust/installer-binaire.sh` :

```bash
sh ~/emmc-rust/installer-binaire.sh santuario-maison $R lot1 --ui --essai   # contrôles seuls
sh ~/emmc-rust/installer-binaire.sh santuario-maison $R lot1 --ui
```

Il relève les PID avant et après : **seul celui de `santuario-maison` doit changer**. Retour
arrière :

```bash
U=/usr/local/share/santuario-maison/ui; B=bak-AAAAMMJJ-lot1
sudo install -m 755 /usr/local/bin/santuario-maison.$B /usr/local/bin/santuario-maison
sudo mv $U $U.refusee && sudo cp -a $U.$B $U && sudo systemctl restart santuario-maison
```

La base ne change de forme que par ajout (`PRAGMA user_version`, migrations en avant) : l'ancien
binaire lit la nouvelle base.

## 17. Base de données

```sql
PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA user_version = 2;
CREATE TABLE energie_jour(            -- 02-donnees.md § 7
  jour TEXT NOT NULL,                 -- « 2026-12-26 », jour local
  cle  TEXT NOT NULL,                 -- « pv_kwh »
  valeur REAL,                        -- NULL : jour calculé, donnée absente
  calcule_ts INTEGER NOT NULL,
  PRIMARY KEY (jour, cle)) WITHOUT ROWID;
CREATE TABLE preference(cle TEXT PRIMARY KEY, valeur TEXT NOT NULL, version INTEGER NOT NULL, maj_ts INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE commande(
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, objet TEXT NOT NULL, cle TEXT NOT NULL, valeur TEXT NOT NULL,
  par TEXT NOT NULL,                  -- « page /lumieres, 192.0.2.10, Firefox (Windows) »
  etat TEXT NOT NULL, message TEXT, delai_ms INTEGER);
CREATE INDEX commande_ts ON commande(ts);
CREATE TABLE abonnement(              -- notifications : un navigateur
  id TEXT PRIMARY KEY, point TEXT NOT NULL, p256dh TEXT NOT NULL, auth TEXT NOT NULL, nom TEXT NOT NULL,
  cree_ts INTEGER NOT NULL, recu_ts INTEGER) WITHOUT ROWID;
CREATE TABLE annonce(                 -- alarmes critiques déjà annoncées, 30 jours
  cle TEXT PRIMARY KEY, depuis INTEGER NOT NULL, ts INTEGER NOT NULL) WITHOUT ROWID;
```

Une connexion, dans une tâche bloquante dédiée ; écritures regroupées ; purge des commandes chaque
nuit. Taille attendue : moins de 5 Mo par an. Sauvegarde : l'image complète du système
(`scripts/backup-sdcard-pi5.sh`) la contient ; elle s'écrit sur le NVMe, donc seulement quand
il est en place. L'écran Historique exporte aussi les agrégats en CSV.

## 18. Ce qu'il ne faut pas faire

- Lire la base redb, les fichiers ou la base d'un autre service : seulement leurs API.
- Publier sur `santuario/#`, ou s'abonner à `santuario/#` en entier.
- Recalculer une règle, une alarme ou une prévision : reprendre celle du service qui la décide.
- Ajouter une route qui relaie une adresse donnée par la page.
- Envoyer l'en-tête HSTS, ou faire pointer une notification vers un hôte donné par la page.
- Envoyer une commande « pour essayer » vers la vraie maison pendant le développement.
- Redémarrer `matter-gateway`, `home-rules`, `daly-bms` ou `energy-manager`.
- Mettre un texte ou un nombre d'exemple dans l'interface quand la donnée manque.

---

## 19. Hors de la maison (Tailscale)

Même adresse partout, `https://<adresse du Pi5>:8443` : une seule application sur le téléphone, le même certificat, les mêmes
notifications. Le Pi5 annonce à Tailscale **sa seule adresse** ; le téléphone y passe tout seul hors du Wi-Fi de la maison.

| Élément | Où |
|---|---|
| Paquet officiel et filtre | `contrib/tailscale/installer.sh` (retrait : en tête du fichier) |
| Connexion, une fois | `sudo tailscale up --hostname=pi5-maison --advertise-routes=<adresse du Pi5>/32 --accept-dns=false --accept-routes=false --ssh=false`, puis le lien affiché |
| Compte Tailscale | route du Pi5 approuvée, expiration de la clé désactivée |
| Filtre `/etc/acces-tailscale.nft` | par Tailscale, seul le port 8443 répond ; aucun passage vers le reste du réseau. Une demande refusée se lit dans le journal du noyau, « tailscale refuse », avec son port |
| iPhone | Tailscale › VPN On Demand : Wi-Fi « Except On » avec le Wi-Fi de la maison, Cellular « Always » |

- L'adresse `100.…` ou le nom `pi5-maison` ne conviennent pas : le certificat ne vaut que pour l'adresse du Pi5.
- Le filtre se charge avant `tailscaled` et l'arrête s'il manque. Le recharger redémarre `tailscaled` (quelques secondes).
- La machine de Home Assistant annonce tout le réseau de la maison au même compte : les autres appareils se joignent par elle. Pour le Pi5,
  sa route, plus précise, passe devant.
- État : `sudo tailscale status`. Coupure immédiate : `sudo tailscale down`.
