# Étude — moteur de flux et d'alertes unifié sur le Pi5 (14/12/2026)

> **Statut : étude.** Rien n'a été installé ni modifié sur le Pi5 pour cette étude.
> EdgeLinkd et C.A.F.E. n'y sont pas présents.
>
> **Décision de l'utilisateur (14/12/2026)** : lancer la variante recommandée (§ 6), sans la
> migration des appareils BLE et Matter, qui fait l'objet d'un chantier séparé. Les travaux
> commencent par la brique A (§ 8, étapes A1 à A4).
> Avancement et reprise de session : [TRANSITION-alertengine-v2.md](./TRANSITION-alertengine-v2.md).
>
> **Décision de l'utilisateur (15/12/2026), qui remplace la brique B ci-dessous** : plus
> d'EdgeLinkd en processus séparé à partir de B1. Le lot B se fera avec **NeoMind**
> ([camthink-ai/NeoMind](https://github.com/camthink-ai/NeoMind)), toujours en processus
> séparé. Raisons : retirer Home Assistant à terme ; développer vite des solutions edge
> reliant caméras, capteurs et contrôleurs au Pi5 et à Victron ; avoir l'interaction LLM.
> Ce qui est dit ici d'EdgeLinkd (§ 3.1, § 6 B et C, § 6.1, § 7, § 8 B1, § 9, § 10) reste à
> titre d'historique. Pour NeoMind (caractéristiques, contraintes et points à mesurer en
> B1), voir [TRANSITION-alertengine-v2.md](./TRANSITION-alertengine-v2.md) § 4.2.
>
> **Demande** : réunir dans le binaire Rust du Pi5 les règles d'energy-manager, les règles
> des climatiseurs Toshiba et les alertes Telegram dans un moteur de flux unifié :
> edgelink-core embarqué, nœuds façon Alertmanager (évaluateur PromQL, routage, silences,
> notifications) avec état en redb, éditeur visuel C.A.F.E. et transpileur Rust.
> **Objectif final** précisé par l'utilisateur : se passer de Home Assistant. HA sera
> retiré et tous les appareils BLE et Matter-over-Thread seront migrés sur le Pi5. Cette
> migration est un chantier séparé, hors de cette étude (§ 6.1).
>
> Documents liés : [evaluation-outils-flows-rust.md](./evaluation-outils-flows-rust.md)
> (décision du 04/12/2026), [alertes.md](./alertes.md),
> [app-energy-manager.md](./app-energy-manager.md),
> [toshiba-mise-en-service-shorai.md](./toshiba-mise-en-service-shorai.md) § 8.

## 1. Synthèse

| Brique proposée | Faisable ? | Constat déterminant | Recommandation |
|---|---|---|---|
| edgelink-core embarqué dans le binaire | Oui techniquement : crate publiée sur crates.io le 11/12/2026, moteur utilisable sans éditeur | Seul `daly-bms-server` a redb et PromQL en interne. C'est aussi le seul maître RS485 et la source des BMS pour le GX, compilé en `panic = "abort"`. Le moteur est jeune : v4 → v5 en un mois, et 253 commits sur 263 viennent d'un seul auteur | Ne pas l'embarquer dans `daly-bms-server`. Si un moteur de flux est voulu : EdgeLinkd en **processus séparé**, comme décidé le 04/12 |
| Nœuds façon Alertmanager (PromQL, groupement, silences, routage) | Oui | Ne dépend pas d'EdgeLink : le PromQL s'appelle directement dans `daly-bms-server` | Faire **évoluer l'AlertEngine** en Rust (§ 6, brique A) |
| État des alertes et silences dans redb | Possible | redb est indisponible pendant sa récupération après un arrêt brutal, vidé en cas de quarantaine, et n'admet qu'un écrivain à la fois. SQLite est déjà en place pour les alertes | Garder **SQLite** pour l'état et les silences. Écrire dans redb seulement des séries `ALERTS` pour Grafana |
| Éditeur C.A.F.E. + transpileur Rust | Non adapté | C.A.F.E. compile des graphes en automatisations **Home Assistant** et ne fonctionne que dans HA, ce qui va contre l'objectif. EdgeLinkd embarque déjà l'éditeur Node-RED | **Ne pas adapter C.A.F.E.** |
| Règles existantes (énergie, Toshiba) | — | 103 tests unitaires, décisions critiques (DEYE, chauffe-eau). Un moteur de règles générique a déjà été retiré en 06/2026 pour résultats faux | **Les garder en Rust.** Le moteur de flux ne reçoit que des automatismes nouveaux et non critiques |

**En une phrase** : il est recommandé de séparer les trois briques plutôt que de les fusionner.
Les alertes évoluent en Rust natif dans `daly-bms-server`. Un moteur de flux, s'il est voulu
pour remplacer les automatismes de HA, tourne à part avec son propre éditeur. Les règles
critiques restent en Rust.

**Ce qui conditionne vraiment l'abandon de Home Assistant** n'est pas le moteur. Ce sont les
appareils qui n'arrivent aujourd'hui qu'à HA (§ 2.4) : chacun doit d'abord publier sur le
broker du Pi5.

## 2. État actuel (vérifié dans le code et sur HA le 14/12/2026)

### 2.1 Où vivent les règles

| Famille | Processus, fichier | Déclenchement | État en cours | Persistance |
|---|---|---|---|---|
| Alertes BMS (9 règles) | `daly-bms-server`, `bridges/alerts.rs` | Chaque lot de snapshots BMS (bus interne), **sans PromQL** | En mémoire : temporisation `for:`, hystérésis, cooldown | Journal SQLite `alert_events` |
| Bilan quotidien 21:00 | `daly-bms-server`, `bridges/daily_report.rs` | Horaire | — | Lit metrics-store (`Reader`, `spawn_blocking`) |
| Énergie : DEYE, chauffe-eau, courant de charge… | `energy-manager`, `logic/*/rules.rs` | Ticks de 1 s à 5 min, MQTT | Mémoire et MQTT retenu | MQTT retenu `santuario/persist/*` |
| Toshiba : créneaux, budget 900 W, régulation | `energy-manager`, `logic/toshiba_ac/schedule.rs` (1 586 lignes) | Tick de 10 s | Mémoire | Configuration retenue sur MQTT, éditée depuis `/dashboard/toshiba` |

Tests unitaires : 103 dans `energy-manager` (dont 38 pour Toshiba), 90 dans
`daly-bms-server`, 57 dans `metrics-store`.

### 2.2 redb et PromQL

- `metrics-store` (redb 4.1) ouvre la base. L'`Arc<redb::Database>` y est **privé**. On
  y accède par `reader()` (lecture) et `writer()` (file vers un thread d'écriture qui valide
  par lots de 500 échantillons ou toutes les 250 ms).
- Un seul processus peut ouvrir le fichier, et une seule transaction d'écriture s'exécute
  à la fois.
- La base s'ouvre en tâche de fond. Après un arrêt brutal, sa récupération peut durer
  plusieurs minutes. Pendant ce temps, `metrics_store()` vaut `None` et les lectures
  répondent « backend not ready ». Une base corrompue est mise en quarantaine et
  remplacée par une base vide (CLAUDE.md § 8).
- PromQL : `metrics_store::promql::{parse_and_validate, Evaluator}`. L'évaluation est
  **synchrone** et `daly-bms-server` l'exécute sous `spawn_blocking`
  (`state.rs`, `dispatched_query_*`). La liste blanche couvre notamment `*_over_time`,
  `rate`, `increase`, `delta`, `changes`, `absent` et `absent_over_time`.
- `energy-manager` ne dépend pas de `metrics-store`. Il ne peut lire en PromQL que par
  HTTP (`/api/v1/query`).

### 2.3 Contraintes d'exploitation qui pèsent sur l'étude

- **`daly-bms-server`** :
  - seul maître des deux ports RS485, et source des BMS pour le GX ;
  - profil release en `panic = "abort"` ;
  - `WatchdogSec=60`, `MemoryHigh=256M`, `MemoryMax=512M` (environ 125 Mo de RSS le 14/12) ;
  - `RuntimeMaxSec=86400` : redémarré au moins une fois par jour, ce qui efface l'état en
    mémoire des alertes (temporisations et cooldowns).
- **`energy-manager`** : `MemoryMax=100M`, `PartOf=daly-bms.service`.
- **API HTTP sans authentification** : `api_key` n'est jamais appliquée et le CORS vaut
  `Any` (audit 2026-06 § 2, en attente). Un point d'API qui rechargerait des flux à chaud
  serait donc ouvert à tout le réseau local.
- **Plus de CI** : le répertoire `.github` a été supprimé (commit `85c4ab5`). CLAUDE.md
  § 9, règle 15, ne correspond plus à la réalité. Les tests se lancent à la main.
- **Antécédent** : `rust-rule-engine` avec des fichiers `.grl` rechargés à chaud a été
  retiré en 06/2026. Son modificateur `no-loop` donnait des résultats faux (7 combinaisons
  sur 16 pour `deye_command`), et le relais DEYE est resté bloqué 4 h en `Lockout`
  ([app-energy-manager.md](./app-energy-manager.md) § 4).

### 2.4 Ce que Home Assistant fait aujourd'hui pour cette installation

Les automatisations HA ont été lues par l'API, sans rien modifier.

| Automatisation | État | Rôle | Constat |
|---|---|---|---|
| Température chambre 2 vers règles Shorai-32 | Active, dernier déclenchement le 14/12 à 10:51 | Publie la température du Thingy:53 (Matter) sur `santuario/toshiba_rules/room/Shorai-32` | **Seule dépendance active du Pi5 envers HA** |
| DEYE – appliquer l'état marche/arrêt ; DEYE – appliquer la consigne de puissance | Actives (package `deye_surproduction.yaml`) | Commandent les DEYE 250/251 : marche/arrêt et limitation de puissance | Les entités cibles n'existent pas dans HA (réponse 404) : aucune commande possible aujourd'hui. `sensor.deye_consigne_cible` = 100 %, raison « donnees indisponibles ». Si ces entités revenaient, les DEYE auraient **deux pilotes**, ce package et le relais Shelly d'energy-manager |
| CE – … (3 automatisations) | Indisponibles | Ancien pilotage du chauffe-eau | — |
| Water heater – apply target mode and setpoint | Désactivée | Idem | — |
| Export entités quotidien | Active | Script `export_entities_csv` à 23:30 | Utilitaire propre à HA |

Sources qui n'arrivent qu'à HA : le Thingy:53, en Matter. Les autres projets de
l'installation passent aussi par HA, par exemple des capteurs BLE et des radars sous
ESPHome. **Leur inventaire précis reste à faire** (étape D1). À l'inverse, le firmware
Toshiba et le pont Aqara FP2 publient déjà directement en MQTT, sans HA.

## 3. Projets externes : vérification sur les sources

### 3.1 EdgeLinkd (`oldrev/edgelinkd`)

| Point | Constat |
|---|---|
| Licence | Apache-2.0 (dépôt et crate) |
| Activité | Créé le 09/07/2025 ; 145 étoiles, 25 forks, 19 tickets ouverts. 263 commits : 253 de l'auteur principal, 9 de dependabot, 1 d'un contributeur externe. Dernier commit sur `master` le 14/11/2026 |
| Versions | v4.1.16 (18/10/2026), puis v5.0.9 (13/11/2026), plus des versions nightly. Binaires publiés pour aarch64, armv7 et x86_64 (archive aarch64 de 68 Mo, éditeur compris) |
| crates.io | `edgelink-core` 5.0.9 et `edgelink-macro` publiés le **11/12/2026** (première version, 6 téléchargements). L'éditeur (`edgelink-web`) n'est pas publié |
| Structure | `crates/core` (≈ 38 500 lignes), `crates/macro`, `crates/web` (éditeur et API Node-RED), `crates/pymod`, `node-plugins/*` |

**Utilisable comme bibliothèque ? Oui.**

- `Engine::with_json` / `with_flows_file`, `start` / `stop` / `restart`, `redeploy_flows`
  (rechargement à chaud), `inject_msg`, bus d'événements, canaux de debug et d'état.
- **Nœuds écrits dans une autre crate** : macro `#[flow_node("nom")]` et trait
  `FlowNodeBehavior` (exemple : `node-plugins/edgelink-nodes-dummy`). Ils sont enregistrés
  par `inventory` à l'édition de liens.
- **Stockage de contexte** : trait asynchrone `ContextStore`, avec les fournisseurs
  `memory` et `localfs`. Un fournisseur redb ou SQLite s'enregistrerait de la même façon.
- **Fonctionnalités désactivables à la compilation** : `js` (nœud function, QuickJS écrit
  en C), `jsonata`, `nodes_network` (MQTT, HTTP, TCP, UDP, WebSocket), `nodes_parser`,
  `nodes_storage`. Le nœud **`exec`** (commandes système) n'est derrière aucune
  fonctionnalité : il est toujours compilé avec le moteur.

**Écarts avec ce dépôt** :

- journalisation par `log`, alors que ce dépôt utilise `tracing` ;
- `rumqttc` 0.24 au lieu de 0.25, et `reqwest` 0.11 au lieu de 0.12 : le binaire
  contiendrait deux versions de chacune, donc deux piles HTTP (hyper 0.14 et 1.x) ;
- édition 2024, Rust ≥ 1.88 : compatible avec la toolchain épinglée (1.94.1) ;
- axum 0.8 : même version majeure que ce dépôt.

### 3.2 C.A.F.E. (`FezVrasta/cafe-hass`)

- **Identification** : `https://fezvrasta.github.io/cafe/` n'est que le site vitrine (dépôt
  `FezVrasta/cafe`, sans licence). Le code est dans `FezVrasta/cafe-hass`.
