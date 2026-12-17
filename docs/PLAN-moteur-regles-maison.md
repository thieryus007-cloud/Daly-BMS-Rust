# Plan — Moteur de règles de la maison sur le Pi5 (GoRules ZEN et graphes de décision)

Plan établi le 17/12/2026. Rien n'est encore écrit ni installé. Ce document sert aussi de
document de reprise pour les conversations suivantes.

Contexte : [TRANSITION-matter-pi5.md](TRANSITION-matter-pi5.md) (passerelle Matter, 28
appareils, pilotage des lampes et des prises par le Pi5),
[TRANSITION-ble-pi5.md](TRANSITION-ble-pi5.md) (portes BLE),
[etude-moteur-flux-alertes.md](etude-moteur-flux-alertes.md) (étude du 14/12 : moteur séparé,
un seul pilote par actionneur).

Demande de l'utilisateur (17/12) : piloter les automatismes de la maison (consommations,
éclairages, boutons et autres) avec le moteur de règles Rust de GoRules
([rust-rules-engine](https://gorules.io/open-source/rust-rules-engine)) et ses graphes de
décision ([decision graphs](https://docs.gorules.io/learn/authoring/decision-graphs)).
Les automatismes doivent pouvoir s'écrire **par fichier** ou **dans un éditeur visuel**, avec
le choix des objets, des blocs de décision et des blocs de calcul. À terme, tous les
appareils présents pourront être pilotés par cette logique. On commence par les boutons, les
prises et les lumières.

## 0. Règles de travail (à relire avant toute action)

- Réponses en français. Tests uniquement sur le Pi5 (`pi5compute@192.168.1.141`, clé
  `~/.ssh/id_ed25519_pi5`), dans une copie de travail sur le NVMe.
- Ne jamais casser les services de production : `daly-bms`, `energy-manager`,
  `mosquitto-broker`, `ble-gateway`, `matter-gateway`, `neomind`, `remootio-mqtt-rs`,
  `mqtt-homekit-sensors`. Relever les PID avant et après chaque action.
- Le nouveau service ne redémarre jamais `matter-gateway`. Avant tout redémarrage de la
  passerelle, appliquer la règle de TRANSITION-matter-pi5.md § 0 (aucune mise en service en
  cours).
- Dépôt public : aucun secret (codes d'appairage, jeton Telegram, clés), aucune adresse MAC
  réelle. Les numéros de nœud Matter ne sont pas des secrets.
- Fusion, envoi sur GitHub, installation et déploiement : chacun avec l'accord explicite de
  l'utilisateur. Jamais `deploy-pi5.sh --apply-config`, jamais un second `daly-bms-server`.
- **Un seul pilote par actionneur.** Les sorties réservées aux règles Rust d'`energy-manager`
  ne sont jamais commandées par le nouveau service (§ 3.6).
- Compilation : copie séparée sur le NVMe, `nice -n 19`, `-j 2`, jamais en même temps qu'un
  `make build-arm` de production (mémoire tombée à 1,5 Go le 16/12 avec les deux ensemble).
- Chaque étape : annoncer avant d'agir le résultat attendu et ce que chaque issue prouverait
  (§ 5 donne les attentes chiffrées).

## 1. Ce que fournit GoRules (vérifié le 17/12/2026)

Sources lues : page du moteur, dépôt `gorules/zen`, docs.rs, documentation des graphes et de
l'éditeur, registres crates.io et npm, et le code source de la crate `zen-engine` 2.1.8.

### 1.1 Le moteur : crate `zen-engine`

| Point | Constat |
|---|---|
| Version, licence | 2.1.8, publiée le 20/11/2026, **MIT** (comme ce dépôt). Ligne 2.x stable depuis 2.0. Plateforme linux-arm64 prise en charge |
| Modèle | **JDM** (JSON Decision Model) : un fichier JSON avec `nodes` et `edges`. Le moteur ignore les champs inconnus au premier niveau : on peut y ranger nos propres métadonnées |
| Types de nœuds | `inputNode`, `outputNode`, `decisionTableNode` (table de décision), `expressionNode` (calculs), `switchNode` (aiguillage), `decisionNode` (sous-graphe réutilisable), `functionNode` (JavaScript), `customNode` (nœud défini par l'application) |
| Tables de décision | Politique `first` (première ligne qui correspond) ou `collect` (toutes) ; cellules en tests unaires (`>= 100`, `[10..50]`, `"a", "b"`, `and`/`or`) ; colonne de sortie `champ[]` pour cumuler |
| Langage d'expression ZEN | Math (`min`, `max`, `round`, `avg`…), chaînes, tableaux (`map`, `filter`, `some`, `count`…), dates avec fuseau : `d()` (maintenant), `d("…", "Europe/Paris")`, `.hour()`, `.weekday()`, `.add("10m")`, `.isAfter()`, `duration("1h 30m")` |
| API Rust | `DecisionEngine::new(loader, adapter)`, chargeurs fichier, mémoire ou fermeture ; `compile()` renvoie les erreurs de compilation de tous les graphes ; `evaluate(clé, contexte)` est **asynchrone** ; `EvaluationOptions { trace, max_depth }` (par défaut : pas de trace, profondeur 10) ; la trace donne l'entrée et la sortie de chaque nœud |
| Nœud personnalisé | Trait `CustomNodeAdapter` : le nœud reçoit l'entrée et sa configuration (`kind`, `config`) ; `get_field` interprète les gabarits `{{ … }}` de la configuration |
| Nœud Function | JavaScript ou TypeScript dans **QuickJS** (crate `rquickjs`, compilée d'office, sans option pour la retirer), délai de 5 s par défaut (`ZEN_CONFIG.function_timeout_millis`), modules `dayjs`, `big.js`, `zod`, `zen` et **`http`** (requêtes réseau). `with_http_handler` permet d'intercepter ces requêtes |
| Contrainte technique | Le type `Variable` repose sur `Rc` : l'évaluation ne peut pas passer d'un thread à l'autre. Elle doit tourner sur un **thread dédié** (runtime Tokio mono-thread) |
| Projet | « We can't accept code contributions at this moment » : un seul éditeur, GoRules. Le format JDM reste du JSON lisible, donc portable |

### 1.2 L'éditeur visuel : paquet npm `@gorules/jdm-editor`

| Point | Constat |
|---|---|
| Version, licence | 1.52.0, **MIT**. Composant React (React ≥ 18) |
| Dépendances | ReactFlow **11.11.4** (la même version que l'éditeur d'alertes déjà en production), antd 5.21.2, Monaco, CodeMirror, `@gorules/zen-engine-wasm` 0.23.1. Il faut un outil de construction (Vite) : pas de copie de fichiers comme pour React et ReactFlow dans `daly-bms-server` |
| Fonctions | Graphe, tables de décision, éditeur d'expressions avec coloration et complétion (d'après le schéma JSON de l'entrée), simulateur avec trace par nœud |
| Simulation | Fournie par l'hôte : soit un appel à notre API (moteur Rust), soit le moteur WASM dans le navigateur. Le WASM de l'éditeur est en 0.23.1, pas le moteur Rust 2.1.8 : **la simulation passera par le moteur Rust** du service |
| Nœuds personnalisés | `createJdmNode({ kind, displayName, inputs, renderNode, … })` : champs simples (texte, case à cocher) ou rendu React libre, donc un **sélecteur d'appareils** est possible |
| Compte GoRules | Non nécessaire. L'outil BRMS et l'éditeur Docker de GoRules ne servent pas ici |
| En-têtes | Le WASM de l'éditeur exige `Cross-Origin-Embedder-Policy: require-corp` et `Cross-Origin-Opener-Policy: same-origin` sur la page |

### 1.3 Ce que GoRules ne fait pas, et que ce projet doit construire

Le moteur ZEN est **sans état** : une évaluation reçoit un JSON et rend un JSON. Il n'a ni
déclencheurs, ni état des appareils, ni minuteries, ni mémoire d'une évaluation à l'autre, ni
connexion MQTT, ni envoi de commandes. GoRules couvre la partie « décider ». Le « quand »
(déclencheurs, minuteries, heure) et le « faire » (commandes, garde-fous, journal) sont à
écrire autour du moteur : c'est l'essentiel du travail (§ 3).

### 1.4 Essai de juin 2026

`zen-engine` a déjà été essayé dans ce dépôt (commit e6385d3, 23/06/2026) sur la décision
DEYE d'`energy-manager` : **résultat correct 16 fois sur 16**, mais 119 crates de plus (187 →
306), QuickJS, binaire +0,51 Mo (+8,3 %), API asynchrone. Jugé trop lourd pour des
correspondances simples, il a été retiré avec `rust-rule-engine` (3da9059) au profit de
fonctions Rust pures et testées.

Ce qui change aujourd'hui : le besoin. Il s'agit de règles écrites et modifiées par
l'utilisateur, dans un éditeur visuel, pour beaucoup d'appareils. Le moteur tournera dans un
**processus séparé** : son poids ne touche ni `daly-bms-server` (maître RS485) ni
`energy-manager`. Les règles énergie critiques **restent en Rust** dans `energy-manager`
(décision de juin et étude du 14/12, § 5.2) ; ce plan ne les migre pas (§ 5, étape 8).

## 2. Situation au 17/12/2026 (relevée en lecture seule)

- **Appareils pilotables** (fabric Matter du Pi5, commandes autorisées par `matter-gateway`) :
  - lampes : 2 Lumière Thiery, 6 Lumière Viviana, 7 Éclairage SDB2 822, 18 Lumière SDB3,
    19 KAJPLATS Cuisine, 26 L1 (Nanoleaf ; indisponible au relevé du 17/12, « not found via
    mDNS »), et la LED du Thingy:53 (20, marche et arrêt seulement) ;
  - prises GRILLPLATS : 3 Lave-linge, 8 Frigo 3, 21 Bouilloire, 22 P1, 23 P2, 24 P4,
    25 P3 congélateur.
- **Boutons** : 5 BILRESA chambre (bouton double) ; 27 B1, 28 B2, 29 B3 rouge (molettes
  BILRESA, 3 canaux × rotation ↻, rotation ↺, appui). La passerelle nomme tous les
  événements du cluster Switch (`initial_press`, `long_press`, `short_release`,
  `multi_press_ongoing`, `multi_press_complete`) ; une rotation arrive en appuis multiples,
  un par cran.
- **Capteurs** : 10 détecteurs de présence MYGGSPRAY (`occupied`, `illuminance_lx`), portes
  XIAO en BLE (`santuario/ble/<id>/state`), Thingy:53 (température, humidité, pression).
- **Énergie** (sur le broker du Pi5) : Venus (`N/<portail>/system|battery|solarcharger|vebus|…`),
  BMS (`santuario/bms/1..3`), ET112 (`santuario/et112/7..9`), `santuario/em/solar`,
  `santuario/em/water_heater`, onduleur RS, ATS, 10 disjoncteurs Tongou
  (`santuario/tasmota/tongou_*`), Toshiba (`santuario/toshiba/Shorai-3x`), portail
  Remootio.
- Forme réelle des états Matter (`santuario/matter/node/<id>/state`, conservé) : `label`,
  `kind`, `available`, `link`, `values`. Exemples relevés : lampe
  `{"on": true, "brightness_pct": 32.0, "level": 81, "color_temp_k": 2203.0, "color_mode": "xy", …}`,
  prise `{"on": true, "power_w": 0.0, "energy_kwh": 0.251, "voltage_v": 230.0, …}`,
  présence `{"occupied": false, "illuminance_lx": 0.0, "battery_pct": 100.0, …}`.
- Commande d'un appareil Matter : API locale de la passerelle,
  `POST 127.0.0.1:8091/api/nodes/<id>/command` (`on`, `off`, `toggle`, `brightness` en %,
  `color_temp` en K, `color` teinte/saturation), refusée si le nœud n'est pas dans
  `[control] allow` ou la liste d'office.
- **Home Assistant** : 8 automatisations (3 « CE » indisponibles, 2 DEYE, export quotidien,
  Thingy:53 vers Shorai-32, chauffe-eau désactivée). **Aucune ne vise un bouton, une lampe
  ou une prise** : rien à reprendre de HA pour commencer, les comportements sont à définir
  (§ 4).
- **Mosquitto** : écoute 1883 et 9001 sur toutes les interfaces, `allow_anonymous true`,
  **aucune ACL**. Une protection par compte MQTT n'existe donc pas aujourd'hui.
- **Pi5** : 3,2 Go de mémoire disponibles, Node 22.23.1 et npm 10.9.8 installés,
  rustc 1.94.0, fuseau Europe/Paris. Ports occupés : 80, 1883, 3000, 8080, 8081, 8099, 9001,
  9375, 51827, et en local 1884, 8091, 8791. **8092 est libre.**

## 3. Architecture proposée

```
 Appareils ──► passerelles (matter-gateway, ble-gateway, Tasmota, Venus…) ──► Mosquitto
                                                                                  │
 ┌────────────────────────── home-rules (nouveau service) ────────────────────────┴──┐
 │ 1. Ingestion MQTT ──► catalogue d'objets + état courant de chaque objet           │
 │ 2. Déclencheurs : événement, changement d'état (avec durée), heure, soleil,       │
 │    intervalle, minuterie                                                          │
 │ 3. Contexte JSON ──► graphe JDM (zen-engine 2.1.8, thread dédié)                  │
 │ 4. Sortie du graphe : actions, variables, minuteries, note de journal             │
 │ 5. Garde-fous : propriétaire, objets protégés, débit, cascades, idempotence       │
 │ 6. Exécution : API de matter-gateway (Matter), MQTT pour les autres familles      │
 │ 7. SQLite : versions, journal des exécutions, minuteries, variables               │
 │ 8. API et éditeur web sur :8092                                                   │
 └───────────────────────────────────────────────────────────────────────────────────┘
 energy-manager : inchangé, seul pilote de ses sorties (DEYE, chauffe-eau, VE.Bus, Toshiba)
```

### 3.1 Un processus séparé : `home-rules`

- Code dans `contrib/home-rules/`, avec son propre `Cargo.toml` et son `Cargo.lock` (comme
  `contrib/matter-gateway`) : les 119 crates de zen-engine et QuickJS n'entrent pas dans le
  workspace de `daly-bms-server` et d'`energy-manager`. Version épinglée
  (`zen-engine = "=2.1.8"`).
- Service systemd `home-rules.service`, utilisateur système dédié, sans accès aux ports
  série (pas de groupe `dialout`), `Restart=on-failure`. Une erreur ou un arrêt du moteur
  n'a aucun effet sur le maître RS485 ni sur les règles énergie.
- L'évaluation tourne sur un thread dédié (runtime Tokio mono-thread, § 1.1) ; le reste du
  service (MQTT, API, minuteries) sur le runtime principal. Les deux communiquent par
  canaux.

### 3.2 Le catalogue d'objets

Chaque appareil devient un **objet** au nom stable : `matter:2`, `matter:27`,
`ble:<id>`, `tasmota:<id>`, `victron:system`, `em:solar`… Pour chaque objet : nom, type
(lampe, prise, bouton, présence, contact, climat, énergie), pièce (attribuée dans
l'éditeur), capacités, état courant, disponibilité, date de la dernière valeur, et
**propriétaire** (`home-rules`, `energy-manager` ou lecture seule).

- L'état garde les clés publiées par les passerelles (`on`, `brightness_pct`, `power_w`,
  `occupied`…) : pas de couche de traduction à maintenir.
- Les événements de bouton sont normalisés par le service, avec la même correspondance que
  la page Matter : pour une molette BILRESA, `canal` (1 à 3), `geste` (`appui`,
  `rotation_horaire`, `rotation_antihoraire`), `crans` ; pour le bouton double, `bouton` et
  `geste` (`appui`, `appui_long`, `double_appui`…).
- Le catalogue est servi à l'éditeur (`GET /api/objets`), qui en tire le sélecteur
  d'appareils et le schéma JSON de l'entrée (complétion dans les expressions).

### 3.3 Un automatisme = un fichier JDM

Un automatisme est **un seul fichier JSON** : le graphe JDM (lisible par l'éditeur GoRules
tel quel) et, au premier niveau, une clé `santuario` que le moteur ignore. Le même fichier
s'écrit à la main ou dans l'éditeur : c'est ce qui permet les deux façons de travailler.

```json
{
  "santuario": {
    "id": "molette-b1-canal1",
    "nom": "Molette B1, canal 1 → Lumière Thiery",
    "etat": "observation",
    "execution": "file",
    "objets": { "molette": "matter:27", "lampe": "matter:2" },
    "declencheurs": [ { "type": "evenement", "objet": "molette", "canal": 1 } ],
    "tests": [
      {
        "nom": "3 crans dans le sens horaire depuis 32 %",
        "entree": {
          "declencheur": { "geste": "rotation_horaire", "crans": 3 },
          "objets": { "lampe": { "available": true, "on": true, "brightness_pct": 32 } }
        },
        "attendu": { "actions": [ { "objet": "lampe", "action": "brightness", "valeur": 47 } ] }
      }
    ]
  },
  "nodes": [ "… entrée, table de décision, expression, commande, sortie …" ],
  "edges": [ "…" ]
}
```

- **Rôles** (`objets`) : le graphe parle de `lampe` et de `molette`, pas de `matter:2`. Pour
  refaire le même automatisme sur une autre lampe, on change la liaison, pas le graphe (même
  idée que les blueprints de HA).
- **État** (`etat`) : `inactif`, `observation` (le graphe tourne, les actions sont
  journalisées mais **pas envoyées**), `actif`. Tout nouvel automatisme commence en
  observation.
- **Exécution** quand un déclencheur arrive pendant une exécution en cours : `unique`
  (ignorer), `redemarrer` (annule les minuteries en attente de cet automatisme), `file`.
- **Déclencheurs** :
  - `evenement` : appui de bouton (objet, canal, bouton, geste) ;
  - `etat` : changement d'une valeur (objet, clé, condition facultative, durée `pendant`
    facultative : « pas de présence depuis 10 min ») ;
  - `heure` : heure fixe et jours de la semaine ;
  - `soleil` : lever ou coucher, avec décalage (calcul local, le langage ZEN n'a pas de soleil) ;
  - `intervalle` ;
  - `minuterie` : demandée par l'automatisme lui-même (§ 3.4).
- **Tests** : cas d'entrée et sorties attendues, exécutés à chaque enregistrement (§ 3.9).

### 3.4 Le contrat d'entrée et de sortie des graphes

Entrée (construite par le service à chaque déclenchement ; valeurs d'exemple) :

```json
{
  "declencheur": { "type": "evenement", "objet": "molette", "canal": 1, "geste": "rotation_horaire", "crans": 3 },
  "maintenant": { "iso": "2026-12-17T19:42:10+01:00", "heure": 19, "minute": 42, "jour": 4 },
  "soleil": { "jour": false, "lever": "08:41", "coucher": "16:57" },
  "objets": { "lampe": { "available": true, "on": true, "brightness_pct": 32, "age_s": 12 } },
  "variables": { },
  "maison": { "mode": "presence" }
}
```

Sortie (rendue par le graphe ; tout est facultatif) :

```json
{
  "actions": [ { "objet": "lampe", "action": "brightness", "valeur": 47 } ],
  "variables": { "dernier_reglage": 47 },
  "minuteries": [ { "id": "extinction", "dans_s": 600 } ],
  "annuler_minuteries": [ "extinction" ],
  "note": "molette +3 crans : 32 % → 47 %"
}
```

- Actions admises au départ : lampes `on`, `off`, `toggle`, `brightness` (%), `color_temp`
  (K), `color` (teinte, saturation) ; prises `on`, `off`, `toggle`. Les autres familles
  arrivent avec leurs étapes (§ 5).
- `variables` : mémoire propre à chaque automatisme, conservée en SQLite et rendue à
  l'évaluation suivante. `maison` : variables communes (mode de la maison, réglé par des
  automatismes ou par la page).
- Les valeurs sans fraîcheur sont signalées par `age_s` ; le graphe décide quoi en faire.

### 3.5 Les nœuds personnalisés : choisir les objets dans l'éditeur

Nœuds `customNode` ajoutés à la palette de l'éditeur. **Tous sont purs** : ils lisent le
contexte et ajoutent à la sortie, sans jamais agir pendant l'évaluation. Seul le service
exécute, après la fin du graphe et les garde-fous. La simulation suit donc exactement le
chemin de production, sans l'exécution.

| Nœud | Rôle |
|---|---|
| Appareil — état | Choisir un objet dans le catalogue (ou un rôle) : ses valeurs sont ajoutées à la sortie du nœud |
| Appareil — commande | Choisir objet, action et valeur (constante ou gabarit `{{ … }}`, par exemple `{{ niveau }}`) : ajoute une action |
| Minuterie | Démarrer ou annuler une minuterie de l'automatisme |
| Variable | Écrire une variable de l'automatisme ou de la maison |
| Notification | Message vers le canal de notification (§ 7, question 4) |

Les blocs de décision et de calcul sont ceux de GoRules : table de décision, aiguillage,
expression, sous-graphe (`decisionNode`, pour réutiliser une logique commune comme « est-ce
la nuit ? »).

### 3.6 Les garde-fous

1. **Propriétaire.** `/etc/home-rules/config.toml` liste les objets que le service peut
   commander (au départ : les lampes et les prises de § 2). Une action sur un autre objet
   est refusée et journalisée. Pour Matter, la liste `[control] allow` de la passerelle
   s'applique en plus.
2. **Sorties réservées, refusées dans le code** (non modifiable depuis la page) : sorties
   d'`energy-manager` (topics `W/…` VE.Bus, `rpc` du Shelly DEYE, LG ThinQ, Tongou du
   chauffe-eau, `santuario/toshiba/*/command`, `santuario/toshiba_rules/*`) ; les 10
   disjoncteurs Tongou des groupes AC ; l'ATS ; le portail Remootio. Lecture seule jusqu'à
   une décision explicite de l'utilisateur, appareil par appareil.
3. **Objets protégés** : Frigo 3 (8) et P3 congélateur (25) n'acceptent jamais `off` ni
   `toggle` venant d'un automatisme (proposition, § 7 question 5).
4. **Débit** : plafond d'évaluations par automatisme et par minute, de commandes par objet
   et par minute, et global. Au-delà, l'automatisme passe en `inactif` et le signale.
5. **Cascades** : chaque commande porte son origine. Un changement d'état provoqué par un
   automatisme ne le redéclenche pas lui-même ; profondeur de cascade limitée (3).
6. **Démarrage** : les messages conservés établissent l'état **sans déclencher** ; les
   déclencheurs ne s'arment qu'après cette phase. Les minuteries sont relues depuis SQLite.
   Les déclencheurs horaires manqués pendant un arrêt ne sont pas rejoués.
7. **Idempotence** : pas de commande si l'objet est déjà dans l'état demandé (sauf
   `forcer`).
8. **Objet indisponible** : l'action n'est pas envoyée, le journal le dit (pas de rafale de
   nouvelles tentatives).
9. **Nœud Function** : refusé à l'enregistrement au départ (QuickJS et son module `http`
   permettraient du code arbitraire avec accès réseau depuis une page sans authentification).
   S'il est autorisé plus tard : requêtes HTTP interceptées et refusées
   (`with_http_handler`), délai réduit à quelques centaines de millisecondes.

### 3.7 Stockage et versions

- Source de vérité : un fichier par automatisme dans `/var/lib/home-rules/automatismes/`.
  Modifier un fichier à la main puis « Relire » (page ou `POST /api/relire`) : le fichier est
  compilé (`compile()`) et testé ; s'il est invalide, la version précédente reste en service
  et l'erreur s'affiche.
- SQLite `home-rules.db` : versions de chaque automatisme (enregistrées à chaque
  modification, restauration en un clic), journal des exécutions (déclencheur, entrée,
  sortie, décisions des garde-fous, durée ; trace complète à la demande), minuteries,
  variables. Journal gardé 30 jours.
- Dans le dépôt : `contrib/home-rules/exemples/` (automatismes d'exemple avec leurs tests).
- Sauvegarde : le dossier et la base, comme pour `matter-history.db`.

### 3.8 L'éditeur visuel

- Page web construite avec Vite, React 18 et `@gorules/jdm-editor` 1.52.0
  (`contrib/home-rules/ui`, `package-lock.json` dans le dépôt). Fichiers construits servis
  par `home-rules` sur le port **8092** du réseau local (en-têtes COOP et COEP posés par le
  service), avec un lien depuis le menu de `daly-bms-server`.
- Pourquoi pas dans `daly-bms-server` : chaque retouche de l'éditeur imposerait de
  redéployer le maître RS485 (et `energy-manager` avec lui). La page Matter a demandé six
  redéploiements les 16 et 17/12.
- Écrans :
  - **Automatismes** : liste, état (inactif, observation, actif), dernier déclenchement,
    erreurs, bascule d'état ;
  - **Éditeur** : graphe GoRules, panneau des déclencheurs et des rôles, catalogue d'objets
    à glisser sur le graphe ;
  - **Simulateur** : contexte tiré de l'état réel ou modifié à la main, évalué par le moteur
    Rust du service, trace nœud par nœud, actions qui *seraient* envoyées ;
  - **Tests**, **Versions** (différences, restauration), **Journal** (exécutions et
    traces), **Objets** (pièces, propriétaire, protégés).
- Page sans authentification, comme les autres pages du Pi5 (décision de l'utilisateur du
  14/12 : réseau local seulement). Ici elle donne accès aux actionneurs (§ 7, question 3).

### 3.9 Les tests

- Tests Rust du service : déclencheurs, garde-fous, minuteries, normalisation des
  événements, lecture des fichiers.
- Tests de chaque automatisme (`santuario.tests`) : exécutés à l'enregistrement ; un
  automatisme dont un test échoue ne peut pas passer en `actif`. Pour une table de décision à
  entrées booléennes, test de toutes les combinaisons, comme le test de parité de juin
  (16/16).
- Banc de la page dans Chrome sans affichage, sur le modèle de `scripts/matter-page-bench`
  (appels simulés, aucune écriture vers la production).

## 4. Premiers automatismes : boutons, prises, lumières

Propositions à valider : **les correspondances boutons → appareils sont le choix de
l'utilisateur** (§ 7, question 1).

| # | Automatisme | Blocs utilisés | Étape |
|---|---|---|---|
| A1 | Molettes B1, B2, B3 : par canal, ↻ +5 % par cran, ↺ −5 % par cran (entre 1 et 100 %), appui = marche/arrêt de la lampe liée | table de décision (geste → action, pas), expression (nouveau niveau), commande | 3 |
| A2 | BILRESA chambre : bouton 1 = marche/arrêt de la lampe de la chambre, bouton 2 = tout éteindre dans la pièce | aiguillage, commande | 3 |
| A3 | Bouilloire : arrêt de la prise 2 min après la fin de chauffe (puissance passée au-dessus de 1000 W puis sous 5 W) | déclencheur d'état avec durée, variable | 5 |
| A4 | Lave-linge : message de fin de cycle (sous 3 W pendant 3 min après plus de 50 W) | déclencheur d'état avec durée, notification | 5 |
| A5 | Présence → lumière : à l'arrivée, si la luminosité est faible, allumer ; sans présence pendant N min, éteindre | minuterie, `redemarrer` | 5 |
| A6 | Frigo 3 et P3 congélateur : message si la prise est indisponible plus de 30 min ou à 0 W plus de 2 h (surveillance seule, jamais de commande) | déclencheur d'état avec durée, notification | 5 |

Pour A1, la réactivité dépend de ce que la molette envoie : si elle n'envoie que la fin de
geste (`multi_press_complete`), la lampe change une fois la rotation finie ; si elle envoie
aussi `multi_press_ongoing` pendant la rotation, le réglage peut suivre la main. À mesurer
à l'étape 2.

## 5. Étapes

Chaque étape se termine par un relevé de son critère de réussite. Les valeurs entre
parenthèses sont des prévisions, à confronter à la mesure.

1. **Essai du moteur sur le Pi5, sans service.** Copie de travail sur le NVMe ; un petit
   programme charge les exemples A1 et A2, les compile, les évalue avec trace, et mesure.
   - Attendu : compilation à froid de 8 à 15 min (`-j 2`, QuickJS en C compris : la copie
     matter-rust a pris 10 min) ; évaluation d'un graphe de 4 à 5 nœuds sous la
     milliseconde ; mémoire résidente sous 40 Mo.
   - Si l'évaluation dépasse 10 ms ou la mémoire 100 Mo : le constat est rapporté avant de
     continuer, avec sa cause mesurée.
   - Vérifier aussi : un fichier enregistré par l'éditeur GoRules est relu sans perte (la
     clé `santuario` survit à un aller-retour).
2. **Service en observation.** Ingestion MQTT, catalogue, déclencheurs `evenement`,
   `etat`, `heure`, `intervalle`, contrat de sortie, garde-fous, journal SQLite, API
   locale ; service systemd installé avec l'accord de l'utilisateur, **tous les
   automatismes en observation** (aucune commande envoyée).
   - Attendu sur 24 h avec des appuis réels sur B1 à B3 : une évaluation par appui, décisions
     conformes aux tests, zéro commande envoyée, PID de production inchangés, mémoire stable.
   - Relever les événements réellement émis par les molettes pendant une rotation (§ 4).
3. **Boutons actifs.** A1 et A2 passent en `actif` avec l'accord de l'utilisateur.
   - Attendu sur 20 appuis : délai entre l'événement reçu et le nouvel état publié par la
     lampe sous 1 s dans 95 % des cas (ping des lampes : 47 à 142 ms), aucune commande en
     double, aucune action sur un objet non autorisé.
4. **Éditeur visuel.** Page sur :8092 avec les nœuds d'objets, le simulateur, les tests,
   les versions et le journal ; banc dans Chrome.
   - Attendu : un automatisme créé entièrement dans la page et le même écrit à la main
     donnent le même fichier et les mêmes décisions ; enregistrer sans rien modifier ne
     change pas le fichier.
5. **Minuteries, heure, soleil, présence, notifications** : A3 à A6, en observation puis
   actifs un par un.
6. **Consommations.** Le service lit l'énergie (SOC, production PV, consommation, état du
   chauffe-eau publié par `energy-manager`) et pilote des prises non essentielles (P1, P2,
   P4) : délestage la nuit sous un SOC donné, marche sur surplus. Le chauffe-eau
   d'`energy-manager` reste prioritaire sur le surplus : les automatismes lisent son état
   avant de consommer.
7. **Extension aux autres appareils**, une famille à la fois : portes BLE (déclencheurs),
   capteurs Toshiba (lecture), Tasmota non critiques, nouveaux appareils Matter. Pour chaque
   nouvel actionneur : vérifier qu'aucun autre pilote ne le commande (HA, `energy-manager`,
   NeoMind), puis l'ajouter aux propriétaires.
8. **Règles d'`energy-manager`** : non migrées. Seulement sur demande de l'utilisateur, et
   alors d'abord en parallèle sans commande, avec un test de parité sur toutes les
   combinaisons avant toute bascule.

## 6. Risques

| # | Risque | Mesure |
|---|---|---|
| R1 | Le moteur est sans état : déclencheurs, minuteries et cascades sont à écrire et à tester | Service petit, tests à chaque étape, observation avant activation |
| R2 | Projet tenu par un seul éditeur, contributions extérieures refusées | Version épinglée ; le format JDM est du JSON lisible, les automatismes restent récupérables |
| R3 | Code JavaScript avec accès réseau (nœud Function) | Refusé au départ (§ 3.6, point 9) |
| R4 | Moteur WASM de l'éditeur (0.23.1) différent du moteur Rust (2.1.8) | Simulation, validation et tests toujours par le moteur Rust du service |
| R5 | Deux pilotes pour un même appareil ; broker sans ACL | Propriétaires et sorties réservées dans le code ; commandes Matter par l'API de la passerelle ; ACL Mosquitto = décision séparée (elle demande des comptes pour tous les clients du broker) |
| R6 | Page sans authentification qui commande des actionneurs | Réseau local seulement ; objets protégés ; question 3 |
| R7 | Charge de compilation sur le Pi5 (119 crates, QuickJS en C) | `nice -n 19`, `-j 2`, jamais en même temps qu'un build de production |
| R8 | Appareils endormis ou indisponibles (L1 indisponible le 17/12, détecteurs lents à se réabonner) | `available` et `age_s` dans le contexte ; action non envoyée à un objet indisponible |
| R9 | Heure et soleil : rien dans ZEN pour le soleil ; changements d'heure | Calcul local du soleil, fuseau Europe/Paris pour `maintenant` |

## 7. Questions pour l'utilisateur

1. **Correspondances** : quelle lampe (ou prise) pour chaque canal de B1, B2 et B3, et pour
   les deux boutons du BILRESA chambre ? Proposition : A1 et A2 (§ 4).
2. **Éditeur** : page séparée sur le port 8092 avec un lien depuis le menu (recommandé), ou
   page intégrée à `daly-bms-server` ?
3. **Accès à l'éditeur** : sans authentification comme les autres pages, ou un mot de passe
   pour les écrans qui modifient les automatismes ?
4. **Notifications** (A4, A6) : le bot Telegram déjà en service (copie du jeton dans
   `/etc/home-rules/`, lisible par root seulement), ou un autre canal ?
5. **Objets protégés** : Frigo 3 et P3 congélateur jamais éteints par un automatisme ?
   D'autres prises à protéger ?
6. **Pièces** : la liste des pièces, pour ranger les objets et écrire « tout éteindre dans
   la pièce ».
7. **Nom** : `home-rules` pour le service et le dossier, ou un autre nom ?

## 8. Sources (lues le 17/12/2026)

- https://gorules.io/open-source/rust-rules-engine
- https://github.com/gorules/zen (README) et https://docs.rs/zen-engine/latest/zen_engine/
- Code source de `zen-engine` 2.1.8, `zen-types` 2.1.8 et `zen-expression` 2.1.8 (crates.io)
- https://docs.gorules.io/learn/authoring/decision-graphs, et les pages types de nœuds,
  format JDM, tables de décision, nœuds Function, fonctions et dates du langage ZEN,
  éditeur JDM, logiciel libre et BRMS
- https://github.com/gorules/jdm-editor et le paquet npm `@gorules/jdm-editor` 1.52.0
  (fichier `index.d.ts`)
- Ce dépôt : commits e6385d3 et 3da9059 (essai de juin), `docs/etude-moteur-flux-alertes.md`,
  `docs/TRANSITION-matter-pi5.md`, `contrib/matter-gateway/README.md`