- **Nom** : « Complex Automation Flow Editor — Visual logic for Home Assistant, with 0%
  overhead ».
- **Projet** : licence MIT ; 1 752 étoiles, 40 forks, 19 tickets ouverts. Créé le
  09/01/2026, dernière version v0.10.1 le 25/09/2026. Le README le dit « still in beta ».
- **Nature** : c'est une intégration HACS (`custom_components/cafe` et un panneau dans HA),
  pas un moteur d'exécution. Son README le dit en ces termes : « C.A.F.E. is not an
  execution engine; it is a specialized compiler ». Le graphe est compilé en
  automatisations HA natives (séquence simple, ou machine à états `repeat`/`choose`), et
  peut être relu depuis le YAML avec placement automatique des nœuds.
- **Technique** : TypeScript, React 18, `@xyflow/react` 12, zustand, Zod, Radix, Tailwind,
  Vite, Yarn 4. Trois paquets : `frontend`, `shared` (schémas Zod) et `transpiler`
  (`FlowTranspiler.ts`, stratégies `native` et `state-machine`, `YamlParser`).
- **Modèle de données** : nœuds `trigger`, `condition`, `action`, `delay`, `wait` et
  `set_variables`, dont les données sont typées par les schémas HA
  (`HATriggerSchema`…). Les métadonnées du graphe sont celles d'une automatisation HA
  (modes `single`, `queued`, `parallel`…). L'éditeur se connecte à HA par
  `home-assistant-js-websocket` (`HassContext`, ≈ 500 lignes) pour lister les entités et
  les services.

**Conséquences** :

- Le résultat de C.A.F.E. est du YAML d'automatisation qui ne s'exécute que dans HA. Il
  est **incompatible avec l'objectif de se passer de HA**.
- « Remplacer le catalogue de blocs HA » reviendrait à réécrire les schémas, les
  formulaires des nœuds, la connexion et le transpileur. Seul le canevas React Flow
  serait conservé.
- Les deux modèles diffèrent :
  - C.A.F.E. suit le modèle des automatisations HA (déclencheur, puis conditions, puis
    actions, avec attentes et modes d'exécution) ;
  - EdgeLink suit le modèle Node-RED : des messages circulent entre des nœuds.

  Un transpileur de l'un vers l'autre serait un développement nouveau, sans équivalent
  existant.
- EdgeLinkd embarque déjà l'éditeur Node-RED 5.0.9, qui modifie directement le format
  qu'il exécute.
- Le principe de C.A.F.E. est de compiler l'édition visuelle vers une logique native au
  lieu d'ajouter un moteur. C'est le choix que ce projet a déjà fait en 06/2026, avec les
  règles en Rust pur.
- La page Visualisation du Pi5 utilise déjà React 18 et ReactFlow 11, chargés par CDN
  sans chaîne de compilation npm. Un éditeur fait maison sur cette base resterait possible
  plus tard, sans reprendre C.A.F.E.

### 3.3 Licences

Apache-2.0 (EdgeLink, éditeur Node-RED) et MIT (C.A.F.E.) sont compatibles avec la licence
MIT du dépôt. Apache-2.0 impose de conserver les avis de licence et le fichier NOTICE en
cas de redistribution. Les licences ne posent aucun obstacle.

## 4. La proposition point par point

| Point de la proposition | Constat | Conséquence |
|---|---|---|
| Intégrer edgelink-core comme dépendance Cargo | Possible depuis le 11/12/2026. « Extraire les crates du moteur » est inutile : moteur et éditeur sont déjà séparés | — |
| Partager l'instance `Arc<redb::Database>` | Seul `daly-bms-server` ouvre redb, et l'`Arc` est privé à `metrics-store` | Il faudrait embarquer le moteur dans `daly-bms-server`, ou étendre l'API de `metrics-store` (tables supplémentaires), ou passer par HTTP depuis un autre processus |
| Partager le runtime Tokio | Un nœud qui bloque (boucle, appel synchrone, JavaScript) occupe un worker du runtime qui sert aussi le bus RS485 et l'API. Avec `panic = "abort"`, une panique d'un nœud arrête tout le processus | Risque direct sur la chaîne BMS → GX |
| Nœud PromQL sans passer par HTTP | Faisable dans `daly-bms-server` (`Evaluator` synchrone sous `spawn_blocking`). Depuis un autre processus : `/api/v1/query` | Faisable **sans** EdgeLink |
| Latence de quelques microsecondes | Le writer valide par lots (≤ 250 ms), les sources arrivent toutes les 1 à 5 s, les règles s'évaluent toutes les 1 à 10 s | Gain sans effet pour ces règles |
| Silences et état dans redb, « sans ajouter de dépendance » | SQLite (`rusqlite`) est déjà utilisé pour les alertes. redb est absent pendant sa récupération, vidé en quarantaine, et son unique écrivain est partagé avec les métriques | Moins robuste que SQLite pour cet usage |
| Séries `ALERTS` / `ALERTS_FOR_STATE` pour Grafana | Faisable avec le writer existant (séries ordinaires). Un sélecteur simple passe la liste blanche PromQL | **Bonne idée**, indépendante du reste et peu coûteuse |
| Frontend C.A.F.E. servi en statique, sans mémoire consommée au repos | Vrai pour l'éditeur. Le moteur et le runtime JavaScript éventuel restent, eux, en mémoire | — |
| Remplacer le catalogue de blocs HA | Le couplage à HA est dans les schémas, le transpileur et la connexion | Voir § 3.2 |
| Transpileur Rust à la sauvegarde, puis rechargement à chaud | `redeploy_flows` existe, mais l'API HTTP n'est pas authentifiée | Un point de rechargement suppose de traiter d'abord l'audit § 2 |

## 5. Où placer le moteur, et que deviennent les règles existantes

### 5.1 Trois emplacements possibles

| | Dans `daly-bms-server` | Dans `energy-manager` | Processus séparé (`edgelinkd`) |
|---|---|---|---|
| Accès redb et PromQL | Direct | HTTP local | HTTP local |
| Effet d'une panne du moteur | Arrêt du maître RS485 et des données BMS vers le GX | Arrêt des règles DEYE, chauffe-eau et Toshiba (filet de secours pour les DEYE : leur auto-coupure à 51,5 Hz) | Aucun effet sur l'existant |
| Mémoire | Sous `MemoryHigh=256M`, avec un palier actuel d'environ 100 à 125 Mo | `MemoryMax=100M` à relever | Budget propre, à mesurer |
| Ports série | Accès hérité (groupe `dialout`), contraire au garde-fou du 04/12 | Pas d'accès | Pas d'accès (compte dédié) |
| Mise à jour du moteur | Recompilation et redémarrage du serveur | Recompilation et redémarrage d'energy-manager | Indépendante |
| **Verdict** | **À exclure** | Possible plus tard, après mesure | **Recommandé pour un essai** |

### 5.2 Règles existantes : réécrire ou cohabiter

- **Réécrire en flux** : non recommandé.
  - On perdrait les 103 tests et les vérifications du compilateur.
  - On reviendrait au modèle retiré en 06/2026.
  - Les règles DEYE et chauffe-eau reposent sur des minuteries, des contrôles de fraîcheur,
    des verrous et des budgets d'énergie. Elles seraient difficiles à exprimer sans nœuds
    function en JavaScript.
- **Cohabiter** : recommandé.
  - Les règles Rust restent telles quelles.
  - Le moteur de flux ne prend que des automatismes nouveaux et non critiques : confort,
    notifications, scénarios, et ceux repris de HA.
  - Règle de séparation : **un seul pilote par actionneur**. Ces sorties sont réservées aux
    règles Rust :
    - les topics `W/{pid}/…` (VEBus) ;
    - `{shelly_deye_id}/rpc` ;
    - les commandes LG ThinQ ;
    - `santuario/toshiba/<node>/command` et `santuario/toshiba_rules/*`.
  - Le moteur de flux ne doit jamais y publier. Pour le garantir sans dépendre d'une
    convention, on peut poser une liste de contrôle d'accès (ACL) Mosquitto sur son
    compte MQTT ; la configuration actuelle de Mosquitto reste à vérifier.

## 6. Architecture recommandée

Trois briques indépendantes, chacune avec sa propre décision :

```
daly-bms-server                 (inchangé pour le RS485 et l'API)
├── AlertEngine v2              ← règles PromQL déclarées dans config.toml
│     état, silences, journal : SQLite (alerts.db)
│     séries ALERTS{…}          → metrics-store → annotations Grafana
│     notifications             → Telegram (existant) + MQTT santuario/alerts/…
└── metrics-store (redb) + PromQL

energy-manager                  (inchangé : règles Rust énergie + Toshiba)

edgelinkd                       (optionnel, processus séparé, compte dédié, sans port série)
├── MQTT                        (ACL : topics autorisés seulement)
├── HTTP local                  → /api/v1/query (PromQL), API du Pi5
└── éditeur Node-RED intégré
```

**A — AlertEngine v2, en Rust natif dans `daly-bms-server`**

- Règles PromQL déclarées dans la configuration (`[[alerts.rules]]` : expression, `for`,
  `keep_firing_for`, sévérité, étiquettes, texte), évaluées à intervalle fixe sous
  `spawn_blocking`.
- Les 9 règles actuelles restent évaluées sur les snapshots : elles sont immédiates et ne
  dépendent pas de redb.
- États `pending` / `firing` persistés : ils ne sont plus remis à zéro par le redémarrage
  quotidien (`RuntimeMaxSec`).
- Silences par règle ou par étiquettes, avec échéance, créés depuis `/dashboard/alerts`.
- Groupement (par exemple, un seul message pour les trois packs) et inhibition simple
  (`soc_critical` masque `soc_low`).
- Routage par sévérité vers Telegram et vers un topic MQTT, qu'un moteur de flux pourra
  consommer plus tard.
- Séries `ALERTS` écrites dans redb, pour les annotations Grafana.
- Exemples de règles nouvelles que cela permet :
  - source muette : `source_last_update_age_seconds{source="…"}` et
    `em_source_last_update_age_seconds`, déjà exposées ;
  - données absentes : `absent_over_time(…)` ;
  - moyenne glissante : `avg_over_time(house_power_w[15m])`.

**B — Moteur de flux, optionnel : EdgeLinkd en processus séparé**

- Conforme à la décision du 04/12.
- Usage : les automatismes domotiques qui quitteront HA.
- Accès au PromQL :
  - soit par le nœud `http request` et JSONata sur `/api/v1/query` ;
  - soit par des nœuds Rust dédiés, compilés avec `edgelinkd` dans une crate de plugins.
    Cela implique une compilation maison au lieu du binaire officiel.

**C — Édition**

- Pour les flux : l'éditeur intégré d'EdgeLinkd.
- Pour les règles Rust : le modèle déjà en service sur `/dashboard/toshiba`, c'est-à-dire
  des formulaires qui modifient une configuration retenue. Il s'étend aux règles
  d'alerte et aux silences.
- Pas de C.A.F.E.

**D — Prérequis à l'abandon de HA (indépendant du moteur)**

- Chaque source qui n'arrive qu'à HA doit parvenir au broker du Pi5.
- Le Thingy:53 est en Matter : sans HA, il faudrait un contrôleur Matter sur le Pi5.
  L'OTBR y est préparé mais désactivé.
- Les nouveaux capteurs de pièce annoncés pour les Toshiba peuvent être choisis pour
  publier directement en MQTT.

### 6.1 Cible après le retrait de Home Assistant

Le Pi5 devient le centre de la maison. Chaque couche a un seul rôle, et MQTT est le seul
point d'entrée des appareils :

```
 Appareils
 ├── BLE (capteurs, via proxys ou récepteur du Pi5)  ┐
 ├── Matter-over-Thread (OTBR + contrôleur Matter)   ┤ chantier séparé :
 │                                                   ┘ pont de chaque type vers MQTT
 ├── Tasmota / Shelly, Toshiba (ESP32), Aqara FP2     déjà en MQTT
 └── Victron (GX, pont MQTT), RS485 (BMS, ET112, ATS) déjà sur le Pi5
          │
          ▼
 Mosquitto (Pi5) ── bus unique des mesures et des commandes, ACL par compte
          │
          ├──► daly-bms-server ──► metrics-store (redb) ──► Grafana (historique unique)
          │        └── AlertEngine v2 : règles BMS + règles PromQL sur toutes les séries,
          │            silences, groupement, inhibition ──► Telegram + santuario/alerts/…
          │
          ├──► energy-manager : règles critiques en Rust testé
          │        (DEYE, chauffe-eau, courant de charge, Toshiba)
          │
          └──► EdgeLinkd (processus séparé) : automatismes de confort repris de HA
                   (présence, scénarios, notifications), éditeur visuel intégré,
                   jamais sur les sorties réservées aux règles Rust (§ 5.2)
```

| Couche | Rôle | Couvert par |
|---|---|---|
| Intégration des appareils BLE et Matter | Faire publier chaque appareil sur MQTT | Chantier séparé |
| Bus | Mosquitto, ACL par compte | Existant, ACL à poser |
| Historique | redb et Grafana : toute série publiée devient consultable | Existant |
| Alertes | Une seule chaîne pour toute la maison | Brique A |
| Règles critiques | Énergie et Toshiba en Rust | Existant, inchangé |
| Automatismes de confort | Remplacent les automatisations de HA | Brique B |

## 7. Risques

| # | Risque | Variante concernée | Gravité | Mesure |
|---|---|---|---|---|
| R1 | Panne ou blocage du moteur dans le processus maître RS485. Avec `panic = "abort"`, aucune panique de nœud ne peut être rattrapée | Proposition (moteur dans `daly-bms-server`) | Élevée | Processus séparé |
| R2 | Projet à un seul mainteneur, API changeante (v4 → v5 en un mois, crate publiée depuis 3 jours) | B, proposition | Moyenne | Épingler une version. En processus séparé, le moteur reste remplaçable |
| R3 | Deux pilotes pour un même appareil. Le cas existe déjà en puissance avec le package HA des DEYE (§ 2.4) | B | Élevée pour DEYE et chauffe-eau | Un seul pilote par actionneur, ACL MQTT |
| R4 | Retour d'un moteur générique sur des règles critiques | Réécriture en flux | Élevée | Cohabitation (§ 5.2) |
| R5 | État des alertes indisponible ou perdu (récupération ou quarantaine de redb) | Proposition | Moyenne | SQLite |
| R6 | Code exécutable déployé via une API non authentifiée (nœuds function et `exec`) | B, proposition | Élevée | Traiter d'abord l'audit § 2 ; éditeur accessible seulement en local ou avec authentification (mécanisme d'EdgeLinkd non vérifié) ; `js` désactivé au départ |
| R7 | Fork TypeScript de C.A.F.E. à maintenir : projet en bêta, lié à HA | Adaptation de C.A.F.E. | Élevée (coût) | Ne pas l'adapter |
| R8 | Mémoire réelle d'EdgeLinkd inconnue sur le Pi5 | B | Faible (3,4 Go disponibles) | Mesure à l'étape B1 |
| R9 | Pas de CI : les régressions sont détectées tard | Toutes | Moyenne | `cargo test` et clippy en local, systématiquement |
| R10 | Compilation plus longue sur le Pi5 (`lto = "fat"`, `codegen-units = 1`, plus ≈ 38 500 lignes et leurs dépendances) | Proposition | Faible à moyenne | En processus séparé, on utilise le binaire officiel |

## 8. Étapes proposées

Aucune étape n'installe quoi que ce soit sur le Pi5 sans décision explicite de
l'utilisateur. Pour chaque déploiement : PID des services relevés avant et après,
`deploy-pi5.sh` sans `--apply-config`, et tests uniquement sur le Pi5.

| Étape | Contenu | Résultat attendu, et ce qu'un écart signifierait |
|---|---|---|
| 0 | Décision de l'utilisateur sur ce document : variante recommandée, proposition complète, ou rien | — |
| A1 | Écrire les expressions PromQL cibles (équivalents des 9 règles et règles nouvelles). Les essayer **en lecture** sur le Pi5 par `curl …/api/v1/query` | Toutes acceptées par la liste blanche, avec des valeurs cohérentes avec `/dashboard/alerts`. Une expression refusée reste une règle native, ou on étend la liste blanche |
| A2 | Développer AlertEngine v2 sur une branche. Tests unitaires : `pending`/`firing`, `for`, hystérésis, silences, groupement, reprise après redémarrage | `cargo test` et clippy propres sur le PC |
| A3 | Déployer sur le Pi5 **en observation** : journal et séries `ALERTS` actifs, Telegram coupé pour les nouvelles règles, pendant 7 jours à côté des 9 règles natives | RSS de `daly-bms-server` en hausse de **moins de 10 Mo**, parce qu'il s'agit de quelques dizaines de règles et d'une table SQLite. Les équivalents PromQL se déclenchent comme les règles natives, avec un retard au plus égal à l'intervalle d'évaluation plus la résolution des points. Si la hausse dépasse 30 Mo ou si une évaluation dépasse 1 s, revoir la fréquence ou le coût des requêtes avant l'étape A4. Un déclenchement manqué ou en trop signalerait un écart de sémantique à corriger avant de remplacer la moindre règle native |
| A4 | Activer les notifications, les silences depuis la page et le routage MQTT | — |
| B1 | Si un moteur de flux est voulu : essai d'EdgeLinkd 5.0.9 (binaire officiel aarch64) sur le Pi5, avec un compte dédié sans `dialout`, une écoute locale et un flux MQTT sur un topic de test, sans nœud function ni `exec`. **C'est une installation : décision requise** | RSS au repos de **15 à 40 Mo**. Raisonnement : Rust-Red, variante dérivée d'EdgeLinkd, annonce 15 à 20 Mo (mesure de son auteur sur x86), et QuickJS plus l'éditeur ajoutent quelques Mo. Jusqu'à 40 Mo, la mémoire n'est pas un obstacle. Au-delà de 100 Mo, l'intégration dans l'un des deux binaires serait exclue de toute façon. PID de `daly-bms` et d'`energy-manager` inchangés |
| B2 | Reprendre de HA les premiers automatismes non critiques, avec une ACL Mosquitto | — |
| D1 | Inventorier, en lecture seule par l'API HA, les intégrations et les appareils qui ne passent que par HA, et le chemin MQTT possible pour chacun | Liste qui fixe la vraie charge de travail de l'abandon de HA |

## 9. Estimation (ordre de grandeur)

En jours de développement, hors durée d'observation sur le Pi5.

**Variante recommandée**

| Lot | Jours |
|---|---|
| A1 — expressions PromQL et vérification en lecture | 0,5 à 1 |
| A2 — AlertEngine v2 : évaluation, persistance, silences, groupement, routage, séries `ALERTS`, API, page | 5 à 8 |
| A3 et A4 — déploiement en observation, puis activation | 1 (+ 7 jours d'observation) |
| B1 — essai d'EdgeLinkd en processus séparé | 0,5 à 1 |
| B2 — nœuds Rust compilés avec `edgelinkd` (facultatif) | 3 à 5 |
| D1 — inventaire HA | 0,5 à 1 |
| **Total** | **≈ 7 à 12 sans les nœuds Rust, 10 à 17 avec** |

**Proposition complète, pour comparaison**

| Lot | Jours |
|---|---|
| Authentification de l'API (préalable, audit § 2) | 1 à 2 |
| Intégration d'edgelink-core dans `daly-bms-server` : dépendances, pont `log` → `tracing`, arrêt propre, watchdog. Avec `panic = "abort"`, les paniques ne s'isolent pas | 4 à 6 |
| Trois nœuds (`promql-rule`, `alert-router`, `alert-notifier`), fournisseur de contexte redb et tables redb dans `metrics-store` | 8 à 12 |
| Fork de C.A.F.E. : schémas, formulaires, connexion, retrait de HA, chaîne Yarn et Vite dans le dépôt | 10 à 20 |
| Transpileur Rust du graphe C.A.F.E. vers `flows.json`, validation et rechargement | 5 à 10 |
| Tests et observation | 3 à 5 |
| **Total** | **≈ 30 à 55, avec une forte incertitude** (aucun prototype de transpileur, API du moteur instable) |

## 10. Points non vérifiés

- Mémoire et CPU réels d'EdgeLinkd sur le Pi5, et fonctionnement de son binaire aarch64.
- Authentification de l'éditeur EdgeLinkd (équivalent de l'`adminAuth` de Node-RED).
- Authentification et ACL actuelles de Mosquitto.
- Temps de compilation d'edgelink-core sur le Pi5.
- Liste complète des intégrations et des appareils qui ne passent que par HA.
- Faisabilité d'un transpileur C.A.F.E. → `flows.json` (aucun prototype).

## 11. Sources (lues le 14/12/2026)

- **EdgeLinkd** : <https://github.com/oldrev/edgelinkd> (API GitHub : dépôt, contributeurs,
  versions), <https://crates.io/crates/edgelink-core>, clone local au commit `df18006`
  (14/11/2026) : `Cargo.toml`, `crates/core` (moteur, contexte, nœuds),
  `node-plugins/edgelink-nodes-dummy`.
- **C.A.F.E.** : <https://fezvrasta.github.io/cafe/>, <https://github.com/FezVrasta/cafe>,
  <https://github.com/FezVrasta/cafe-hass> (README, licence, versions,
  `packages/frontend/package.json`, `packages/shared/src/schemas`,
  `custom_components/cafe/manifest.json`).
- **Ce dépôt** : `crates/metrics-store/src/{lib.rs,writer.rs,promql/}`,
  `crates/daly-bms-server/src/{state.rs,api/promql.rs,bridges/alerts.rs,bridges/daily_report.rs}`,
  `crates/energy-manager/src/logic/toshiba_ac/`, `crates/energy-manager/Cargo.toml`,
  `contrib/daly-bms.service`, `contrib/energy-manager.service`, `Cargo.toml`,
  `docs/audit-robustesse-2026-06.md`.
- **Home Assistant** : API en lecture seule (liste des automatisations, configuration des
  automatisations DEYE, états des capteurs cibles).
