# Plan de projet : Transposition du pilote Toshiba SUZUMI en Rust pour ESP32

> **Référence** : [pedobry/esphome_toshiba_suzumi](https://github.com/pedobry/esphome_toshiba_suzumi)
> **Objectif** : Remplacer le composant ESPHome (C++) par un firmware Rust autonome sur ESP32, sans dépendance à Home Assistant.
>
> **✅ DÉCISION ACTÉE (juillet 2026) — la voie retenue est un firmware RUST natif, PAS ESPHome.**
> Ce document est **la référence d'implémentation du projet** pour les 3 unités Toshiba
> Shorai Edge. ESPHome n'est **plus** la solution retenue : le document
> `docs/integration-toshiba-shorai-esphome.md` est **conservé uniquement en référence**
> pour ses parties **toujours valables** (câblage CN22, brochage, schéma de topics MQTT
> `santuario/toshiba/<zone>`, module Pi5 `energy-manager logic/toshiba_ac`, mesure conso
> via Tongou/Tasmota) — mais **le runtime ESP32 sera le firmware Rust décrit ici**, pas
> le composant ESPHome.
>
> **⚠️ Statut de la spécification** : le protocole ci‑dessous (§6, §8) a été
> **vérifié octet par octet contre le code source C++** de référence
> (`toshiba_climate.cpp`, `.h`, `toshiba_climate_mode.cpp`/`.h`, `climate.py` — pedobry)
> **et recoupé avec une seconde implémentation indépendante** (`o0Zz/climate-uart`,
> `src/protocols/toshiba.cpp` — voir §14). Les deux aboutissent au **même protocole** →
> confiance élevée. Les valeurs marquées « ✅ source » sont **extraites du firmware**.

---

## 0. État d'avancement & reprise de session

> 🔁 **NOUVELLE SESSION → LIRE CETTE SECTION EN PREMIER.** Ce document est la
> **mémoire du projet Toshiba** : il porte l'historique complet pour ne rien reperdre
> quand le contexte Claude est réinitialisé. Tenir ce §0 **à jour à chaque session**
> (journal + prochaines étapes), au même titre que CLAUDE.md (règle projet #9).

### 0.1 Contexte matériel

- **Les ESP32 ne sont PAS encore arrivés** → on progresse **sans aucun test matériel**.
  Tout ce qui est fait doit être **validable sur host** (`cargo test`) ou sur le papier.
- Dès réception du matériel : reprendre la Phase 3+ (UART/WiFi/MQTT) et les tests au banc.

### 0.2 Décisions actées

1. **Runtime = firmware Rust natif**, **PAS ESPHome** (voir bandeau en tête).
2. **Protocole SUZUMI vérifié** contre pedobry, **recoupé** avec o0Zz (§14) → fiable.
3. **`issalig`/AB TCC-Link = protocole différent, non applicable** à nos Shorai Edge (§15).
4. **Aucune spec officielle Toshiba** publique → §6 est la meilleure source (§15.1).
5. **Réseau/identité** (§17) : ESP32 en **station WiFi `StarTh`** (DHCP par défaut, **IP
   statique `.31–.37`** possible) + **AP de secours**. Identité **`Shorai-3x`** = hostname
   + segment de topic + SSID AP. **Mot de passe WiFi injecté au flash/NVS, jamais commité**.
6. **Topics figés** : `santuario/toshiba/<Shorai-3x>/{state,command,availability}` et
   `santuario/toshiba/presence/<Shorai-3x>` (préfixe **local**, non bridgé).
7. **Contrôle = présence** (Aqara FP2) : **ECO dès absence, OFF après 5 min** (§18). Pas de
   pilotage sur la fréquence AC (une clim est une **charge**, pas une source PV).
8. **FP2 = intégration LOCALE via HomeKit** (`aiohomekit → MQTT`, §18.4), pont Python
   **sur le Pi5 (aucun matériel en plus)**, en parallèle du cloud Aqara.
9. **Repli présence FP2 = client HAP type `ebaauw/fp2-proxy`** (§18.8) si `aiohomekit`
   coince sur le vrai appareil. **Jamais Homebridge** (plugins nommés inexistants sur npm
   + erreur de catégorie : Homebridge est un *serveur d'accessoires*, pas un *contrôleur*
   HAP) **ni Home Assistant** (écarté sur décision utilisateur). Brique domotique tierce
   future *éventuelle* (hors périmètre) : **Hubitat / Homey Pro**, pas HA.

### 0.3 État du code

Crate : **`firmware/toshiba-suzumi-rs/`** — **détaché** du workspace Pi5 (`[workspace]`
vide → zéro impact sur le build/CI daly-bms). Tester : 
`cargo test --manifest-path firmware/toshiba-suzumi-rs/Cargo.toml`.

**3 composants** (tous verts). Résumé rapide :

**A. Firmware ESP32** — `firmware/toshiba-suzumi-rs/` (crate **détaché**, zéro impact Pi5).
Tester : `cargo test --manifest-path firmware/toshiba-suzumi-rs/Cargo.toml`. **39 tests
host** (clippy `-D warnings` + rustfmt propres).

| Composant | Fichier | État |
|-----------|---------|------|
| Couche protocole pure (checksum, enums, trames, validation, parsing, ODU/IDU) | `src/protocol.rs` | ✅ **fait** (11 tests) |
| Handshake + timings + bornes température (constantes) | `src/protocol.rs` | ✅ fait |
| Agrégat d'état (`ToshibaState`, applique les `Field`) | `src/state.rs` | ✅ **fait** (4 tests) |
| Accumulateur de trames RX incrémental (`validate_message_`) | `src/framing.rs` | ✅ **fait** (5 tests) |
| Machine à états + file/pacing + watchdog + **simulateur d'unité** | `src/machine.rs` | ✅ **fait** (6 tests, dont handshake→online end-to-end) |
| Codec MQTT applicatif (`ToshibaState`→JSON ; JSON→`Command`→`apply_command`) | `src/mqtt_payload.rs` | ✅ **fait** (8 tests, transport-agnostique) |
| Config nœud (identité `Shorai-3x`, WiFi StarTh, DHCP/IP statique, AP secours, broker, topics/hostname) + validation | `src/config.rs` | ✅ **fait** (5 tests) — §17 |
| UART ESP-IDF (init 9600 8E1, lecture/écriture octets) | `src/uart.rs` | ⏳ **TODO (attend matériel)** |
| WiFi + MQTT transport (`santuario/toshiba/<zone>`) | `src/{wifi,mqtt}.rs` | ⏳ TODO (matériel) |
| `main.rs` + esp-idf-svc (feature `esp32`) | `src/main.rs` | ⏳ TODO (matériel) |

**B. Module Pi5** — `crates/energy-manager/src/logic/toshiba_ac/`. Tester :
`cargo test -p energy-manager toshiba` (**14 tests**) ; clippy `-D warnings` propre ;
`ENERGY_CONFIG=Config.toml cargo run -p energy-manager -- --check-config` OK.
- ✅ **Lecture seule** : souscrit `santuario/toshiba/<zone>/state` → `EnergyState.toshiba_ac[zone]` + event live.
- ✅ **Règles de contrôle présence** pures (`rules.rs` : `decide_presence`, `presence_command_json`),
  config `control_enabled`/`eco_after_secs`/`off_after_secs` (**OFF par défaut**).
- ✅ **Boucle de contrôle câblée** (§18.5) : souscrit `santuario/toshiba/presence/+`,
  `PresenceControl` (pur, testé) suit la présence par zone, tick 1 Hz → publie
  `presence_command_json` sur `.../<zone>/command` **sur changement** (débounce). **Inerte
  tant que `control_enabled=false`** (défaut). Reste : activer le flag une fois les FP2 posés.

**C. Pont présence FP2** — `bridge/aqara-fp2-mqtt/` (Python, sur le Pi5, HomeKit local →
MQTT). Tester le cœur : `python3 tests/test_core.py` (**8 tests**).
- ✅ **Cœur pur testé** (`fp2_bridge/core.py`) + CLI + MQTT + systemd + packaging.
- ⏳ **`hap.py`** (`aiohomekit`) = scaffold à finaliser sur un **FP2 réel** (§18.6).

**D. Pont MQTT → HomeKit (scénario C, optionnel)** — `bridge/mqtt-homekit-occupancy/`
(Python **HAP‑python**, sur le Pi5). Ré‑expose la présence MQTT en **capteurs d'occupation
Apple Home** (tuiles iPhone) — cf. §18.9. Tester le cœur : `python3 tests/test_core.py`
(**10 tests**).
- ✅ **Cœur pur testé** (`mqtt_hk/core.py`) + CLI `check-config`/`run` + systemd + packaging.
- ⏳ **`accessory.py`/`mqtt_in.py`** (pyhap/paho) = glu `# VERIFY` à valider à l'appairage
  réel à l'app Maison. S'appaire avec **son propre PIN** → aucun conflit mono‑contrôleur FP2.

**E. Bridge Matter → passerelle (tout‑Rust, optionnel/futur)** — `bridge/matter-toshiba-rs/`
(crate **détaché**, Rust pur, **sans Node.js**). Expose les clim en **endpoints Thermostat
Matter** multi‑fabric depuis MQTT — cf. §18.12. Tester le cœur :
`cargo test --manifest-path bridge/matter-toshiba-rs/Cargo.toml` (**18 tests**).
- ✅ **Cœur pur testé** (`mapping.rs`/`config.rs`/`bridge.rs`, deps `serde` only) + README + systemd.
  Couvre **Thermostat** (clim) **et** **Occupancy** (présence FP2 → `occupancy_bitmap`) → E
  **supersède D** (§18.9 / `docs/toshiba-bridges.md` §5).
- ⏳ **Couche transport** feature `matter` (`matter.rs` rs‑matter / `mqtt.rs` rumqttc / `main.rs`)
  = **pur relais** vers `bridge::Bridge`, à câbler quand une passerelle sera adoptée.

> ✅ **Stratégie de contrôle TRANCHÉE = présence (capteurs Aqara FP2).** Politique :
> **ECO dès absence, OFF après 5 min d'absence** (retour de présence → rallumage + preset
> normal). C'est énergétiquement sain **et** simple. (À noter : la coupe DEYE — déconnexion
> de **sources PV** sur batterie pleine — **ne s'applique pas** à une clim, qui est une
> **charge** ; on ne la pilote donc **pas** sur la fréquence AC.)
>
> **Fait** : règles **pures + testées** dans `energy-manager logic/toshiba_ac/rules.rs`
> (`decide_presence`, `presence_command_json`) + config `eco_after_secs`/`off_after_secs`,
> `control_enabled=false` par défaut. **Reste** (quand les 3 FP2 seront posés) : câbler la
> **source de présence** (topic MQTT des FP2 → zone) et la boucle d'émission débouncée.
> Détail → §18.

### 0.4 Prochaines étapes — tout ce qui reste (par facteur bloquant)

**Toutes les couches purement logicielles sont faites et testées** (3 composants, §0.3).
Le schéma de topics est **figé** (`santuario/toshiba/<zone>/{state,command,availability}`
+ `santuario/toshiba/presence/<zone>`). Ce qui reste est **bloqué** par le matériel ou une
donnée d'appairage :

**🔌 Bloqué par le matériel ESP32** (firmware, composant A) :
1. `uart.rs` (ESP‑IDF 9600 8E1) → branche `Client::{on_rx_byte, poll_tx, on_tick}`.
2. `wifi.rs` + `mqtt.rs` (transport esp‑idf‑svc, consomment `NodeConfig`) + `main.rs`
   (feature `esp32`). Voir §16 (toolchain) + §17 (réseau). **Aucune logique protocolaire
   nouvelle** — juste relayer vers `Client`.

**🟢 Bloqué par les capteurs FP2** (présence, composants B+C) :
3. Finaliser `bridge/aqara-fp2-mqtt/fp2_bridge/hap.py` sur un FP2 réel
   (`discover`/`pair`/`dump`, marqueurs `# VERIFY`) — §18.6.
   *(Repli si l'appairage `aiohomekit` résiste : client HAP type `fp2-proxy`, §18.8.)*
4. ✅ **Boucle de contrôle EM câblée** (souscription `presence/+` + `PresenceControl` + tick
   1 Hz + publication débouncée, testée) — §18.5. **Reste juste** : activer `control_enabled`
   dans Config.toml une fois les FP2 posés et la présence qui arrive sur le broker.

**✅ Fait (sans matériel)** :
5. **Télémétrie → Grafana** — ✅ **fait** : `daly-bms-server` ingère `santuario/toshiba/+/state`
   (`bridges/mqtt.rs::handle_toshiba_state_topic` → `redb_writes::write_toshiba_ac`) en séries
   redb **`toshiba_ac_*`** labellisées par `zone` + **dashboard 22** provisionné
   (`contrib/grafana/dashboards/22-toshiba-clim.json`, format règle #14). **Vide tant qu'aucun
   firmware ne publie** (attendu). Détail → `docs/grafana-dashboards.md` §7.3.

> À la réception du matériel ESP32 : lire `firmware/toshiba-suzumi-rs/README.md` + ce §0,
> puis ajouter la feature `esp32` et les 4 fichiers I/O (points 1‑2). Idem FP2 : lire
> `bridge/aqara-fp2-mqtt/README.md` + §18.

### 0.5 Journal des sessions

- **2026-07-05** — Correction complète du protocole §6/§8 contre pedobry (start byte
  `0x02`, codes réels, checksum, handshake, temp, polling 120 s). Validation croisée
  o0Zz (§14) : même protocole ; anomalie `HANDSHAKE[4]` (0xFE vs 0xFB) documentée.
  Clarification paysage protocoles Toshiba (§15) : issalig/AB non applicable.
  **Décision Rust actée.** Bootstrap crate `firmware/toshiba-suzumi-rs/` : couche
  protocole pure `src/protocol.rs` + 11 tests host verts (clippy propre).
- **2026-07-05 (suite)** — Ajout des couches **logiques pures host-testables** :
  `state.rs` (agrégat `ToshibaState`), `framing.rs` (accumulateur RX incrémental),
  `machine.rs` (client : séquence handshake, pacing 100 ms, file de commandes,
  watchdog de re-handshake) **+ simulateur d'unité en mémoire** → test **end-to-end**
  handshake→online→commande sans matériel. **25 tests verts** au total, clippy + fmt OK.
- **2026-07-05 (suite 2)** — `mqtt_payload.rs` : codec **transport-agnostique** (état
  `ToshibaState` → JSON télémétrie ; JSON de commande → `Vec<Command>` → `Client::
  apply_command`), mappings chaîne↔enum stables. Ajout dep `serde`/`serde_json` (std,
  OK sur ESP-IDF). Test end-to-end JSON→unité. **34 tests verts**, clippy + fmt OK.
- **2026-07-05 (suite 3)** — `config.rs` : `NodeConfig` (zone/wifi/mqtt/pins) +
  validation + dérivation des topics ; **schéma de topics figé**
  `santuario/toshiba/<zone>/{state,command,availability}`. Ajout `README.md` du crate.
  **38 tests verts**. Toutes les couches logicielles pures sont terminées ; le reste
  (uart/wifi/mqtt/main) attend le matériel.
- **2026-07-05 (suite 4)** — **Côté Pi5** : module `energy-manager logic/toshiba_ac`
  **lecture seule** (souscription `santuario/toshiba/<zone>/state` → `EnergyState` +
  event live), config `[energy_manager.toshiba_ac]` + validation, souscription broker
  wildcard, `rules.rs` pur (parse_zone/payload) testé. Section ajoutée à `Config.toml`.
  Build energy-manager vert, clippy `-D warnings` propre, 4 tests + suite complète (34)
  OK, `--check-config` OK. Phase **contrôle** encore à faire (stratégie énergie §10.4).
- **2026-07-05 (suite 5)** — **§16 Toolchain/installation** (ESP32‑WROOM‑32U « KIT A »
  IPEX) : procédure fournie **validée + corrigée** — `xtensa-esp32-espidf` vient d'`espup`
  (pas `rustup target add`, vérifié), ESP‑IDF auto‑fetch par embuild (pas d'installer),
  sourcer `export-esp`, `.cargo/config.toml` complété (`espidf_time64`, `build-std`,
  `MCU`), antenne IPEX externe obligatoire (variante ‑U). §16.2 rendue **complète et
  auto‑suffisante** : prérequis (Git/Python/pilote USB‑série), **clone du dépôt +
  `git checkout` de la branche + `cd firmware/toshiba-suzumi-rs`**, vérif host, install
  toolchain esp, puis flash (`cargo +esp run`) une fois la partie ESP32 ajoutée.
- **2026-07-05 (suite 6)** — **Config réseau/identité de mise en service** (`config.rs`
  réécrit + §17) : `NodeConfig::new("Shorai-31")` = 1 ligne/unité → WiFi **StarTh** (mot de
  passe **injecté au flash/NVS, jamais commité** — règle #12), **DHCP** par défaut (ou
  **IP statique** via `with_static_ip`), broker Pi5, `ap_fallback` (AP secours). Le
  **`node_name` = hostname = segment de topic = SSID AP** (`Shorai-31/32/33`, → 7 à terme).
  **Décision : station WiFi + AP de repli** (un AP principal isolerait du broker). Zones
  `Config.toml` alignées sur `Shorai-3x`. 5 tests config, 39 tests firmware, clippy+fmt OK.
- **2026-07-06 (suite 7)** — **Stratégie de contrôle tranchée = présence (Aqara FP2)** :
  ECO dès absence, OFF après 5 min. Règles **pures + testées** côté Pi5
  (`logic/toshiba_ac/rules.rs` : `decide_presence` + `presence_command_json`, 4 tests) +
  config `control_enabled`/`eco_after_secs`/`off_after_secs` (validation `off≥eco`),
  `control_enabled=false` par défaut. Reste à câbler (à réception des FP2) : source de
  présence (topic → zone) + boucle débouncée (§18). IP statiques recalées `.31–.37`.
  energy-manager clippy propre, 8 tests toshiba, `--check-config` OK. Détail → §18.
- **2026-07-06 (suite 8)** — **Recherche intégration LOCALE des FP2** (§18.4) : le FP2 est
  en **WiFi + HomeKit** (pas Zigbee → Z2M écarté). HomeKit = protocole **local/offline** →
  voie locale **en parallèle du cloud Aqara**. Retenu : **pont `aiohomekit` → MQTT** sur le
  Pi5 (contrôleur HomeKit IP autonome, sans HA ni cloud) ; alternative = HA
  `homekit_controller`. Contrat MQTT `santuario/toshiba/presence/<Shorai-3x>` défini.
  Sources : aqara.com, home‑assistant.io (homekit_controller), github Jc2k/aiohomekit.
- **2026-07-06 (suite 9)** — **Scaffold du pont FP2→MQTT** : `bridge/aqara-fp2-mqtt/`
  (Python, hébergé sur le Pi5, **aucun matériel en plus**). Cœur **pur testé**
  (`fp2_bridge/core.py` : config, contrat MQTT `presence/<zone>`, agrégation OU des zones,
  anti‑rebattement) — **7 tests unittest verts** sans dépendance ni matériel. CLI
  (discover/pair/dump/run), publisher MQTT (paho, LWT), unité systemd, `.gitignore`
  (clés d'appairage = secrets). `hap.py` (aiohomekit) = **scaffold à finaliser sur un FP2
  réel** (`# VERIFY`). Détail → §18.6.
- **2026-07-06 (suite 10)** — **Revue de code du pont** (Gemini) : 6 remarques appliquées
  — `close()` attend `wait_for_publish` (offline retained fiable), `heartbeat_secs>0`
  validé (+ test → **8 tests cœur**), event HomeKit déclenche `emit()` **immédiatement**
  (heartbeat 30 s), annulation propre dans `dump`, erreurs claires si appairage manquant /
  appareil introuvable. **§0 finalisé pour reprise** : décisions §0.2 (8), état §0.3 (3
  composants + compteurs), prochaines étapes §0.4 (par facteur bloquant).
- **2026-07-07 (suite 11)** — **Analyse « Homebridge au lieu d'`aiohomekit` ? » → écartée**
  (§18.8 ajoutée). Vérifié : les plugins `homebridge-aqara-presence-sensor-fp2` /
  `homebridge-easy-mqtt` **n'existent pas** (registre npm) ; Homebridge est un **serveur
  d'accessoires**, **pas un contrôleur HAP** → il ne peut pas *lire* un FP2 (qui est déjà un
  accessoire HomeKit), d'où le **projet séparé** `ebaauw/fp2-proxy` (client HAP). **Repli
  acté = client HAP type `fp2-proxy` adapté à notre contrat MQTT** ; **Home Assistant
  définitivement écarté** (décision utilisateur) ; brique domotique tierce future
  éventuelle = **Hubitat / Homey Pro**. Ordre de préférence figé (§18.8). Décision §0.2 #9.
  **Doc seule, aucun code touché.**
- **2026-07-07 (suite 12)** — **Lecture du manuel FP2** (`docs/AQARA Presence-Sensor-FP2_
  User-Manual.pdf`, sur `main`) → **§18.9 ajoutée**. Faits clés : FP2 expose à HomeKit
  **sans hub**, **1 capteur d'occupation par zone** (jusqu'à 30) + présence globale +
  luminosité → dimensionne `hap.py`. **Le FP2 a son propre délai d'absence (défaut 10 min)**
  → **le régler court** pour que notre `off_after_secs=300` gouverne. Reset >10 s / 10 appuis
  = usine. **Réponse visibilité Apple Home** : appairage **mono‑contrôleur** → A) aiohomekit
  seul (pas de tuiles Maison, app Aqara OK) ; C) aiohomekit **+ ré‑exposition** (serveur
  d'accessoires Homebridge/HAP‑python → tuiles Maison reconstruites). Reco = **A + app
  Aqara**. **Doc seule.**
- **2026-07-07 (suite 13)** — **Scénario C livré** : nouveau pont
  `bridge/mqtt-homekit-occupancy/` (**HAP‑python**, pas de Node.js) qui ré‑expose la présence
  MQTT (`santuario/toshiba/presence/<zone>`) en **capteurs d'occupation Apple Home**. Même
  pattern que le pont FP2 : **cœur pur `mqtt_hk/core.py` testé (10 tests verts)** — config+
  validation (nom/topic uniques, PIN `XXX-XX-XXX`, port), routage topic→accessoire, décodage
  présence→valeur HAP 0/1, anti‑rebattement — + **glu I/O `# VERIFY`** (`accessory.py`,
  `mqtt_in.py`) à valider à l'appairage. CLI `check-config` (dry‑run **sans dépendance**,
  vérifié) / `run`. `py_compile` OK sur tous les modules. Le pont s'appaire à l'app Maison
  avec **son propre PIN** → aucun conflit avec l'appairage mono‑contrôleur du FP2. Secrets
  (`hap-state/`, `config.toml`) gitignorés. Détail → §18.9 + README du pont.
- **2026-07-07 (suite 14)** — **Veille : `phunapps/hap-rust`** (contrôleur HAP **pur Rust**)
  ajouté à l'échelle de préférence §18.8 comme **option Rust future à surveiller**. Même
  catégorie qu'`aiohomekit` ; attrait = lire le FP2 **dans** energy‑manager (Rust) et
  supprimer le service Python. **Écarté aujourd'hui** : pré‑release, rien sur crates.io,
  seul l'appairage prouvé (M5), **`subscribe`/events non implémentés** (→ polling), zéro
  vécu FP2. **Ré‑évaluer quand M7 `hap-controller` livre lecture+subscribe + crates.io.**
  **Doc seule** (demande « pour information »).
- **2026-07-07 (suite 15)** — **Interop Homie / Homey étudiée → §18.10** : adopter Homie sur
  les ESP32 **dès maintenant = NON**. Faits : Homie = convention **ouverte** (pas propre à
  Homey) ; Homey ne lit Homie que via l'app communautaire **MQTT Hub** en **v3.0.1** (spec
  actuelle = **v5**) + driver « MQTT Device » (mapping manuel, sans Homie). Graver Homie dans
  le firmware = parier sur une version + ripple sur tout le contrat figé + coût ESP32, pour un
  consommateur **secondaire spéculatif**. **Retenu = adaptateur Homie sur le Pi5 différé**
  (traducteur `santuario/toshiba/*` → `homie/…`, même patron que le pont scénario C), activé
  **si** Homey Pro est adopté, dans la version Homie requise à ce moment‑là. **Doc seule.**
- **2026-07-07 (suite 16)** — **HomeSpan sur ESP32 étudié → écarté (§18.11)**. Idée : clim en
  **accessoire HomeKit natif** (HomeSpan, C++/ESP32), commandée par aiohomekit, « tout HomeKit
  sans MQTT ». Écartée : asymétrie **HomeKit imposé (FP2) vs auto‑imposé (clim)** ; HomeSpan =
  **C++** → réécrit SUZUMI (39 tests Rust jetés, annule §0.2 #1) ; **aplatit** la télémétrie
  ODU/IDU dans un HeaterCooler limité ; **déplace** la commande (EM→aiohomekit = IPC réintro) ;
  mono‑contrôleur inchangé ; perte du fan‑out MQTT ; 14 sessions HAP vs Mosquitto durci.
  **Retenu = dorsal MQTT + HomeKit aux bords** (ré‑expose HAP‑python peut exposer un
  HeaterCooler piloté par le state MQTT si tuiles clim voulues). **Doc seule.**
- **2026-07-07 (suite 17)** — **Boucle de contrôle EM câblée (#1, §18.5)** — CODE.
  `logic/toshiba_ac` : souscription `santuario/toshiba/presence/+` + builder
  `publish::toshiba_command`. Décision pure **testée** : `parse_presence_zone`,
  `PresencePayload`, **`PresenceControl`** (suivi présence par zone, `evaluate` ne renvoie
  que les actions **changées**, ancrage du compteur d'absence à `now` au 1er message → pas
  d'OFF au boot). Boucle `mod.rs` = `select!` tick **1 Hz** (gardé par `control_enabled`) →
  publie `presence_command_json` sur `.../<zone>/command`. **Inerte tant que
  `control_enabled=false`** (défaut Config.toml). `cargo test -p energy-manager toshiba` =
  **14 tests** verts, **clippy `-D warnings` propre**, `--check-config` OK. Reste : poser
  les FP2 + activer le flag. Composant B (§0.3) ✅. **Prochaine étape #1 terminée.**
- **2026-07-07 (suite 18)** — **Télémétrie Toshiba → Grafana (#3, §0.4 #5)** — CODE.
  `daly-bms-server` : souscription `santuario/toshiba/+/state` +
  `handle_toshiba_state_topic` (`bridges/mqtt.rs`) → `redb_writes::write_toshiba_ac` (nouveau,
  + struct `ToshibaAcMetrics`) qui historise `toshiba_ac_{power,target_temp_c,current_temp_c,
  outdoor_temp_c,pwr_level_pct,self_clean}` labellisés par **`zone`** (rate-limité comme
  les autres séries). **Dashboard 22** provisionné (`22-toshiba-clim.json`, uid
  `daly-toshiba-22`, format règle #14 vérifié : pas de `__inputs`, datasource `daly-metrics`).
  `clippy -D warnings` propre, `cargo test -p daly-bms-server` = 22 tests verts, 22 dashboards
  JSON valides. Champs chaîne (mode/fan/swing/preset) non historisés. **Vide tant qu'aucun
  firmware ne publie** (attendu). Doc : §0.4 #5, `grafana-dashboards.md` §7.3, CLAUDE.md (22).
- **2026-07-07 (suite 19)** — **Matter évalué (A/B) + bridge Pi5 étudié → §18.12**. Matter =
  bon *objectif* passerelle (multi‑admin/multi‑fabric : Homey+Apple+Google simultanés, mieux que
  HomeKit/Homie). **A (ESP‑Matter C++)** = jette le crate Rust 39‑tests + annule §0.2 #1 →
  **écartée** ; **B (rs‑matter Rust)** = garde le crate (transport de plus) mais rs‑matter
  *embarqué* expérimental → **différée**. Piège commun A+B = tout Matter sur 7 MCU (empreinte,
  télémétrie aplatie, EM pas contrôleur Matter). **Retenu = bridge Matter sur le Pi5** (dorsal
  MQTT inchangé) exposant des endpoints Thermostat, multi‑fabric, supersède l'adaptateur Homie
  (§18.10) et peut porter aussi la présence FP2. Étude implémentation : **MVP = Matterbridge +
  matterbridge-mqtt-gateway** (clé en main, Node) / **évolution = bridge rs‑matter std** (Rust,
  sans Node) ; mapping cluster Thermostat documenté. **Ne rien construire maintenant** (pas de
  passerelle, pas de firmware qui publie). **Doc seule.**
- **2026-07-07 (suite 20)** — **Bridge Matter tout‑Rust amorcé** (choix utilisateur : pas de
  Node) : crate **détaché** `bridge/matter-toshiba-rs/` (zéro impact CI daly-bms). **Cœur pur
  testé** — `mapping.rs` (état Toshiba ↔ cluster **Thermostat** : LocalTemperature/setpoints/
  SystemMode + écriture Matter→commande MQTT), `config.rs` (`NodeConfig` + validation
  commissioning : discriminateur 0..4095, passcode non‑interdit spec + topics), `bridge.rs`
  (orchestration transport‑agnostique). `cargo test` = **15 tests** verts, **clippy `-D warnings`
  propre**, deps `serde` uniquement. Couche transport (rs‑matter/rumqttc/main) derrière la
  feature `matter` = **pur relais**, à câbler à l'adoption d'une passerelle (README détaille deps
  + API rs‑matter + commissioning multi‑fabric). Composant **E** (§0.3). **Code (cœur) + doc.**
- **2026-07-07 (suite 21)** — **Doc dédiée `docs/toshiba-bridges.md`** (référence opérationnelle
  des composants A–E : contrat MQTT, carte, pipeline présence, commandes/tests) pour **alléger**
  le plan (désormais focalisé firmware + décisions §18). Indexée dans CLAUDE.md §10 +
  `ARCHITECTURE.md` (+ READMEs de crates listés). **Décision consignée : E (Matter) supersède D
  (HomeKit re-expose)** — Apple Home consomme Matter → un endpoint Occupancy de E couvre les
  tuiles Maison **et** Homey/Google ; **D = stopgap**, **E = cible** (ajouter présence→Occupancy à
  E puis retirer D). Note ajoutée §18.9. **Doc seule.**
- **2026-07-07 (suite 22)** — **`bridge/` clarifié + présence→Occupancy ajoutée à E**.
  Question orga (Rust vs Python dans `bridge/`) : **ne pas migrer** vers `crates/` (= membres
  workspace + CI cross‑build ; `matter-toshiba-rs` détaché comme `firmware/` pour tenir rs‑matter
  hors CI). Axe = **unité de déploiement, pas langage**. Ajout `bridge/README.md` (convention).
  **Code** : mapping pur **présence FP2 → cluster Occupancy** dans E (`mapping::occupancy_bitmap`,
  `PresencePayload`, `config::presence_topic`/`zone_from_presence_topic`, `Bridge::on_presence_json`
  + cache) → **matérialise « E supersède D »**. `cargo test` E = **18 tests** verts, clippy propre.
  READMEs (crate E, `docs/toshiba-bridges.md` §5) mis à jour.
- **2026-07-07 (suite 23)** — **Pont test chaîne MQTT→HomeKit livré** : `bridge/mqtt-homekit-sensors/`
  (Python HAP-python) — généralise D en capteurs **multi-types** (TemperatureSensor / LightSensor /
  OccupancySensor) pour **valider la chaîne dès maintenant** avec les capteurs déjà en place
  (température `santuario/heat/1/venus`, irradiance `santuario/irradiance/raw`), **sans** Toshiba/FP2.
  **Cœur pur** `core.py` (extraction champ JSON **ou** nombre brut, conversion→caractéristique
  bornée, config+validation) — **9 tests** verts. **Couche HAP vérifiée par smoke-test réel**
  (pyhap en venv : build du Bridge + injection simulée → 15,3 °C / 750 lux / 0→0,0001 lux clampé).
  **Distinction Matter/hub clarifiée** : rs-matter sait faire contrôleur, mais notre bridge E est
  le **côté device** ; le besoin de hub vient de l'**écosystème** (Homey Pro = hub intégré → **pas**
  de hub en plus ; Apple Home = **exige** HomePod/Apple TV pour commissionner du Matter). Reste sur
  D′ : appairer l'iPad (seul geste matériel). Doc : README pont, `toshiba-bridges.md` §5, bridge/README.
- **2026-07-07 (suite 24)** — **Chaîne MQTT→HomeKit VALIDÉE sur iPad** (pont D′). La **température**
  apparaît et se met à jour → plomberie MQTT→HAP→HomeKit OK de bout en bout. Deux retours terrain
  consignés (README D′) : (1) **PIN** = saisir 8 chiffres **sans tirets** dans l'app (config garde
  `XXX-XX-XXX`, imposé par HAP-python) ; (2) **capteur de lumière/irradiance** = appairé mais
  **l'app Maison Apple n'affiche pas les capteurs lux comme tuile** (limitation Apple, pas un bug) →
  visible dans la barre d'état / Eve ; Grafana `irradiance_wm2` reste la référence. **Doc seule.**
  *(Correction suite : l'irradiance apparaît en fait bien comme une « lumière » dans la pièce
  assignée ; la seule limite est l'usage comme déclencheur d'automatisation en app native.)*
- **2026-07-07 (suite 25)** — **Pont D′ étendu : humidité + switch Tongou contrôlable**. Ajout des
  types `humidity` (HumiditySensor, tuile Apple OK, depuis `heat/1/venus` champ `Humidity`) et
  **`switch`** (Switch On, **contrôlable** : `stat/<id>/POWER`→état, écriture HomeKit→`cmnd/<id>/POWER`).
  Corrigé au passage : un **topic peut alimenter plusieurs accessoires** (temp+humidité d'un seul
  message → `build_route` renvoie une liste). `core.py` **14 tests** verts ; **smoke-test HAP** :
  switch write→commande MQTT publiée + reflet d'état, humidité 65 %. Config exemple pointée sur
  `tongou_3ACC34` (⚠️ actionneur réel, **non** piloté par EM → pas de conflit ; `tongou_3BC764`
  chauffe-eau EM = à NE PAS exposer). Tri des types selon rendu Apple (switch/temp/humidité/occupation
  ✅ ; puissance/énergie/lux limités). Doc : README pont mis à jour. **Code + doc.**
- **2026-07-07 (suite 26)** — **Validation terrain (2e passe) + service systemd**. Sur iPad :
  **switch Tongou apparu tout seul** (sans ré-appairage, contrôlable) ✅ ; **humidité = « sans
  réponse »** (⚠️ diagnostic « champ Humidity absent » **infirmé en suite 27** — le champ est bien
  présent). **Unité systemd finalisée** (`contrib/mqtt-homekit-sensors.service`, config **locale**
  `config.toml`, appairage persistant dans `hap-state/`) → pont **permanent** ; README complété
  (mise en service + diagnostic No Response). **Chaîne MQTT→HomeKit prouvée de bout en bout ;
  on revient à cette brique à l'arrivée des FP2.** Doc + unité.
- **2026-07-07 (suite 27)** — **Diagnostic humidité corrigé + revue Gemini appliquée.**
  `mosquitto_sub` : `heat/1/venus` **porte bien** `Humidity` (BME280 : Humidity+Pressure+Temperature)
  → le diagnostic « champ absent » (suite 26) était **faux**. Vrai coupable du « sans réponse » =
  **réattribution d'AID** : l'humidité insérée au *milieu* de la config a pris l'AID de l'ancien
  capteur de lumière → l'iPad appairé est confus. **Correctif = supprimer + ré-ajouter le pont dans
  Maison** (ou reset `hap-state/`) ; **prévention = ajouter les nouveaux capteurs en FIN de config**.
  README réécrit (2 causes du No Response). **Revue Gemini (PR)** appliquée : `parse_value` d'un
  `switch` respecte désormais `json_field` (état niché en JSON : `tele/<id>/STATE {"POWER":"ON"}`,
  Zigbee2MQTT) + test dédié → **15 tests** verts. Pression BME280 = pas de type HomeKit → Grafana.
  **Code + doc.**
- **2026-07-07 (suite 28)** — **Cause « sans réponse » PROUVÉE + corrigée définitivement.**
  Simulation du chemin réseau réel (`_on_message`→accessoires) avec le payload exact : humidité
  reçoit bien **64** côté service (aucun bug serveur) ; les **AID** confirment le conflit
  (Temp=2, **Humidité=3**, Irradiance=4, Switch=5 → l'humidité a hérité de l'aid 3 = ancien capteur
  de lumière de l'iPad appairé). **Correctif permanent** : **AID épinglés stables par nom**
  (`core.stable_aid`, sha256 → aid déterministe ≥2, anti-collision dans `build_bridge`) →
  réordonner/insérer/retirer un capteur **ne décale plus** les autres (vérifié : AID identiques
  quel que soit l'ordre). Nécessite **un** ré-appairage (transition). `cargo`… non — **17 tests
  Python** verts, smoke-test AID stables OK. README diagnostic réécrit. **Code + doc.**

---

## 1. Objectifs du projet

- **Remplacer** le composant ESPHome C++ par un firmware Rust autonome sur ESP32.
- **Communiquer** avec le climatiseur Toshiba via le connecteur UART CN22 (protocole propriétaire SUZUMI).
- **Publier** l'état du climatiseur sur un broker MQTT (JSON structuré).
- **Recevoir** des commandes MQTT pour piloter le climatiseur (mode, température, puissance, etc.).
- **Fonctionner** sans dépendance à Home Assistant ni à tout autre système central — le broker MQTT est le seul point de contact.
- **Exposer** les capteurs de diagnostic optionnels (ODU/IDU) si supportés par l'unité.

---

## 2. Architecture fonctionnelle

```
┌─────────────┐     UART (CN22)     ┌─────────────┐
│ Climatiseur │ ◄──────────────────►│   ESP32     │
│   Toshiba   │   9600 baud, EVEN     │  (Rust)     │
│   (5V TTL)  │   5V ↔ 3.3V level   │             │
└─────────────┘                     └──────┬──────┘
                                           │ WiFi / Ethernet
                                     ┌─────▼─────┐
                                     │ Broker    │
                                     │  MQTT     │
                                     └───────────┘
```

L'ESP32 agit comme **passerelle protocolaire** :
- Il traduit les commandes MQTT en trames UART Toshiba (protocole SUZUMI).
- Il traduit les trames UART reçues en messages MQTT (état, température, diagnostics).
- Il gère la séquence de handshake initiale et la reconnexion automatique en cas de perte de communication.

---

## 3. Prérequis matériels

### 3.1 Composants nécessaires

| Élément | Référence / Conseil |
|---------|---------------------|
| **ESP32** | DevKitC, WROOM-32, ou tout module avec 2 UART disponibles (UART0 pour debug, UART1/2 pour CN22) |
| **Convertisseur de niveau** | Bidirectionnel 5V ↔ 3.3V (ex: TXB0108, ou simple diviseur résistif + diode Zener en réception) |
| **Alimentation** | Le climatiseur fournit du 5V sur CN22 broche 3. **Vérifier** que l'ESP32 supporte 5V sur VIN, sinon utiliser un régulateur 3.3V (AMS1117-3.3) |
| **Câblage** | 4 fils minimum (TX, RX, GND, 5V) + résistance de pull-up sur RX si niveau 5V |

### 3.2 Connexions CN22 → ESP32

Connecteur **JST PA 2.0 mm, 5 voies**. Le composant ESPHome utilise `GPIO33`/`GPIO32` ;
ce firmware utilise **GPIO25 (TX) / GPIO26 (RX)** depuis le 10/12/2026 : sur Shorai-31,
les broches 32/33 tiraient les deux lignes à la masse (lignes à 5 V ESP débranché,
0,3–0,5 V ESP branché) ; liaison fonctionnelle dès le passage sur 25/26.

Câblage validé sur Shorai-31 (trames reçues, état complet publié) :

| CN22 (broche) | Couleur | Fonction (côté unité) | Level shifter | ESP32 |
|:-------------:|:-------:|:----------------------|:-------------:|:-----:|
| 1 | Bleu | **RX unité** ← TX ESP | HV2 ↔ LV2 | **GPIO 25 (TX ESP)** |
| 2 | Rose | GND | GND | GND |
| 3 | Noir | +5V | HV | — |
| 4 | Blanc | **TX unité** → RX ESP | HV1 ↔ LV1 | **GPIO 26 (RX ESP)** |
| 5 | Rose (extérieur) | **NE PAS CONNECTER** | — | — |
| — | — | — | LV | 3V3 ESP |

Brochage conforme à pedobry/esphome_toshiba_suzumi (« 1 = AC RX, 2 = GND, 3 = +5V,
4 = AC TX »). **Rose = GND, noir = +5 V** : inverser ces deux fils alimente le level
shifter à l'envers. Ne pas utiliser les broches marquées TX/RX (UART0 = console USB).
Brancher/débrancher **clim hors secteur**.

> **⚠️ Attention critique** :
> 1. Les lignes TX/RX du CN22 sont en **5V TTL**, l'ESP32 en **3.3V** → level-shifter
>    bidirectionnel **obligatoire** sous peine de destruction du GPIO.
> 2. La parité UART est **EVEN** (jamais `None` — le piège n°1, cf. §12).
> 3. **Broche 5 : ne jamais connecter.**
> 4. **Croisement / sens des fils à vérifier au banc.** La seule invariance électrique
>    est le **croisement UART** : `ESP_TX → unité_RX` et `ESP_RX ← unité_TX`.
>    L'association *couleur ↔ GPIO* diffère selon les sources (le README pedobry associe
>    Bleu↔GPIO33 et Blanc↔GPIO32 ; le tableau ci‑dessus suit le sens *fonctionnel*
>    unité‑TX→ESP‑RX). **Si aucune trame n'est reçue au 1er boot, inverser les deux fils
>    de signal** (ou permuter `tx_pin`/`rx_pin`) — c'est l'erreur de câblage la plus
>    fréquente. Repérer GND et +5V **au multimètre** avant tout branchement.

---

## 4. Structure du projet Rust

Emplacement réel : **`firmware/toshiba-suzumi-rs/`** (crate **détaché** du workspace
Pi5). Légende : ✅ fait · ⏳ TODO (attend le matériel).

```
firmware/toshiba-suzumi-rs/
├── Cargo.toml                   # ✅ crate détaché ([workspace] vide) ; deps serde/serde_json
├── README.md                    # ✅ carte des modules + comment tester (host)
├── .gitignore                   # ✅ ignore /target
├── src/
│   ├── lib.rs                   # ✅ expose protocol / state / framing / machine
│   ├── protocol.rs              # ✅ couche PURE : checksum, enums, trames, validation,
│   │                            #    parsing (+ ODU/IDU), handshake, timings — 11 tests
│   ├── state.rs                 # ✅ ToshibaState (agrégat, applique les Field) — 4 tests
│   ├── framing.rs               # ✅ accumulateur RX incrémental (validate_message_) — 5 tests
│   ├── machine.rs               # ✅ Client : handshake, pacing, file, watchdog
│   │                            #    + simulateur d'unité (test end-to-end) — 5 tests
│   ├── mqtt_payload.rs          # ✅ état→JSON ; JSON→Command→apply_command — 8 tests
│   ├── config.rs                # ✅ NodeConfig + topics santuario/toshiba/<zone> — 4 tests
│   ├── uart.rs                  # ⏳ UART ESP-IDF (9600 8E1) → on_rx_byte / poll_tx
│   ├── wifi.rs                  # ⏳ WiFi station (connexion, reconnexion)
│   ├── mqtt.rs                  # ⏳ Transport MQTT (santuario/toshiba/<zone>)
│   └── main.rs                  # ⏳ Point d'entrée ESP32 (feature `esp32`, esp-idf-svc)
├── .cargo/config.toml           # ⏳ cible xtensa-esp32-espidf (ajouté avec la partie ESP32)
└── build.rs / sdkconfig.defaults / partitions.csv   # ⏳ ESP-IDF (OTA + NVS)
```

> **Séparation I/O ↔ logique** (inspirée de o0Zz, §14.3) : `protocol`/`state`/`framing`/
> `machine` sont **purs** (aucune I/O) → testés sur host. Le futur code ESP-IDF
> (`uart`/`wifi`/`mqtt`/`main`) ne fera **que** relayer : lire l'UART → `Client::on_rx_byte`,
> écrire ← `Client::poll_tx`, timer → `Client::on_tick`. Cette partie sera **derrière une
> feature `esp32`** pour garder la couche pure compilable partout.

---

## 5. Dépendances Rust (Cargo.toml)

```toml
[package]
name = "toshiba-suzumi-rs"
version = "0.1.0"
edition = "2021"
resolver = "2"

[dependencies]
# HAL & système ESP-IDF
esp-idf-svc = { version = "0.49", features = ["alloc", "native"] }
esp-idf-hal = "0.44"
esp-idf-sys = "0.35"

# Async runtime (optionnel mais recommandé pour MQTT + UART concurrents)
embassy-sync = "0.6"
embassy-futures = "0.1"

# MQTT client (rust-mqtt ou esp-mqtt)
# Option A : esp-idf-svc intègre déjà un client MQTT via esp-mqtt-dispatcher
# Option B : crate mqtt externe si besoin de QoS 2 avancé

# Serialization JSON pour payloads MQTT
serde = { version = "1.0", default-features = false, features = ["derive"] }
serde-json-core = "0.6"          # Version no-std compatible heap limité

# Logging & diagnostic
log = "0.4"                      # EspLogger fourni par esp-idf-svc (esp_idf_svc::log::EspLogger)

# Utilitaires no-std
heapless = "0.8"                 # Vec/String statiques (pas d'allocateur requis)
nb = "1.1"                       # Non-blocking traits

[dev-dependencies]
# Tests host-side (pas de cross-compilation)
serde_json = "1.0"

[[bin]]
name = "toshiba-suzumi-rs"
harness = false                  # Pas de libtest embarqué (sauvegarde RAM/Flash)

[profile.release]
opt-level = 3
lto = true
```

---

## 6. Spécification du protocole SUZUMI

### 6.1 Paramètres UART

| Paramètre | Valeur | Commentaire |
|-----------|--------|-------------|
| Baudrate | **9600** | Confirmé sur toutes les unités SUZUMI/SHORAI/SEIYA |
| Data bits | 8 | |
| Parité | **EVEN** | ⚠️ Erreur fréquente : ce n'est PAS `None` |
| Stop bits | 1 | |
| Flow control | Aucun | |

### 6.2 Format général d'une trame ✅ source

**Toutes les trames** (émission comme réception) commencent par l'en‑tête **`0x02`**
(STX). Le firmware construit deux gabarits, tous deux avec un **préfixe fixe** puis le
type de commande, une valeur optionnelle et un checksum final.

**Trame de commande (écriture)** — 15 octets, produite par `sendCmd()` :

```
Index :  0    1  2  3   4  5  6  7   8  9 10 11    12    13    14
Octet : 02   00 03 10  00 00 07 01  30 01 00 02  <cmd> <val> <cks>
        └──────── préfixe fixe (12 octets) ────┘   │     │     └ checksum
                        [6]=07 (len)  [11]=02 (write)│     └ valeur (uint8)
                                                     └ cmd (ToshibaCommandType)
```

**Trame de requête (lecture)** — 14 octets, produite par `requestData()` :

```
Index :  0    1  2  3   4  5  6  7   8  9 10 11    12    13
Octet : 02   00 03 10  00 00 06 01  30 01 00 01  <cmd> <cks>
        └──────── préfixe fixe (12 octets) ────┘   │     └ checksum
                        [6]=06 (len)  [11]=01 (read)└ cmd    (pas d'octet valeur)
```

**Sémantique des champs** (déduite de `validate_message_` + `sendCmd`/`requestData`) :

| Octet | Rôle |
|:-----:|------|
| `[0]` | **En‑tête STX = `0x02`** (constant, vérifié à la réception) |
| `[2]` | Toujours `0x03` (vérifié à la réception) |
| `[6]` | **Longueur du payload** : le récepteur en déduit l'**index du checksum** `cks_idx = 6 + data[6] + 1` (donc taille totale = `cks_idx + 1`). Écriture : `[6]=07` → checksum en `[14]`, trame 15 o. Lecture : `[6]=06` → checksum en `[13]`, trame 14 o. |
| `[11]` | **Classe** : `0x01` = lecture/requête, `0x02` = écriture/commande |
| `[12]` | **Type** = `ToshibaCommandType` (§6.5) |
| `[13]` | Valeur (écriture) **ou** checksum (lecture) |
| dernier | **Checksum** (§6.3) |

> Les octets `[1]=00 [3]=10 [4..5]=00 00 [7]=01 [8]=30 [9]=01 [10]=00` sont **constants**
> dans les deux gabarits (adressage/canal interne du bus TCC). Reproduire tels quels.

### 6.3 Checksum ✅ source

Le C++ d'origine :

```cpp
uint8_t checksum(std::vector<uint8_t> data, uint8_t length) {
  uint8_t sum = 0;
  for (size_t i = 1; i < length; i++) sum += data[i];   // exclut data[0]=0x02
  return 256 - sum;                                      // complément à deux (u8)
}
```

Algorithme exact : **somme (mod 256) de tous les octets à partir de l'index 1**
(l'en‑tête `0x02` est exclu ; le checksum lui‑même **n'est pas encore présent** au
moment du calcul), puis **complément à deux** (`256 − somme`, tronqué à 8 bits).

En Rust — `frame` est la trame **sans** l'octet de checksum final :

```rust
/// Checksum SUZUMI. `frame` = tous les octets AVANT le checksum (en-tête 0x02 inclus).
/// Équivaut à `(256 - Σ frame[1..]) mod 256`, soit la négation en complément à deux.
pub fn compute_checksum(frame: &[u8]) -> u8 {
    frame[1..]
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b))
        .wrapping_neg() // 0u8.wrapping_sub(sum) == 256 - sum (mod 256)
}
```

> ⚠️ À la **réception**, le firmware appelle `checksum(rx, at)` où `at` = index de
> l'octet de checksum → il somme `rx[1..at]` (donc hors en‑tête **et** hors checksum),
> ce qui est cohérent avec le calcul ci‑dessus.

### 6.4 Séquence de handshake (boot / reconnexion) ✅ source

Le climatiseur **ne répond pas** aux requêtes tant que le handshake n'est pas établi.
La séquence est critique. Les **8 trames sont des constantes pré‑calculées** (checksum
déjà inclus) — les émettre **telles quelles**, ne rien recalculer.

**Trames `HANDSHAKE[6]`** (octets décimaux, du firmware) :

```
HANDSHAKE[0] = {2, 255, 255, 0,   0, 0, 0,   2}
HANDSHAKE[1] = {2, 255, 255, 1,   0, 0, 1,   2, 254}
HANDSHAKE[2] = {2, 0,   0,   0,   0, 0, 2, 2, 2, 250}
HANDSHAKE[3] = {2, 0,   1,   129, 1, 0, 2, 0, 0, 123}
HANDSHAKE[4] = {2, 0,   1,   2,   0, 0, 2, 0, 0, 254}  // ⚠️ 254=0xFE (pedobry, éprouvé) ; alt. checksum-correct = 251=0xFB (o0Zz) — cf. note ci-dessous
HANDSHAKE[5] = {2, 0,   2,   0,   0, 0, 0, 254}
```

**Trames `AFTER_HANDSHAKE[2]`** :

```
AFTER_HANDSHAKE[0] = {2, 0, 2, 1, 0, 0, 2, 0, 0, 251}
AFTER_HANDSHAKE[1] = {2, 0, 2, 2, 0, 0, 2, 0, 0, 250}
```

> ⚠️ **Divergence `HANDSHAKE[4]` (dernier octet)** — repérée en recoupant avec
> `o0Zz/climate-uart` (§14). pedobry termine cette trame par **`254` (0xFE)**, mais la
> **règle de checksum donne `251` (0xFB)** (Σ index 1..8 = 5 → 256−5 = 251) — c'est la
> valeur qu'utilise o0Zz (`kSyn5`). Les **7 autres trames sont checksum‑correctes** ; seule
> celle‑ci ne l'est pas côté pedobry. Comme le firmware pedobry **fonctionne sur le terrain
> avec 0xFE**, l'unité **ne valide probablement pas** le checksum des trames de handshake
> (init figées). **Recommandation** : garder les octets pedobry tels quels pour la parité,
> mais si le handshake échoue au banc, **tester `0xFB`**.

**Déroulé exact** (`setup()` → `start_handshake()` puis `getInitData()`) :

```
1. Envoyer HANDSHAKE[0..5]  (6 trames)
2. Attendre 2000 ms          (trame interne DELAY dans la file)
3. Envoyer AFTER_HANDSHAKE[0..1] (2 trames)
4. getInitData() : enfiler 10 requêtes de lecture (§6.4.1)
5. set_wifi_led(...) : LED WiFi de l'unité (ON/OFF, §6.5)
```

**Cadence d'émission** : la file de commandes est vidée par `process_command_queue_()`
avec un **délai minimal de `COMMAND_DELAY = 100 ms` entre deux trames** (et **jamais**
pendant qu'une trame est en cours de réception — `rx_message_` doit être vide). Le
`2000 ms` de l'étape 2 est réalisé par une commande spéciale `DELAY` insérée dans la
file (pas un `sleep` bloquant). → ce n'est **pas** 50 ms comme supposé initialement.

#### 6.4.1 Données initiales `getInitData()`

Après le handshake, le firmware demande **10 valeurs** (une requête de lecture chacune) :

```
POWER_STATE, [SELF_CLEAN si capteur], MODE, TARGET_TEMP, FAN,
POWER_SEL, SWING, ROOM_TEMP, OUTDOOR_TEMP, SPECIAL_MODE
```

> **Note reconnexion** : si l'unité est coupée/rallumée ou le câble débranché, **rejouer
> le handshake complet** puis `getInitData()`. Un watchdog logiciel (aucune trame reçue
> pendant N secondes) doit forcer ce re‑handshake (§5 state-machine).

### 6.5 Types de commandes `ToshibaCommandType` ✅ source

Valeurs **exactes** (`toshiba_climate_mode.h`). Elles servent à la fois de champ `[12]`
en émission (lecture ou écriture) et d'identifiant du capteur/réglage en réception.

```rust
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmdType {
    Handshake    = 0,    // 0x00 — trames de handshake (interne)
    Delay        = 1,    // 0x01 — pseudo-commande d'attente (interne file)
    PowerState   = 128,  // 0x80 — ON/OFF (valeurs STATE, §6.8)
    PowerSel     = 135,  // 0x87 — niveau de puissance 50/75/100 % (PWR_LEVEL)
    ComfortSleep = 148,  // 0x94 — déclaré dans l'enum mais NON utilisé par le firmware
                         //        (valeurs/sémantique inconnues — à caractériser au scan)
    Fan          = 160,  // 0xA0 — ventilation (FAN)
    Swing        = 163,  // 0xA3 — orientation (SWING)
    Mode         = 176,  // 0xB0 — mode CVC (MODE)
    TargetTemp   = 179,  // 0xB3 — consigne °C (offset +16 si mode 8°, §6.8)
    RoomTemp     = 187,  // 0xBB — température ambiante mesurée (lecture)
    OutdoorTemp  = 190,  // 0xBE — température extérieure (lecture ; 127 = invalide)
    WifiLed1     = 222,  // 0xDE — LED WiFi (octet 1)
    WifiLed2     = 223,  // 0xDF — LED WiFi (octet 2)
    SelfClean    = 203,  // 0xCB — auto-nettoyage (SELF_CLEAN_STATE)
    SpecialMode  = 247,  // 0xF7 — préréglage/spécial (SPECIAL_MODE)
    IduStatus    = 228,  // 0xE4 — trame étendue unité intérieure (§6.8)
    OduStatus    = 229,  // 0xE5 — trame étendue unité extérieure (§6.8)
}
```

> **`scan()`** (débogage) : le firmware balaye `requestData(i)` pour `i` de **128 à 254**
> afin de découvrir les capteurs d'un modèle non répertorié. À reproduire pour une
> commande MQTT `santuario/toshiba/<zone>/scan` (cf. §12, point 6).

### 6.6 Modes de fonctionnement `MODE` ✅ source

⚠️ **Il n'existe pas de valeur de mode « OFF »** : l'arrêt passe par `PowerState`
(`STATE::OFF`), pas par le champ MODE. Le « mode auto » = `HEAT_COOL`.

| Valeur (déc / hex) | `MODE` | Mode ESPHome | Description |
|:------------------:|--------|--------------|-------------|
| 65 / 0x41 | `HEAT_COOL` | `heat_cool` | Automatique (chaud/froid) |
| 66 / 0x42 | `COOL` | `cool` | Refroidissement |
| 67 / 0x43 | `HEAT` | `heat` | Chauffage |
| 68 / 0x44 | `DRY` | `dry` | Déshumidification |
| 69 / 0x45 | `FAN_ONLY` | `fan_only` | Ventilation seule |

Marche/arrêt via `PowerState` : `STATE::ON = 48 (0x30)`, `STATE::OFF = 49 (0x31)`.

### 6.7 Préréglages `SPECIAL_MODE` ✅ source

| Valeur (déc) | `SPECIAL_MODE` | Nom (chaîne ESPHome) |
|:------------:|----------------|----------------------|
| 0  | `STANDARD`    | `Standard` |
| 1  | `HI_POWER`    | `Hi POWER` |
| 2  | `SILENT_1`    | `Silent#1` |
| 3  | `ECO`         | `ECO` |
| 4  | `EIGHT_DEG`   | `8 degrees` (garde hors‑gel) |
| 5  | `SLEEP`       | `Sleep` |
| 6  | `FLOOR`       | `Floor` |
| 7  | `COMFORT`     | `Comfort` |
| 10 | `SILENT_2`    | `Silent#2` |
| 32 | `FIREPLACE_1` | `Fireplace 1` |
| 48 | `FIREPLACE_2` | `Fireplace 2` |

> Les **valeurs ne sont pas contiguës** (0,1,2,3,4,5,6,7,10,32,48) → utiliser une table
> explicite, **jamais** un `preset as u8` séquentiel. La liste des presets réellement
> exposés est configurable côté ESPHome (`supported_presets`).

### 6.8 Enums de valeurs `FAN` / `SWING` / `STATE` / `PWR_LEVEL` ✅ source

```rust
#[repr(u8)] enum Fan { Quiet=49, Low=50, Mode2=51, Medium=52, Mode4=53, High=54, Auto=65 }
//                     (Mode2 = « Low-Medium », Mode4 = « Medium-High » : modes custom)
#[repr(u8)] enum Swing {
    Off=49, Vertical=65, Horizontal=66, Both=67,
    VFix1=80, VFix2=81, VFix3=82, VFix4=83, VFix5=84, // positions verticales fixes
}
#[repr(u8)] enum State { On=48, Off=49 }
#[repr(u8)] enum PwrLevel { Pct50=50, Pct75=75, Pct100=100 }
#[repr(u8)] enum SelfClean { Running=0x18, Off=0x10 }
```

Le select « Vertical Air Direction » ESPHome mappe :
`Off/Swing/Top/Middle Top/Middle/Middle Bottom/Bottom` → `Off/Vertical/VFix1..VFix5`.

### 6.9 Parsing des réponses `parseResponse()` ✅ source

Le récepteur **accumule octet par octet** (`handle_rx_byte_`) et valide de façon
incrémentale (`validate_message_` : en‑tête `0x02`, `[2]==0x03`, longueur via `[6]`,
checksum). Une trame complète est ensuite dispatchée **selon sa longueur totale** :

| Longueur | Signification | Type en `[?]` | Valeur en `[?]` |
|:--------:|---------------|:-------------:|:---------------:|
| **15** | réponse à une lecture | `[12]` | `[13]` |
| **16** | **ACK** de commande | — | *(ignorée)* |
| **17** | réponse à une lecture (variante) | `[14]` | `[15]` |
| **22** | trame étendue ODU/IDU | `[12]` | offset 13 |
| **24** | trame étendue ODU/IDU (variante) | `[14]` | offset 15 |

Décodage par type :

| Type | Décodage |
|------|----------|
| `TargetTemp` | consigne = `value` (°C). **Si mode `EIGHT_DEG` actif : `value -= 16`** |
| `RoomTemp` | temp ambiante = `value` (°C, `int8`) ; **127 = invalide** |
| `OutdoorTemp` | temp ext. = `value as i8` ; **127 = invalide** |
| `Mode` | `MODE` (§6.6) ; n'écrase le mode que si l'unité est ON et pas en auto‑nettoyage |
| `Fan` | `FAN` (§6.8) |
| `Swing` | `SWING` (§6.8) |
| `PowerState` | `STATE` : OFF → mode `off` ; ON → redemande `Mode`/`SelfClean` |
| `PowerSel` | `PWR_LEVEL` |
| `SpecialMode` | `SPECIAL_MODE` (§6.7) → preset courant |
| `SelfClean` | `SELF_CLEAN` : `RUNNING`=0x18 (mode affiché `off`) / `OFF`=0x10 |

### 6.10 Capteurs de diagnostic ODU / IDU (optionnels) ✅ source

Trames **étendues** (`OduStatus=0xE5`, `IduStatus=0xE4`), longueur 22 ou 24.
**Offset de base** : `off = 13` si longueur 22, `off = 15` si longueur 24.

**ODU (`0xE5`)** :

| Capteur | Octet | Unité | Décodage |
|---------|:-----:|:-----:|----------|
| `cdu_td_temp` | `off+0` | °C | `int8` (tube de refoulement) |
| `cdu_ts_temp` | `off+1` | °C | `int8` (tube d'aspiration) |
| `cdu_te_temp` | `off+2` | °C | `int8` (évaporateur ODU) |
| `cdu_load` | `off+3` | % | **`value / 1.7`** (charge compresseur) |
| `cdu_iac` | `off+6` | A | `value` (courant compresseur) |

**IDU (`0xE4`)** :

| Capteur | Octet | Unité | Décodage |
|---------|:-----:|:-----:|----------|
| `fcu_tc_temp` | `off+0` | °C | `int8` (échangeur IDU) |
| `fcu_tcj_temp` | `off+1` | °C | `int8` (jonction échangeur IDU) |
| `fcu_fan_rpm` | `off+2` | RPM | `value` (ventilateur IDU) |

> **Comportement d'émission (à corriger vs. supposition initiale)** : le composant est un
> **PollingComponent** — `update()` (par défaut **toutes les 120 s**) redemande activement
> `RoomTemp` (+ `OutdoorTemp` si capteur, + `SelfClean` si actif). Les trames ODU/IDU et
> les changements faits **à la télécommande** arrivent de façon **non sollicitée**. Il ne
> faut donc **pas** compter sur un push « toutes les 1‑2 s » : prévoir un polling
> périodique **et** l'écoute des pushes.

### 6.11 Encodage de la consigne de température ✅ source

- **Mode standard** : consigne = entier °C, **plage 17–30 °C** (`MIN_TEMP_STANDARD=17`,
  `MAX_TEMP=30`). Pas de demi‑degrés.
- **Mode 8° (garde hors‑gel `EIGHT_DEG`)** : plage **5–13 °C** (défaut 8). Bascule
  **automatique** : demander une consigne `< 17` fait passer en `EIGHT_DEG` ; `≥ 17`
  revient en `STANDARD`. **Sur le fil, la valeur est décalée de +16** (ex. 8 °C → octet
  `24`) à l'émission, et `−16` à la réception.
- `set_wifi_led(on)` (LED WiFi de l'unité) : ON = `WifiLed1=0x05` puis `WifiLed2=0x00` ;
  OFF = `WifiLed1=0x00` puis `WifiLed2=0x80`.

---

## 7. Étapes détaillées de développement

### Phase 1 : Environnement et squelettage (1h)

1. Installer `espup` et `cargo-generate`.
2. Générer le projet : `cargo generate esp-rs/esp-idf-template`.
3. Configurer `.cargo/config.toml` pour la cible `xtensa-esp32-espidf`.
4. Ajouter les dépendances dans `Cargo.toml` (voir §5).
5. Configurer `sdkconfig.defaults` :
   ```
   CONFIG_ESP_MAIN_TASK_STACK_SIZE=8192
   CONFIG_ESP_SYSTEM_EVENT_TASK_STACK_SIZE=2048
   CONFIG_FREERTOS_UNICORE=n
   CONFIG_UART_ISR_IN_IRAM=y
   CONFIG_MBEDTLS_DYNAMIC_BUFFER=1
   ```
6. Vérifier la compilation : `cargo build --release`.

### Phase 2 : Transposition du protocole (3h)

1. **Reprendre les constantes** documentées : `HANDSHAKE[6]` + `AFTER_HANDSHAKE[2]`
   (§6.4), préfixes fixes des trames lecture/écriture (§6.2), enums (§6.5–6.8).
2. **Implémenter `compute_checksum`** (`wrapping_neg`, voir §6.3/§8.1).
3. **Implémenter `validate_frame`** : en‑tête `0x02`, `[2]==0x03`, longueur via `[6]`,
   checksum (§8.1) — de préférence en accumulation incrémentale (§6.9).
4. **Définir les structures** (consigne = **entier** °C, pas de demi‑degrés) :
   ```rust
   pub struct ToshibaStatus {
       pub power: bool,               // depuis PowerState (STATE::On/Off)
       pub mode: OperationMode,       // MODE 65..69 (OFF = power=false)
       pub target_temp: u8,           // 17..30 (ou 5..13 en mode 8°, déjà « dé-offseté »)
       pub current_temp: Option<i8>,  // RoomTemp ; None si 127 (invalide)
       pub fan_speed: Fan,
       pub preset: Option<SpecialMode>,
       pub swing: Swing,
       pub pwr_level: Option<PwrLevel>,
       pub self_clean: bool,
       pub outdoor_temp: Option<i8>,  // None si 127
       // Diagnostics ODU/IDU optionnels (§6.10) :
       pub cdu_td_temp: Option<i8>, pub cdu_ts_temp: Option<i8>, pub cdu_te_temp: Option<i8>,
       pub cdu_load_pct: Option<f32>, // = octet / 1.7
       pub cdu_iac_a: Option<u8>,
       pub fcu_tc_temp: Option<i8>, pub fcu_tcj_temp: Option<i8>, pub fcu_fan_rpm: Option<u16>,
   }
   ```
5. **Implémenter `build_read`/`build_write`** : assembler préfixe fixe + `cmd` (+ `value`)
   + checksum (§6.2). Gérer le décalage `+16` de la consigne en mode 8° (§6.11).
6. **Implémenter `parse_response`** : dispatch par **longueur** (15/16/17/22/24, §6.9)
   puis par type → `ToshibaStatus`.
7. **Écrire les tests unitaires host-side** (`tests/test_protocol.rs`) : valider checksum
   et parsing **sur les trames constantes connues** (les 8 trames de handshake ont un
   checksum vérifiable) + trames d'état capturées au banc.

### Phase 3 : Interface UART (1h30)

1. Initialiser UART2 (ou UART1) avec les bons paramètres :
   ```rust
   let config = uart::config::Config::new()
       .baudrate(Hertz(9600))
       .data_bits(uart::config::DataBits::DataBits8)
       .parity(uart::config::Parity::ParityEven)  // ⚠️ EVEN
       .stop_bits(uart::config::StopBits::STOP1);
   ```
2. Configurer les pins **GPIO25 (TX ESP → RX unité)** et **GPIO26 (RX ESP ← TX unité)**
   (défaut du composant ESPHome ; cf. §3.2 pour le croisement et la vérification au banc).
3. Implémenter `send_bytes(data: &[u8])` avec flush après envoi.
4. Implémenter `read_bytes(timeout_ms: u32) -> heapless::Vec<u8, 64>` (buffer circulaire).
5. **Gérer le framing** : détection du start-byte, lecture de la longueur, attente du checksum.

### Phase 4 : WiFi et MQTT (2h)

1. **WiFi** : Utiliser `esp_idf_svc::wifi::EspWifi` en mode Station.
   - Lecture des credentials depuis NVS (flash) ou variables d'environnement au build.
   - Reconnexion automatique avec backoff exponentiel.
2. **MQTT** : Utiliser le client intégré à `esp_idf_svc::mqtt::client::EspMqttClient`.
   - Connexion au broker Mosquitto Pi5 (`192.168.1.141:1883`, `allow_anonymous`).
   - LWT (Last Will Testament) pour signaler la déconnexion.
   - **Préfixe** : rester dans l'espace **local non bridgé** `santuario/toshiba/<zone>/…`
     (cf. `docs/integration-toshiba-shorai-esphome.md` §5 — **ne PAS bridger vers le
     GX** ; valider avec `verify-no-loop.sh`).
   - **Topic d'état** (publish) : `santuario/toshiba/<zone>/state` — JSON structuré.
   - **Topic de commande** (subscribe) : `santuario/toshiba/<zone>/command`.
   - **Disponibilité** : `santuario/toshiba/<zone>/status` — `online` / `offline`.
   > **Cohérence Pi5** : le module `energy-manager logic/toshiba_ac` est prévu pour le
   > schéma **ESPHome/HA‑climate** (sous‑topics `mode/state`, `target_temperature/command`…).
   > Si ce firmware Rust doit s'y brancher **sans modifier le module Pi5**, reproduire ce
   > schéma de sous‑topics plutôt qu'un unique blob JSON — **à figer après le 1er boot**
   > (`mosquitto_sub -t 'santuario/toshiba/#' -v`).
3. **Format JSON d'état** (exemple — valeurs conformes §6) :
   ```json
   {
     "power": true,
     "mode": "heat",
     "target_temp": 22,
     "current_temp": 21,
     "fan_speed": "auto",
     "preset": "Standard",
     "swing": "vertical",
     "pwr_level": 100,
     "outdoor_temp": 8,
     "cdu_load_pct": 45.3,
     "self_clean": false,
     "timestamp": 1720000000
   }
   ```
4. **Format JSON de commande** (exemple) :
   ```json
   {
     "cmd": "set",
     "power": true,
     "mode": "cool",
     "target_temp": 24,
     "preset": "eco"
   }
   ```

### Phase 5 : Machine à états et logique applicative (3h)

```rust
pub enum State {
    Boot,           // Initialisation hardware
    HandshakeInit,  // Envoi des 6 trames INIT
    HandshakeWait,  // Attente 2s
    HandshakeAfter, // Envoi des 2 trames AFTER
    Online,         // Communication normale
    Error,          // Timeout ou checksum invalide
    RetryDelay,     // Attente avant re-handshake (10s)
}
```

1. **Gestion de la file d'attente** : `heapless::spsc::Queue` ou `embassy_sync::channel` pour stocker les commandes MQTT à envoyer.
2. **Boucle principale** (task FreeRTOS) :
   - Si `Online` et file non vide → envoyer commande UART.
   - Lire les données UART disponibles (timeout 200 ms).
   - Valider et parser les trames reçues.
   - Si trame valide → mettre à jour `ToshibaStatus` et publier MQTT si changement détecté (delta).
   - Si timeout persistant (3x) → transition vers `Error` puis `RetryDelay`.
3. **Watchdog logiciel** : Si aucune trame reçue pendant 60s, forcer un re-handshake.
4. **Déduplication** : Ne publier MQTT que si l'état a changé (évite le spam).

### Phase 6 : Configuration et NVS (1h)

1. Stocker en NVS (flash) via `esp_idf_svc::nvs::EspNvs` :
   - `wifi_ssid`, `wifi_pass`
   - `mqtt_broker`, `mqtt_port`, `mqtt_user`, `mqtt_pass`
   - `device_id` (pour les topics MQTT)
   - `uart_tx_pin`, `uart_rx_pin` (optionnel)
2. **Premier boot** : Si NVS vide, démarrer en mode AP (WiFi Access Point) avec un serveur HTTP minimal pour configurer via un formulaire web.
   - Alternative : utiliser le port série (UART0) pour injecter la config en CLI.

### Phase 7 : Tests et validation (4h–8h)

1. **Tests unitaires (host)** :
   - `test_checksum` : valider sur des trames capturées réelles.
   - `test_parse_status` : vérifier le décodage d'une trame d'état brute.
   - `test_build_command` : vérifier que `build_command(CmdType::TargetTemp, 22)` produit la bonne séquence.
2. **Tests sur cible nue (ESP32)** :
   - Vérifier l'envoi du handshake avec un analyseur logique (Saleae, PulseView).
   - Simuler le climatiseur avec un second ESP32 ou un PC (USB-UART) envoyant des trames de réponse pré-enregistrées.
3. **Tests réels avec le climatiseur** :
   - Démarrer le handshake, observer les réponses dans les logs (UART0).
   - Vérifier que la température ambiante et l'état ON/OFF sont corrects.
   - Envoyer des commandes MQTT et vérifier la réaction de l'unité (marche/arrêt, changement de mode, réglage température).
   - Tester les presets avancés (`8 degrees`, `Fireplace`, etc.) si l'unité les supporte.
4. **Tests de robustesse** :
   - Débrancher/rebrancher le câble CN22 → vérifier la reconnexion auto.
   - Couper le WiFi → vérifier la reconnexion MQTT et le LWT.
   - Envoyer une commande invalide → vérifier que le firmware ne panique pas.

---

## 8. Détails techniques critiques

### 8.1 Checksum & validation ✅ source

```rust
/// Checksum SUZUMI : `frame` = trame SANS l'octet de checksum (en-tête 0x02 inclus).
pub fn compute_checksum(frame: &[u8]) -> u8 {
    frame[1..].iter().fold(0u8, |a, &b| a.wrapping_add(b)).wrapping_neg()
}

/// Validation d'une trame reçue complète (checksum au dernier octet).
/// Reproduit `validate_message_` : en-tête 0x02, octet [2]==0x03, longueur via [6].
pub fn validate_frame(data: &[u8]) -> Result<(), ProtocolError> {
    if data.len() < 8   { return Err(ProtocolError::TooShort); }
    if data[0] != 0x02 { return Err(ProtocolError::BadHeader); }
    if data[2] != 0x03 { return Err(ProtocolError::BadFrame); }
    // Le firmware calcule l'INDEX de l'octet de checksum : cks_idx = 6 + data[6] + 1.
    // La taille totale attendue est donc cks_idx + 1 (ex. écriture data[6]=7 → idx 14, 15 o.).
    let cks_idx = 6 + data[6] as usize + 1;
    if data.len() != cks_idx + 1 { return Err(ProtocolError::BadLength); }
    let expected = compute_checksum(&data[..cks_idx]); // somme data[1..cks_idx-1]
    let got = data[cks_idx];
    if got != expected {
        return Err(ProtocolError::ChecksumMismatch { expected, got });
    }
    Ok(())
}
```

> Note : côté réception, mieux vaut **accumuler octet par octet** et valider de façon
> incrémentale (comme `handle_rx_byte_`/`validate_message_`) plutôt que d'attendre un
> buffer figé — l'unité n'envoie pas de délimiteur de fin, la longueur se déduit de `[6]`.

### 8.2 Temporisation ✅ source (constantes du firmware)

| Étape | Délai | Origine / tolérance |
|-------|-------|---------------------|
| **Inter-trame (file de commandes)** | **100 ms** | `COMMAND_DELAY` — min. entre 2 trames émises, **et** seulement si `rx_message_` vide |
| **Attente post-handshake** | **2000 ms** | pseudo-commande `DELAY` dans la file (stricte) |
| **Timeout réception UART** | **200 ms** | `RECEIVE_TIMEOUT` — sans octet reçu pendant 200 ms, purger le buffer partiel |
| **Période de polling** | **120 s** (défaut) | `update()` : redemande `RoomTemp` (+ `OutdoorTemp`/`SelfClean`). Ajustable |
| Re-handshake après échec | 10 s (conseillé) | design firmware Rust : backoff exp. max 60 s |
| Heartbeat MQTT | 60 s (conseillé) | design : publier `availability: online` + état complet |

### 8.3 Gestion des erreurs et reprise

| Erreur | Comportement |
|--------|--------------|
| Checksum invalide | Ignorer la trame, incrémenter un compteur. Au 3e échec consécutif → re-handshake. |
| Timeout UART (pas de réponse) | Attendre 10s, puis rejouer le handshake complet. |
| WiFi déconnecté | Tentative de reconnexion toutes les 5s. MQTT reste en pause. |
| MQTT déconnecté | Tentative de reconnexion toutes les 10s. Bufferiser les commandes reçues (max 10). |
| Mémoire insuffisante | Log d'erreur, redémarrage watchdog (panic handler personnalisé). |
| Commande invalide reçue (MQTT) | Répondre sur `.../command/response` avec JSON d'erreur, ne pas crasher. |

---

## 9. Déploiement et maintenance

### 9.1 Flashage initial

```bash
# Avec espflash (recommandé)
espflash flash --monitor target/xtensa-esp32-espidf/release/toshiba-suzumi-rs

# Ou cargo intégré
cargo run --release
```

### 9.2 Mise à jour OTA — ✅ en service (Shorai-31)

Seul le **premier** flash d'une carte se fait en USB (bouton BOOT, GPIO0 non relié à DTR) ;
toutes les mises à jour suivantes passent par le réseau.

**Déployer** (depuis le PC de dev, aucune action physique) :
```powershell
cd C:\Daly-BMS-Rust\firmware\toshiba-suzumi-rs\tools
.\flash-and-monitor.ps1 -Action build -NodeName Shorai-31 -SansMotDePasse
.\ota-deploy.ps1 -NodeName Shorai-31
```
`ota-deploy.ps1` : ELF → image app-only (`espflash save-image`) → copie sur le Pi5
(`/srv/ota/toshiba/<node>.bin`, SHA-256 vérifié) → publication **non retenue** de l'URL sur
`santuario/toshiba/<node>/ota` → suivi de `…/ota/status` jusqu'à la nouvelle identité sur
`…/firmware`. Durée mesurée : 2 à 13 min selon le débit WiFi de l'unité.

**Mot de passe WiFi** : une build sans `WIFI_PASS` est la norme pour l'OTA — le firmware relit
le mot de passe enregistré en NVS par le firmware précédent (`"wifi_cred":"nvs"` dans
`…/firmware`). `WIFI_PASS` n'est requis que pour le premier flash USB d'une carte neuve.

**Topics** : `…/ota` (URL, subscribe) · `…/ota/status` (`start` / `progress N%` / `done` /
`error …`, non retenu) · `…/firmware` (retenu : `version`, `build` = hash git[-dirty]@epoch,
`slot` = `ota_0`/`ota_1`, `wifi_cred`).

**Garde-fous firmware** (`src/ota.rs`, `src/main.rs`) :
- URL acceptée seulement si `http://<hôte du broker>[:port]/<fichier>` (`config::ota_url_allowed`).
- `Content-Length` obligatoire et ≤ taille du slot (0x180000) ; effacement limité à l'image ;
  `complete()` vérifie l'image avant activation ; tout échec laisse tourner le firmware actuel.
- WiFi/MQTT indisponibles au démarrage → redémarrage et nouvel essai ; échec définitif (aucun
  identifiant WiFi) ou 10 démarrages consécutifs en échec → retour automatique au firmware de
  l'autre slot (`ota::network_failed`, compteur en RAM RTC `.rtc_noinit`). Ce retour arrière est
  logiciel : le rollback du bootloader n'est pas activé (le bootloader ne se met pas à jour par OTA).

**Serveur OTA Pi5** : `ota-server.service` → `/srv/ota/ota_server.py` (source :
`tools/ota_server.py`), port **8099** (8080 = daly-bms-server), MSS TCP bridé à **128 o**.
Le réseau `StarTh` est diffusé par plusieurs points d'accès : le firmware scanne, se connecte au
plus fort par BSSID et réévalue toutes les 10 min si le lien passe sous −70 dBm (`src/roam.rs`).
Associée à un point d'accès faible (−81 dBm), la carte perdait 20 à 73 % des trames de 1000 à
1472 o ; sur le plus fort (−56 dBm), 0 % et une OTA complète en ~1,5 min. Le bridage MSS 128 du
serveur OTA reste une marge de sécurité.

**Diagnostic série** : `tools/monitor-passive.ps1` écoute COM6 **sans reset**. Le pont
CP210x/pilote Windows peut répéter indéfiniment la dernière ligne reçue (flot de lignes
identiques au-delà du débit possible à 115 200 bauds) : ce n'est pas une sortie du firmware.

### 9.3 Configuration runtime

- **NVS** : stockage persistant des credentials WiFi/MQTT.
- **Mode AP de secours** : si WiFi inconnu au boot, créer un AP `Toshiba-Setup-<chipid>` avec un captive portal HTTP.
- **UART0 CLI** : commandes `wifi-set`, `mqtt-set`, `reboot`, `status` accessibles via le port série de debug.

---

## 10. Ressources et documentation

| Ressource | Lien |
|-----------|------|
| The Rust on ESP Book | https://docs.esp-rs.org/book/ |
| esp-idf-hal documentation | https://docs.esp-rs.org/esp-idf-hal/ |
| esp-idf-svc examples | https://github.com/esp-rs/esp-idf-svc/tree/master/examples |
| Code source C++ référence (pedobry) | https://github.com/pedobry/esphome_toshiba_suzumi |
| 2ᵉ implémentation (validation croisée, §14) | https://github.com/o0Zz/climate-uart — `src/protocols/toshiba.cpp` |
| ESP-IDF UART API | https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/peripherals/uart.html |
| Projet connexe (Shorai) | https://github.com/toremick/shorai-esp32 |
| Projet connexe (TConnect) | https://github.com/Vpowgh/TConnect |
| Discord communautaire | https://discord.gg/wYYFawvqfr |
| **Voie ESPHome du projet** (câblage, YAML, MQTT, module EM) | `docs/integration-toshiba-shorai-esphome.md` |

**Fichiers source vérifiés** (juillet 2026, branche `main`) pour la spec §6/§8 :
`components/toshiba_suzumi/{toshiba_climate.cpp, toshiba_climate.h,
toshiba_climate_mode.cpp, toshiba_climate_mode.h, climate.py}`.

**Modèles couverts par le composant** (donc par ce protocole) : Seiya, Suzumi Plus,
Shorai Premium, Daiseikai 9, **Shorai Edge** (RAS‑B07 … RAS‑B24). MCU testés :
ESP32 (WROOM‑32D) et ESP8266. → **compatible avec les 3 unités intérieures du projet.**

---

## 11. Calendrier prévisionnel

| Phase | Durée (heures) | Cumul (heures) |
|-------|:--------------:|:--------------:|
| Environnement + squelettage | 1 | 1 |
| Protocole (transposition + tests unitaires) | 3 | 4 |
| UART (init, read, write, framing) | 1.5 | 5.5 |
| WiFi + MQTT (connexion, topics, JSON) | 2 | 7.5 |
| Logique applicative (state machine, queue, watchdog) | 3 | 10.5 |
| Configuration NVS + mode AP secours | 1 | 11.5 |
| Tests sur cible + débogage réel | 4–8 | 15.5–19.5 |
| **Total** | | **~2–3 jours intensifs** ou **1 semaine à rythme normal** |

---

## 12. Conseils supplémentaires et pièges à éviter

1. **Démarrage progressif** : Commencez par un MVP qui envoie le handshake et affiche les réponses brutes en hexadécimal sur la console UART0 (sans MQTT). Validez le handshake avant d'ajouter la pile réseau.
2. **Logging** : Utilisez `esp_idf_svc::sys::link_patches()` et `esp_idf_svc::log::EspLogger` pour avoir les traces sur UART0. Activez `CONFIG_LOG_DEFAULT_LEVEL_DEBUG` pendant le développement.
3. **Parité UART** : C'est le piège le plus courant. Le C++ source utilise `parity: EVEN`. Si vous configurez `None`, le climatiseur ignorera silencieusement toutes les trames.
4. **Level-shifter** : Ne pas négliger l'étage de conversion de niveau. Un simple diviseur résistif côté RX peut suffire, mais un TXB0108 est plus sûr et bidirectionnel.
5. **Version de secours** : Avant le premier flash sur le hardware définitif, testez avec un ESP32 de développement et assurez-vous de pouvoir entrer en mode boot (GPIO0 → GND) en cas de brick.
6. **Scan de capteurs inconnus** : Le C++ original propose une fonction `scan()` (balaye `requestData(i)`, `i` = 128→254) pour découvrir les capteurs sur des modèles non répertoriés. Prévoir une commande MQTT `santuario/toshiba/<zone>/scan` qui active un mode debug et logue toutes les trames inconnues.
7. **Mémoire** : L'ESP32 a 520 Ko de SRAM. Utilisez `heapless::Vec` et `heapless::String` pour éviter les allocations dynamiques dans le hot path (UART/MQTT).
8. **Task priorities** : Donnez une priorité FreeRTOS plus élevée à la task UART que à la task MQTT pour ne pas manquer de trames.

---

## 13. Checklist de validation avant mise en production

- [ ] Handshake réussi sur 10 démarrages consécutifs sans intervention.
- [ ] Commandes ON/OFF, mode, température testées et réactives (< 2s).
- [ ] Reconnexion WiFi testée (coupure 30s, reprise automatique).
- [ ] Reconnexion MQTT testée (broker redémarré, LWT correct).
- [ ] Déconnexion/reconnexion CN22 testée (re-handshake auto).
- [ ] Capteurs ODU/IDU parsés correctement (si présents sur l'unité).
- [ ] Mémoire stable : pas de fuite détectée sur 24h de fonctionnement (`esp_get_free_heap_size()`).
- [ ] Watchdog hardware alimenté (`CONFIG_ESP_TASK_WDT_EN=y`).
- [ ] Mode AP de secours fonctionnel (si WiFi invalide).
- [ ] Binaire signé pour OTA (si fonctionnalité activée).

---

## 14. Validation croisée avec `o0Zz/climate-uart`

> Source : [`o0Zz/climate-uart`](https://github.com/o0Zz/climate-uart),
> `src/protocols/toshiba.cpp` — une **2ᵉ implémentation C++ indépendante** du protocole
> Toshiba UART, au sein d'une bibliothèque multi‑marques (Mitsubishi, **Toshiba**, Daikin
> S21, Sharp, LG, Hitachi H‑Link, Fujitsu). Modèles Toshiba cités : **Seiya, Shorai, Yukai**.

### 14.1 Verdict : **même protocole** (confirmation)

Recoupement octet par octet : STX `0x02`, structure de trame (`[6]=dataSize+5`,
`[11]=dataSize`, données = `{fonction, valeur}`), **checksum identique**
(`−Σ octets[1..]`), et **valeurs identiques** pour les codes fonction et les mappings :

| | pedobry (notre réf.) | o0Zz | |
|---|---|---|---|
| Power / Mode / Setpoint | `0x80 / 0xB0 / 0xB3` | `kFunctionPowerState/UnitMode/Setpoint` idem | ✅ |
| Fan / Swing / RoomTemp | `0xA0 / 0xA3 / 0xBB` | idem | ✅ |
| Power ON/OFF | `0x30 / 0x31` | `kPowerStateOn/Off` idem | ✅ |
| Modes (Auto/Cool/Heat/Dry/Fan) | `0x41..0x45` | idem | ✅ |
| Fan (Quiet…Auto) | `0x31..0x36, 0x41` | `kFanQuiet/Lvl1..5/Auto` idem | ✅ |
| Swing (Fix/V/H/Both/Pos1‑5) | `0x31,0x41‑43,0x50‑54` | idem | ✅ |
| Handshake | 8 trames | **7/8 identiques** | ⚠️ voir 14.2 |

→ Deux reverse‑engineering indépendants convergent : **notre spécification §6 est fiable.**

### 14.2 Un écart à connaître : `HANDSHAKE[4]` / `kSyn5`

Détaillé en §6.4 : dernier octet **`0xFE` (pedobry) vs `0xFB` (o0Zz, checksum‑correct)**.
L'unité ignore vraisemblablement le checksum des trames d'init → garder `0xFE`, tester
`0xFB` seulement si le handshake échoue au banc.

### 14.3 Apports utiles de o0Zz (à considérer)

1. **Codes fonction supplémentaires nommés** par o0Zz, **absents** de pedobry — non
   caractérisés, à sonder au `scan()` : `kFunctionStatus = 0x88`, `kFunctionGroup1 = 0xF8`.
   (pedobry expose plutôt `SPECIAL_MODE = 0xF7`, absent de o0Zz.)
2. **Indice de parsing des réponses** : o0Zz marque les réponses avec
   `type = commande | masque_réponse = 0x10 | 0x80 = 0x90` (octet `[3]`). Utile pour
   distinguer une **réponse** (`[3]=0x90`) d'un **ACK/commande** — complément à notre
   dispatch par longueur (§6.9).
3. **Timeout** : `kPacketReadTimeoutMs = 250 ms` (vs `RECEIVE_TIMEOUT = 200 ms` pedobry) —
   même ordre de grandeur ; 200–250 ms est la bonne fenêtre.
4. **Architecture logicielle** (inspiration directe pour notre `protocol.rs` / `uart.rs`) :
   o0Zz sépare un **transport UART abstrait** (portable ESP32/Arduino) d'une **classe
   protocole par marque** exposant une API unifiée (`query/sendCommand/setState/getState/
   getRoomTemperature`). En Rust : un `trait UartTransport` + un `struct ToshibaProtocol`
   pur (sans I/O) testable sur host → aligne bien avec les règles projet (#16 supervision,
   décisions/parsing purs et testés).

### 14.4 Ce que o0Zz **ne** couvre pas (→ on garde pedobry comme référence primaire)

o0Zz/Toshiba est un **sous‑ensemble** « contrôle de base ». Il **n'implémente pas** ce que
nous avons déjà documenté et qui a de la valeur pour le projet :

- **Diagnostics ODU/IDU** (`0xE5`/`0xE4` : `cdu_*`, `fcu_*`, charge compresseur, RPM) — §6.10.
- **Température extérieure** (`0xBE`) — §6.5.
- **Auto‑nettoyage** (`0xCB`) et **LED WiFi** (`0xDE`/`0xDF`).
- **Presets / modes spéciaux** (`0xF7` : 8°/garde hors‑gel, ECO, Hi‑Power, Sleep…) — §6.7/§6.11.

### 14.5 Conclusion pour le projet

**Aucun ajout protocolaire indispensable** : notre spec §6 est déjà un **sur‑ensemble** de
o0Zz/Toshiba. Actions retenues : (a) **note `HANDSHAKE[4]`** intégrée (§6.4) ; (b) **sonder
`0x88`/`0xF8`** lors du `scan()` de mise au point ; (c) **s'inspirer de l'architecture
transport/protocole** de o0Zz pour le découpage Rust ; (d) fenêtre timeout **200–250 ms**.
pedobry reste la **référence primaire** (couverture complète : diagnostics + presets).

---

## 15. Paysage des protocoles Toshiba — NE PAS CONFONDRE ⚠️

Il existe **deux familles de protocoles série Toshiba, incompatibles**. Un contrôleur
prévu pour l'un **ne fonctionnera pas** sur l'autre. Nos 3 unités **Shorai Edge**
(splits résidentiels) relèvent **exclusivement** de la voie **CN22 / SUZUMI**.

| Critère | **Voie CN22 / SUZUMI (LA NÔTRE)** | Voie A/B « TCC‑Link » |
|---|---|---|
| Bus physique | connecteur **CN22** (port de l'adaptateur WiFi d'origine) | **bus filaire A/B** (2 fils de la télécommande murale) |
| Familles d'unités | **splits résidentiels** : Seiya, Suzumi Plus, **Shorai (Edge/Premium)**, Daiseikai, Yukai | **central / VRF / light‑commercial** (ex. RAV‑SM406BTP‑E) via télécommande **RBC‑AMT32E** |
| UART | **9600** 8E1 | **2400** 8E1 |
| Début de trame | **STX `0x02`** + préfixe fixe | **octet d'adresse source** (`0x00` master / `0x40` remote / `0xFE` broadcast) |
| Adressage | non (liaison point‑à‑point) | **oui** (`FROM|TO|OPCODE1|COUNT|MODE|OPCODE2|…`) |
| Checksum | **`256 − Σ(octets[1..])`** (complément à deux) | **XOR** de tous les octets (ex. `00 FE 10 02 80 8A` → CRC `E6`) |
| Modes (octet) | `0x41..0x45` | `1=Heat, 2=Cool, 3=Fan, 4=Dry, 6=Auto` |
| Fan (octet) | `0x31..0x36, 0x41` | `2=Auto, 3=High, 4=Med, 5=Low` |
| Implémentations | **pedobry** (réf.), **o0Zz** (§14) | **issalig/toshiba_air_cond**, makusets/esphome‑toshiba‑ab, muxa/esphome‑tcc‑link |

**Conclusion** : `issalig/toshiba_air_cond` (`air/ac_protocol.h/.cpp`) implémente le
**protocole A/B TCC‑Link à 2400 bauds avec CRC XOR** — **inapplicable** à nos Shorai Edge.
Ne **pas** câbler sur A/B ni régler 2400/XOR pour nos unités. Ce projet reste utile
**uniquement** comme culture du paysage Toshiba (et comme référence si, un jour, on devait
intégrer une unité **centrale/VRF** — cas non présent dans le projet).

### 15.1 Documentation officielle Toshiba

**Aucune spécification publique officielle** du protocole série (ni CN22/SUZUMI ni A/B)
n'a été trouvée : **toutes** les implémentations connues sont **reverse‑engineered**
(analyseur logique + captures). Les documents Toshiba officiels *connexes* mais **non
pertinents** pour le protocole série applicatif : guides de **codes défaut TCC‑Link**, et
**passerelles** LonWorks/Modbus/BACnet (ex. interface **TCB‑IFLN642TLE**) — ces passerelles
parlent Modbus/LON côté client, pas le protocole CN22. → **Notre spec §6 (issue de pedobry,
recoupée o0Zz) reste la meilleure source disponible.**

---

## 16. Toolchain Rust + ESP-IDF (Windows) — carte **ESP32‑WROOM‑32U « KIT A » (IPEX)**

> Procédure **validée et corrigée** (juillet 2026) pour la cible **ESP32** (cœur
> **Xtensa LX6**, pas RISC‑V) en flux **`std` / ESP‑IDF** (celui de ce projet :
> `esp-idf-svc`). À suivre **au moment d'ajouter la partie firmware** (feature `esp32`,
> cf. §0.3) — pas avant (pas de matériel).

### 16.1 Corrections par rapport à la procédure brute

1. **❌ `rustup target add xtensa-esp32-espidf` — NE PAS exécuter.** Ce n'est **pas** un
   target rustup standard (rustc upstream n'a pas de backend Xtensa) — vérifié : absent de
   `rustup target list`. Le target Xtensa est **fourni par le toolchain `esp`** qu'installe
   **`espup`**. Il n'y a rien à « ajouter » via rustup.
2. **⚠️ `idf-installer.exe` (ESP‑IDF officiel) — inutile ici.** En flux Rust `std`,
   **`esp-idf-sys` (via `embuild`) télécharge et compile ESP‑IDF automatiquement** à la 1ʳᵉ
   build, dans un dossier privé. Installer l'IDF officiel séparément est optionnel et peut
   créer des **conflits de version**. Prérequis réels : **Python 3** et **Git** dans le PATH.
3. **❗ Étape manquante critique : sourcer `export-esp`** après `espup install` (définit
   `PATH`, `LIBCLANG_PATH`, `LIBCLANG_BIN_PATH`…). Sans ça → build échoue (libclang
   introuvable). Windows PowerShell : `. $HOME/export-esp.ps1` ; Linux/macOS :
   `. $HOME/export-esp.sh`. (À refaire à chaque nouveau shell, ou automatiser.)
4. **✅ Recommandé : générer depuis le template** `esp-rs/esp-idf-template` (via
   `cargo generate`) → fournit `build.rs`, `[build-dependencies] embuild` et un
   `.cargo/config.toml` correct. Le `Cargo.toml` minimal ci‑dessus **manque** `build.rs` +
   `embuild` → la build ESP‑IDF ne se déclenche pas.

### 16.2 Procédure complète (ordre exact, rien d'omis)

> Commandes identiques Windows (PowerShell **ou** Git Bash) / Linux / macOS, sauf mention
> `[Windows]`. Ne **jamais** faire `rustup target add …` ni `idf-installer.exe` (§16.1).

**Étape 0 — Prérequis à installer une fois** (globaux, pas liés au projet) :

- **Git** — https://git-scm.com (indispensable pour cloner).
- **Rust** (rustup) — https://rustup.rs.
- **Python 3** dans le PATH (utilisé par le build ESP‑IDF).
- **[Windows] Pilote USB‑série** de la carte : selon la puce USB‑UART du KIT A,
  **CP210x** (Silicon Labs) ou **CH340/CH341** (WCH). Sans lui, **aucun port `COMx`
  n'apparaît**. (Sous Linux : `/dev/ttyUSB0` via `cp210x`/`ch341`, ajouter l'utilisateur
  au groupe `dialout`.)

**Étape 1 — Récupérer le code depuis Git et se placer dans le crate** :

```bash
# Cloner le dépôt (HTTPS)
git clone https://github.com/thieryus007-cloud/Daly-BMS-Rust.git

# Entrer dans le dépôt
cd Daly-BMS-Rust

# Se placer sur la branche de travail (tant qu'elle n'est pas mergée dans main)
git checkout claude/toshiba-suzumi-docs-gt2w6d
#   (après merge : rester sur `main` → `git checkout main && git pull`)

# Aller dans le crate firmware (c'est ICI qu'on travaille)
cd firmware/toshiba-suzumi-rs
```

**Étape 2 — Vérifier les couches pures SUR HOST** (sans matériel, sans ESP‑IDF ; utilise
le toolchain épinglé `1.94.1` du dépôt) :

```bash
cargo test                                   # doit afficher "test result: ok"
cargo clippy --all-targets -- -D warnings    # doit finir sans warning
```

**Étape 3 — Installer la toolchain ESP (une seule fois)** — nécessaire **seulement** pour
compiler/flasher l'ESP32 (pas pour l'étape 2) :

```bash
cargo install espup espflash ldproxy
espup install                       # installe le toolchain `esp` (Xtensa) + LLVM
#   ⚠️ SOURCER l'environnement à CHAQUE nouveau terminal (sinon libclang introuvable) :
#     [Windows PowerShell] : . $HOME/export-esp.ps1
#     [Linux / macOS]      : . $HOME/export-esp.sh
```

**Étape 4 — Compiler et flasher l'ESP32** — **⚠️ possible uniquement une fois la partie
firmware ESP32 ajoutée au crate** (fichiers `uart.rs`/`wifi.rs`/`mqtt.rs`/`main.rs` +
feature `esp32` + `build.rs`/`embuild` + `.cargo/config.toml` + `sdkconfig.defaults`, cf.
§0.3 « TODO matériel » et §16.3). Aujourd'hui le crate est une **lib pure** (pas de binaire
à flasher). Une fois cette partie en place :

```bash
# Depuis firmware/toshiba-suzumi-rs, avec le toolchain esp actif :
cargo +esp run --release            # build (ESP-IDF auto-fetch 1re fois) + flash + monitor
#   ou manuellement (préciser le port) :
espflash flash --monitor --chip esp32 --port COM3 --baud 921600 \
  target/xtensa-esp32-espidf/release/toshiba-suzumi-rs
#   [Linux] remplacer COM3 par /dev/ttyUSB0
```

> **Note toolchain** : l'étape 2 (host) utilise `1.94.1` (fichier `rust-toolchain.toml`
> à la racine du dépôt) ; l'étape 4 (ESP32) exige le toolchain **`esp`** → soit `cargo +esp`
> comme ci‑dessus, soit ajouter un `firmware/toshiba-suzumi-rs/rust-toolchain.toml` avec
> `channel = "esp"` (fait basculer aussi les builds host sur `esp`, ce qui est OK).
>
> **Si le flash échoue** (« Failed to connect ») : maintenir le bouton **BOOT** (GPIO0)
> enfoncé pendant le lancement du flash, relâcher après le début du transfert. Vérifier le
> bon port `COMx` (Gestionnaire de périphériques) et l'**antenne IPEX** branchée (§16.4).

### 16.3 Fichiers projet (corrigés)

`Cargo.toml` — ajouter **`build.rs` + `embuild`** (versions à garder **mutuellement
compatibles** ; suivre les pins du template) :

```toml
[dependencies]
esp-idf-svc = { version = "0.49", features = ["binstart"] }  # tire hal + sys
log = "0.4"

[build-dependencies]
embuild = "0.32"
```

`build.rs` (généré par le template) :

```rust
fn main() { embuild::espidf::sysenv::output(); }
```

`.cargo/config.toml` — **compléter** la version fournie :

```toml
[build]
target = "xtensa-esp32-espidf"

[target.xtensa-esp32-espidf]
linker = "ldproxy"
runner = "espflash flash --monitor"
rustflags = ["--cfg", "espidf_time64"]   # requis ESP-IDF v5.x — MANQUAIT

[unstable]
build-std = ["std", "panic_abort"]        # MANQUAIT (toolchain esp)

[env]
MCU = "esp32"                             # MANQUAIT
ESP_IDF_VERSION = "v5.2"                   # v5.1/v5.2/v5.3 selon besoin
```

`sdkconfig.defaults` (à la racine) — **OK tel quel** :

```
CONFIG_IDF_TARGET="esp32"
CONFIG_ESPTOOLPY_FLASHMODE="dio"
CONFIG_ESPTOOLPY_FLASHFREQ="40m"
CONFIG_ESPTOOLPY_FLASHSIZE="4MB"
CONFIG_PARTITION_TABLE_SINGLE_APP=y
```
> Si OTA voulu plus tard (§9.2) : passer à une table de partition **avec** slots OTA
> (`CONFIG_PARTITION_TABLE_TWO_OTA`), pas `SINGLE_APP`.

### 16.4 Matériel — antenne **IPEX/u.FL** (variante `‑U`)

⚠️ Le suffixe **`U`** (ESP32‑WROOM‑32**U**) = module à **connecteur u.FL/IPEX**, **sans
antenne PCB**. → **Brancher obligatoirement une antenne 2,4 GHz externe** sur l'IPEX
**avant** de mettre sous tension le WiFi. Sur le module nu, il n'y a en général **pas de
« switch » d'antenne** à basculer (contrairement à certaines devkits à résistance 0 Ω entre
PCB et IPEX) : l'IPEX est **l'unique** voie. Sans antenne → portée WiFi quasi nulle /
brownouts. (Cf. instabilités d'alim §3.3.)

### 16.5 Récapitulatif

| Aspect | Valeur validée |
|--------|----------------|
| Toolchain | **`esp`** via `espup` (❌ pas `rustup target add`) |
| Target | `xtensa-esp32-espidf` (cœur Xtensa LX6) |
| ESP‑IDF | **auto‑fetch** par `esp-idf-sys`/embuild (❌ pas d'installer séparé) |
| Env | **sourcer `export-esp`** (LIBCLANG_PATH…) |
| Flash | `cargo run --release` (runner espflash) ou `espflash flash --monitor` |
| Antenne | **IPEX externe obligatoire** (variante `‑U`) |

---

## 17. Mise en service réseau (WiFi) & identité du nœud

Couche **config déjà faite + testée** sur host (`src/config.rs`, `NodeConfig`) ; le
code WiFi ESP‑IDF (`wifi.rs`) ne fera que la consommer (à réception matériel).

### 17.1 Décision : **station WiFi** (pas d'AP principal) + **AP de secours**

- Les ESP **doivent rejoindre `StarTh` en mode station** : c'est la seule façon
  d'atteindre le **broker Mosquitto du Pi5** (`192.168.1.141`). Un **AP « réseau local »
  comme réseau principal serait contre‑productif** — chaque ESP serait **isolé** sur son
  propre réseau et **ne pourrait plus parler au broker** (tout le monde doit être sur le
  **même LAN**).
- L'AP n'a de sens qu'en **secours/provisioning** : si la connexion station échoue au boot,
  l'ESP lève un AP `Shorai-31-setup` (portail captif) → on n'est **jamais bloqué**.
  `ap_fallback = true` par défaut. **C'est le schéma retenu** (station + repli AP).

### 17.2 Config minimale — **une ligne par unité**

```rust
// Suffit à mettre en service : StarTh, DHCP, broker Pi5, hostname/topics dérivés.
let cfg = NodeConfig::new("Shorai-31")
    .with_wifi_pass(option_env!("WIFI_PASS").unwrap_or_default()); // injecté au flash
cfg.validate().expect("config invalide");
// → hostname "Shorai-31", topics santuario/toshiba/Shorai-31/{state,command,availability}
```

Défauts appliqués par `new()` : `wifi_ssid="StarTh"`, `ip=Dhcp`, `mqtt=192.168.1.141:1883`,
GPIO `33/32`, `ap_fallback=true`.

### 17.3 Mot de passe WiFi — **jamais commité** (règle projet #12)

Le SSID `StarTh` est en défaut (non secret), **mais pas le mot de passe**. Le fournir au
**flash** via variable d'environnement, lue par `option_env!` :

```bash
# Windows PowerShell : $env:WIFI_PASS="<mot de passe saisi au flash>"; cargo +esp run --release
# Linux / macOS      : WIFI_PASS="<mot de passe saisi au flash>" cargo +esp run --release
```

Alternatives : provisionner en **NVS** (persistant, modifiable sans reflash), ou un fichier
**`.env` local non commité** (déjà couvert par `.gitignore`) sourcé avant le flash.
**Ne jamais écrire le mot de passe dans un fichier commité.**

### 17.4 Adresse IP — IP fixe par plan d'adressage

- Les unités du plan ci-dessous sont en **IP fixe côté firmware** :
  `NodeConfig::new(node).with_planned_ip()` (appelé par `main.rs`) applique
  `config::STATIC_IP_PLAN` avec passerelle/DNS `192.168.1.1`, masque `/24`
  (`LAN_GATEWAY`, `LAN_NETMASK`, `LAN_DNS`). `wifi.rs` crée alors la netif station en
  adresse fixe (`EspNetif::new_with_conf`, `ClientConfiguration::Fixed`).
- Une unité **hors plan** reste en **DHCP**.
- Filet de sécurité : si le réseau ne monte pas après une mise à jour (adresse
  inutilisable, etc.), `ota::network_failed` redémarre puis, après 10 échecs, revient
  au slot précédent.

### 17.5 Plan de nommage & d'adressage

`node_name` = **hostname** = **segment de topic** = base du **SSID AP secours**.

| node_name | Topics | IP fixe |
|-----------|--------|:-------:|
| `Shorai-31` | `santuario/toshiba/Shorai-31/…` | `192.168.1.41` |
| `Shorai-32` | `santuario/toshiba/Shorai-32/…` | `192.168.1.42` |
| `Shorai-33` | `santuario/toshiba/Shorai-33/…` | `192.168.1.43` |
| `Shorai-34…37` | `…/Shorai-3x/…` | DHCP (hors plan) |

> Plan `.41–.43` choisi par l'utilisateur. Adresses prises connues : `141` = Pi5,
> `120` = GX. La plage DHCP de la box n'est pas connue : une réservation ou une
> exclusion de `.41–.43` côté box évite qu'un autre appareil reçoive ces adresses.
> Côté Pi5, `[energy_manager.toshiba_ac].zones` liste ces noms (souscription réelle par
> wildcard `santuario/toshiba/+/state`).

### 17.6 Reste au firmware (à réception matériel)

`wifi.rs` consommera `NodeConfig` : `EspWifi` **station**, `set_hostname(node_name)`,
DHCP **ou** IP statique, **reconnexion à backoff**, et **bascule AP** (`ap_ssid()`) si la
station échoue après N tentatives. La config (défauts, validation, dérivation) est **déjà
faite et testée** — `wifi.rs` n'ajoute que l'I/O ESP‑IDF.

---

## 18. Contrôle par présence (capteurs **Aqara FP2**)

**Stratégie retenue** pour la phase contrôle des Toshiba : **présence** (3 FP2, un par
pièce). Politique : **ECO dès absence**, **OFF après 5 min d'absence**, **retour de
présence → rallumage + preset normal**. Simple et énergétiquement sain (une clim est une
**charge** ; on ne la pilote pas sur la fréquence AC comme la coupe DEYE).

### 18.1 Pipeline

```
FP2 (×3, 1/pièce) ──MQTT présence──► energy-manager logic/toshiba_ac
                                        │  decide_presence(present, absence_s, eco, off)
                                        ▼
              santuario/toshiba/<Shorai-3x>/command  ◄── presence_command_json(action)
                                        │  {"preset":"eco"} / {"power":false} / restore
                                        ▼
                          firmware ESP32 (mqtt_payload::parse_command → Client)
```

### 18.2 État (fait vs. à câbler)

- ✅ **Décision pure + testée** (`logic/toshiba_ac/rules.rs`) :
  `decide_presence(present, secs_since_presence, eco_after, off_after) -> PresenceAction`
  et `presence_command_json(action)`.
- ✅ **Config** : `[energy_manager.toshiba_ac]` `control_enabled` (**OFF** par défaut),
  `eco_after_secs=0`, `off_after_secs=300` (+ validation `off ≥ eco`).
- ✅ **Boucle d'émission câblée + testée** (§18.5) : `PresenceControl` (pur) + tick 1 Hz +
  publication débouncée. **Reste** (à réception des FP2) : la **source de présence** réelle
  (le pont FP2 qui publie `presence/<zone>`) et **activer `control_enabled=true`**.

### 18.3 Table de décision

| Présence | Temps d'absence | Action | Commande JSON publiée |
|:--------:|:---------------:|--------|-----------------------|
| oui | — | `Occupied` (restaure) | `{"power":true,"preset":"standard"}` |
| non | `< eco_after` | `Occupied` (grâce) | *(idem — pas de changement)* |
| non | `eco_after … off_after` | `Eco` | `{"preset":"eco"}` |
| non | `≥ off_after` | `Off` | `{"power":false}` |

> L'appelant n'émet **que sur changement** d'action (anti‑rebattement) — pas à chaque tick.

### 18.4 Source de présence FP2 — **intégration LOCALE** (résultat de recherche, juillet 2026)

⚠️ **Le FP2 est en WiFi (PAS Zigbee)** — alimenté USB‑C permanent, expose ses **zones
(jusqu'à 30)** comme capteurs. → **Zigbee2MQTT ne s'applique pas.**

Le FP2 **parle nativement HomeKit (HAP)**, un protocole **100% local et hors‑ligne**
(aucun compte Apple ni Internet requis — HA le confirme). C'est **la** voie locale, **en
parallèle du cloud Aqara** (la liaison du FP2 au cloud Aqara via l'app reste indépendante).
Deux options :

| Option | Principe | Pour nous |
|--------|----------|-----------|
| **A. Pont `aiohomekit` → MQTT** *(recommandé)* | Petit service **Python sur le Pi5** : `aiohomekit` (contrôleur HomeKit **IP autonome**, sans HA ni cloud) s'appaire à chaque FP2, lit présence + zones, **publie en MQTT** sur notre broker | **Colle au projet** : MQTT‑natif, **sans dépendance Home Assistant**, 100% local sur le Pi5 |
| **B. Home Assistant + `HomeKit Device`** (`homekit_controller`) | HA s'appaire au FP2 en **local/offline**, expose présence/zones ; un pont HA→MQTT (statestream/automation) republie | **❌ Écarté** (décision : pas de HA). Repli présence = **client HAP `fp2-proxy`**, §18.8 — pas HA. |

> **Hébergement = Pi5 existant, AUCUN matériel supplémentaire.** `aiohomekit` fait du
> **HomeKit‑over‑IP** : le FP2 étant en **WiFi**, il est joignable sur le LAN (`StarTh`,
> `192.168.1.x`) — **pas de radio dédiée** (ni coordinateur Zigbee, ni Thread Border Router,
> ni dongle Bluetooth). Le pont tourne comme **service systemd** sur le Pi5, à côté de
> Mosquitto (publie en local `127.0.0.1:1883`) ; charge négligeable (3 accessoires suivis).
> Prérequis **logiciels** (pas matériels) : **venv Python 3.11** (déjà sur l'OS du Pi5) +
> `aiohomekit`, et **découverte mDNS/Bonjour** qui exige FP2 et Pi5 sur le **même
> sous‑réseau L2** (déjà le cas : tout sur `StarTh`). Si le multicast WiFi est capricieux :
> viser l'**IP directe** du FP2, ou passer le Pi5 en **Ethernet**.

> **Contrainte HomeKit (à vérifier sur l'appareil)** : un accessoire HomeKit s'appaire à
> **un seul contrôleur** via le code d'appairage (Apple Home **ou** HA/aiohomekit — pas les
> deux). La liaison **cloud Aqara reste possible en parallèle**. Donc « local + cloud
> Aqara » = **OK** ; « HA/aiohomekit **et** Apple Home simultanés » = non.

**Contrat MQTT proposé** (le pont publie, l'EM consomme) — messages *retained* :
```
santuario/toshiba/presence/<Shorai-3x>   →  {"present": true|false, "ts": <epoch>}
```
(un topic par pièce, aligné sur le nom du nœud ; le FP2 gérant plusieurs zones, le pont
agrège en une présence « pièce » ou publie par zone selon le découpage).

### 18.5 Câblage EM — ✅ **fait** (`crates/energy-manager/src/logic/toshiba_ac/`)

Réalisé (2026‑07‑07), **inerte tant que `control_enabled=false`** :

1. **Souscription** : `santuario/toshiba/presence/+` ajouté à `all_subscriptions` (`mqtt/topics.rs`),
   + builder `publish::toshiba_command(zone)` = `santuario/toshiba/<zone>/command`.
2. **Décision pure** (`rules.rs`, **testée**) : `parse_presence_zone`, `PresencePayload`
   (`{"present":bool}` ; `ts` ignoré → on ancre l'horloge d'absence sur l'`Utc::now()` local),
   et **`PresenceControl`** — suit la présence **par zone** (`on_presence`) et renvoie, à
   l'évaluation, **uniquement** les `(zone, action)` **changées** (`evaluate`). Ancrage du
   compteur d'absence à `now` au **premier** message d'une zone → pas d'OFF intempestif au boot.
3. **Boucle** (`mod.rs`, `spawn_critical`, règle #16) : `tokio::select!` avec un tick **1 Hz**
   (gardé par `control_enabled`) → `control.evaluate(now, eco, off)` → publie
   `presence_command_json` sur `.../<zone>/command` (non‑retained). Le nom de zone du topic de
   présence = zone de commande (le pont FP2 publie déjà sous le nom du nœud Toshiba → **pas de
   table de mapping**). La branche présence du `select!` alimente `PresenceControl`.

**Reste** : poser les FP2 + le pont qui publie `presence/<zone>`, puis **`control_enabled=true`**.

### 18.6 Le pont (Option A) — **scaffold en place**

Livré : **`bridge/aqara-fp2-mqtt/`** (service Python, à héberger sur le Pi5) :
- ✅ **Cœur pur testé** (`fp2_bridge/core.py`) : config, topics/payloads du contrat MQTT,
  agrégation présence (OU des zones FP2), anti‑rebattement + heartbeat. **7 tests**
  (`python3 tests/test_core.py`) — aucune dépendance, tournent sans matériel.
- ✅ CLI (`discover` / `pair` / `dump` / `run`), publisher MQTT (`paho`, LWT), unité
  **systemd**, `config.example.toml`, `.gitignore` (les clés d'appairage = secrets).
- ⏳ **Couche HomeKit** (`fp2_bridge/hap.py`) : **scaffold à finaliser sur un FP2 réel**
  (appels `aiohomekit` marqués `# VERIFY`, dépendants de la version + de l'appareil).

### 18.7 À finaliser / décider (à réception des FP2)

- **Finaliser `hap.py`** sur un FP2 réel (appairage `pair`, repérage des zones via `dump`).
- **Vérifier l'appairage** mono‑contrôleur (ce pont **ou** Apple Home ; cloud Aqara en //).
- **Mapping** FP2 → pièce → `Shorai-3x` (renseigner `device_id` via `discover`).
- **Câbler l'EM** : souscrire `santuario/toshiba/presence/+`, appliquer `decide_presence`
  (§18.5), activer `control_enabled`.
- Confirmer **ECO immédiat / OFF 5 min** ou ajuster `eco_after_secs`/`off_after_secs`.
- **Si l'appairage `aiohomekit` résiste** sur le vrai FP2 : basculer sur un **client HAP
  type `ebaauw/fp2-proxy`** (§18.8) — **pas** Homebridge, **pas** Home Assistant.

> **Sources** : Aqara FP2 (WiFi, HomeKit, multi‑zones) — aqara.com ; HomeKit = protocole
> local/offline — home‑assistant.io/integrations/homekit_controller ; `aiohomekit`
> contrôleur HomeKit IP autonome — github.com/Jc2k/aiohomekit.

### 18.8 Plan de repli présence FP2 + **pourquoi PAS Homebridge** (décision 2026‑07‑07)

**Voie primaire inchangée** = pont **`aiohomekit → MQTT`** (§18.4 option A,
`bridge/aqara-fp2-mqtt/`, ~90 % fait ; ne reste que `hap.py` sur un FP2 réel). `aiohomekit`
est un **contrôleur HomeKit‑IP autonome** = la **bonne catégorie** pour *lire* un accessoire
HomeKit, 100 % local, MQTT‑natif, empreinte minimale.

**❌ Homebridge + plugins (`homebridge-aqara-presence-sensor-fp2`, `homebridge-easy-mqtt`)
— ÉCARTÉ.** Vérifié le 2026‑07‑07 :

1. **Ces deux plugins n'existent pas** (absents du registre npm). Les plugins Aqara réels
   pour Homebridge (`homebridge-mi-aqara`…) parlent au **hub Aqara** ou au **cloud** ; or le
   FP2 **n'a pas de hub** → cette voie retombe sur le **cloud Aqara**, exactement ce que
   §18.4 veut éviter.
2. **Erreur de catégorie (le point de fond)** : Homebridge est un **serveur d'accessoires**
   (il expose du non‑HomeKit *vers* Apple Home) — **pas un contrôleur**. Le FP2 est **déjà**
   un accessoire HomeKit ; le *lire* exige un **contrôleur HAP**, ce qu'un plugin Homebridge
   **ne sait pas faire nativement**. C'est précisément pour cela que **`ebaauw/fp2-proxy`**
   est un **projet séparé** embarquant un **client HAP** (et non un simple plugin).
3. **Sortie = HomeKit, pas MQTT** : il faudrait un second pont pour ressortir la donnée. Et
   Homebridge ajoute un **runtime Node.js permanent** sur le Pi5 (à rebours de la posture
   « churn mémoire » du projet) **sans rien simplifier** : la contrainte d'appairage
   **mono‑contrôleur** du FP2 reste identique dans tous les cas.

**✅ Repli retenu si `aiohomekit` coince sur le vrai FP2 = client HAP type
`ebaauw/fp2-proxy`.** Client HAP **éprouvé, spécifique FP2** (même catégorie qu'`aiohomekit`,
mais logique d'appairage/lecture d'occupation FP2 déjà rodée). Il vise nativement
deCONZ/Hue → pour nous : **réutiliser son appairage + sa lecture d'occupation** et
**publier sur notre contrat MQTT** `santuario/toshiba/presence/<Shorai‑3x>` (§18.4) au lieu
de pousser vers une passerelle Zigbee. **Aucune brique domotique tierce ajoutée.**

**Écosystème tiers — décision utilisateur :**

- **Home Assistant = NON** (option B de §18.4 abandonnée). Le repli présence ne passe
  **jamais** par HA.
- Si une brique domotique devait être ajoutée **un jour** (hors périmètre actuel), ce serait
  **Hubitat** ou **Homey Pro** — pas HA. Ni l'une ni l'autre n'est **requise** pour lire le
  FP2 : la voie MQTT locale (aiohomekit **ou** client HAP `fp2-proxy`) reste **autonome**.

**🔭 À SURVEILLER (option Rust future) — `phunapps/hap-rust`.** Contrôleur HAP **pur Rust**
(même catégorie qu'`aiohomekit`, IP/mDNS, crypto Ed25519/X25519/ChaCha20‑Poly1305). Intérêt
**pour nous spécifiquement** : energy‑manager étant déjà en Rust, un contrôleur HAP Rust
pourrait à terme **lire le FP2 directement dans energy‑manager** → supprimer le service
Python `aqara-fp2-mqtt` **et** un process (on garderait quand même le topic MQTT
`presence/<zone>` pour le pont scénario C / Grafana).
**Écarté aujourd'hui** (constaté 2026‑07‑07) : **pré‑release**, rien sur crates.io, seul
l'**appairage** est prouvé (M5 `hap-pairing`) ; **lecture partielle**, **écriture et surtout
`subscribe`/events NON implémentés** (M6/M7 planifiés) → présence en **polling** (latence
dégradée), et **zéro vécu FP2**. **Déclencheur de ré‑évaluation** : quand **M7
`hap-controller`** livre **lecture + `subscribe`** et **publie sur crates.io**.

> **Ordre de préférence figé** : **(1) `aiohomekit`** (en cours) → **(2) client HAP
> `fp2-proxy` adapté MQTT** → *(à surveiller, futur)* **contrôleur HAP Rust `hap-rust`**
> (déclencheur : M7 `hap-controller` + crates.io) → *(jamais)* Homebridge / Home Assistant.
>
> **Sources** : `ebaauw/fp2-proxy` = client HAP séparé pour le FP2 (Homebridge ne peut pas
> appairer un accessoire HomeKit) — github.com/ebaauw/fp2-proxy ;
> `phunapps/hap-rust` = contrôleur HAP Rust (pré‑release, M5) — github.com/phunapps/hap-rust.

### 18.9 Manuel FP2 — faits matériels & visibilité Apple Home (2026‑07‑07)

Source : **`docs/AQARA Presence-Sensor-FP2_User-Manual.pdf`** (sur `main`). Faits utiles
pour finaliser `hap.py` et régler la logique de présence.

**Modèle HomeKit exposé (→ dimensionne `hap.py`)**

- Exposé à HomeKit **sans hub**. *« If FP2 is added to Apple Home, the area syncs
  automatically, creating occupancy sensors »* → **chaque zone = un capteur d'occupation**
  HomeKit (sync auto ; nom de zone synchronisable en option), **+ présence globale** **+
  luminosité** (light sensor).
- Jusqu'à **30 zones** ; plan 16×20 = 320 cellules (0,5 m/cellule). Les zones se
  **configurent dans l'app Aqara** (obligatoire), **indépendamment** de l'appairage HomeKit.
- → `hap.py` doit s'attendre à **N services *Occupancy*** (un par zone) + 1 light sensor ;
  l'agrégation « pièce » = **OU** des zones (déjà dans `core.py`). Le mapping zone→pièce se
  fera au `dump` sur l'appareil réel.
- *(NB : le manuel mentionne un « Hub with Wi-Fi Local Automation » — c'est pour
  l'automatisation **locale côté Aqara**, PAS pour la lecture HomeKit ; aiohomekit lit le FP2
  **sans hub Aqara**.)*

**Timing — à accorder avec notre logique (`decide_presence`)**

- Le FP2 a **son propre délai d'absence** : **défaut 10 min** (réglable 1 s–23h59min).
  Latence présence→absence **6–30 s**.
- ⚠️ **À régler COURT côté FP2** (délai d'absence de zone minimal) pour que **notre**
  `off_after_secs=300` (5 min, §18.3) **gouverne** réellement l'extinction — sinon les
  **10 min** du capteur **masquent** nos 5 min. À valider à la mise en service (§18.7).

**Appairage / reset (utile pour appairer à aiohomekit)**

- Reset : appui **> 10 s** = reset ; **10 appuis successifs** = réglages usine. LED **jaune
  clignote vite** = mode réseau/appairage.
- **Exclusivité de contrôleur confirmée** : pour appairer à aiohomekit, **retirer d'abord le
  FP2 d'Apple Home**. Le lien **app Aqara (cloud) reste actif en parallèle**.

**Visibilité Apple Home + energy-manager — 3 scénarios**

| Scénario | Présence→MQTT (EM) | App Maison (HomeKit) | App Aqara |
|---|:---:|:---:|:---:|
| **A. FP2 → aiohomekit** *(plan actuel)* | ✅ | ❌ | ✅ |
| **B. FP2 → Apple Home seul** | ❌ *(Maison n'exporte pas en MQTT)* | ✅ | ✅ |
| **C. aiohomekit + ré‑exposition** | ✅ | ✅ *(reconstruit)* | ✅ |

- **Scénario C** = le seul qui donne **les deux** : FP2 → aiohomekit → MQTT → **serveur
  d'accessoires** (HAP‑python **ou** Homebridge + `homebridge-mqttthing`) republie un capteur
  d'occupation vers Apple Home. Ici Homebridge serait dans son rôle **légitime** de *serveur
  d'accessoires* (MQTT→HomeKit), **pas** lecteur du FP2 — cf. §18.8. Occupation
  « reconstruite » par pièce (pas la UI multi‑zones native).
- **Reco** : rester en **A** et utiliser l'**app Aqara** pour la visu iPhone du FP2
  (obligatoire de toute façon + plus riche). Ne passer en **C** que si les **tuiles de l'app
  Maison** sont explicitement souhaitées.

**Livré (scénario C) : `bridge/mqtt-homekit-occupancy/`** — service Python **HAP‑python**
(pas de Node.js), même pattern que le pont FP2 : **cœur pur testé** (`mqtt_hk/core.py` :
config+validation, routage topic→accessoire, décodage présence→valeur HAP 0/1,
anti‑rebattement — **10 tests**, `python3 tests/test_core.py`) + **glu I/O `# VERIFY`**
(`accessory.py` pyhap, `mqtt_in.py` paho) à valider à l'appairage réel. CLI `check-config`
(dry‑run sans dépendance) / `run`. Ce pont **s'appaire à l'app Maison avec SON propre PIN**
→ **inverse** de l'appairage du FP2, donc **aucun conflit** mono‑contrôleur (§18.9). Secrets :
`hap-state/accessory.state` + `config.toml` (PIN) → jamais commités. Détail →
`bridge/mqtt-homekit-occupancy/README.md`.

> **⚠️ Ce pont (D) est *superseded* par le bridge Matter (E, §18.12).** Apple Home étant un
> contrôleur **Matter**, un endpoint **Occupancy** exposé par E apparaît dans l'app Maison
> **comme** D, **plus** Homey/Google (multi‑fabric). Donc **D = stopgap** (tuiles Apple Home
> avant que le transport Matter soit câblé) ; **E = cible** (ajouter présence→Occupancy à E,
> puis retirer D). Détail → `docs/toshiba-bridges.md` §5.

### 18.10 Interop **Homie / Homey** — adaptateur Pi5 **différé** (décision 2026‑07‑07)

**Question étudiée** : adopter la convention MQTT **Homie** dès maintenant sur les 3 ESP32
(en vue d'une éventuelle passerelle **Homey Pro**). **Décision : NON — on garde
`santuario/toshiba/*` comme source de vérité, et on prévoit un *adaptateur Homie sur le Pi5*
le jour où Homey serait réellement adopté.**

**Faits (vérifiés 2026‑07‑07)**

- **Homie = convention ouverte, neutre** (homieiot), lue par plusieurs contrôleurs (Homey via
  app communautaire, openHAB, HA, Domoticz…). Ce n'est **pas** « la convention de Homey ».
- **Homey ne lit pas Homie nativement** : c'est l'app communautaire **« MQTT Hub »**
  (harriedegroot / fork RonnyWinkler) qui fait la découverte — et elle implémente **Homie
  v3.0.1** (spec 2018). Elle offre **aussi** un driver **« MQTT Device »** = mapping de topics
  **arbitraires** → capabilities Homey (donc **sans** Homie, à la main).
- **Décalage de versions** : spec Homie actuelle = **v5.0** (description en **un seul JSON**
  `$description` sous `homie/5/…`) ; v4 = beaucoup de `$`‑attributs retained ; l'app Homey =
  **v3.0.1**. Graver Homie dans le firmware **aujourd'hui** = **parier** sur une version
  (v3.0.1 pour Homey actuel ↔ v5 pour l'écosystème). Base‑topic **configurable** (défaut
  `homie/`).

**Pourquoi différer (et surtout NE PAS mettre Homie dans les ESP32)**

1. **Ripple** : `santuario/toshiba/<zone>/{state,command,availability}` + `presence/<zone>`
   est câblé dans le firmware Rust (`config.rs`), `energy-manager logic/toshiba_ac`, les ponts
   présence + scénario C, l'ingest Grafana prévu, et l'**anti‑boucle Mosquitto** (règle #11).
2. **Le contrôleur primaire (energy-manager) n'est pas Homie** → Homie ne lui apporte rien ;
   il ne sert qu'un consommateur **secondaire éventuel** (Homey). Optimiser le primaire pour un
   secondaire spéculatif = à l'envers.
3. **Coût ESP32** : Homie impose une flopée de topics auto‑descriptifs retained
   (`$homie/$name/$state/$nodes`, `$type/$properties`, `$datatype/$settable/$unit/$format`) à
   maintenir cohérents — complexité/flash en plus, zéro gain pour la boucle de contrôle.
4. **Homey n'exige pas Homie** : le driver « MQTT Device » mappe nos topics natifs à la main
   → Homie n'est qu'un **confort de découverte**, pas une porte obligatoire.

**Plan retenu (à activer si Homey Pro adopté)** : ajouter un **adaptateur Homie sur le Pi5**
(service traducteur, **même patron que le pont scénario C**) qui **miroite** l'arbre
state/command des clims vers un arbre `homie/…`, dans **la version Homie exigée par Homey à ce
moment‑là**. Publier cet arbre **hors** de l'espace bridgé `santuario/` (topic local, comme la
présence) pour respecter l'anti‑boucle. Avantages : **choix de version reporté** (pas de pari),
**zéro perturbation** du firmware/EM/contrat testé, **réversible** (pas de Homey → pas
d'adaptateur), firmware **léger**. Cohérent avec l'archi « contrat natif + fins ponts
traducteurs par consommateur externe ».

> **Sources** : homieiot.github.io (v5 actuel) ; spec‑core‑v4 (base‑topic configurable) ;
> github.com/harriedegroot/nl.hdg.mqtt (MQTT Hub Homey = Homie v3.0.1 + driver MQTT Device).

### 18.11 **HomeSpan** sur les ESP32 (clim en accessoire HomeKit natif) — étudié, **écarté**

**Question étudiée** : puisque le FP2 est HomeKit et qu'aiohomekit tourne sur le Pi5, faire des
ESP32 (pilotant les Toshiba) des **accessoires HomeKit natifs via HomeSpan** (**sans** MQTT),
commandés par aiohomekit → « tout HomeKit », architecture unifiée. **Décision : NON.**

**HomeSpan (fait)** : lib **C++/Arduino‑ESP32** mature, *serveur d'accessoires* HAP‑R2 sur
l'ESP32 (Thermostat/HeaterCooler…), s'appaire comme tout accessoire HAP (aiohomekit **ou**
Apple Home ; code d'appairage en macro).

**Asymétrie décisive** : HomeKit est **imposé** sur le FP2 (capteur Aqara qu'on *subit* →
aiohomekit = seule voie locale), mais serait **auto‑imposé** sur la clim (chaîne **nôtre** de
bout en bout → on est libres du backbone). Or sur ce maillon libre, HomeKit **coûte** :

1. **Jette la partie dure ET faite** : le protocole **SUZUMI** (vérifié 2 sources, **39 tests**
   Rust) devrait être **réécrit en C++** → **annule la décision « Rust, pas ESPHome/C++ »**
   (§0.2 #1). Réécriture de l'éprouvé, pas simplification.
2. **Aplatit la télémétrie** : diagnostics ODU/IDU (charge compresseur, courants, RPM, temp
   ext.), presets, self‑clean → un **HeaterCooler** HAP a un jeu de caractéristiques **fixe et
   limité**. On perd la richesse (projet = **monitoring**, 22 dashboards). MQTT/JSON porte tout.
3. **Déplace la commande, ne la simplifie pas** : la décision vit dans **energy‑manager (Rust,
   testé)**. « Sans MQTT », EM devrait commander **via aiohomekit (Python)** → IPC réintroduit
   (souvent MQTT) **+** saut HAP. « Sans MQTT » ne supprime pas MQTT, il le **relocalise**.
4. **Mono‑contrôleur inchangé** : ESP32 appairé à aiohomekit ⇒ **pas** aussi dans Apple Home
   (même exclusivité que le FP2) → ne donne **pas** « automatisation + tuiles iPhone » gratis.
5. **Perte du fan‑out MQTT** : l'état clim alimente EM **+** Grafana **+** ré‑expose scénario C
   **+** futur adaptateur Homie. HomeKit = point‑à‑**un** contrôleur ; MQTT = pub/sub.
6. **Échelle** : 7 FP2 + 7 ESP32 = **14 sessions HAP** chiffrées à maintenir (mDNS,
   reconnexions) vs **Mosquitto local** durci (retained + LWT). Plus fragile.

> Même en effort brut : HomeSpan économise le glue **WiFi/MQTT** (modeste, fourni par
> esp‑idf‑svc) mais force la **réécriture de SUZUMI** + **régression** des tests → **bilan net
> négatif**.

**Retenu (la vraie simplification)** : **un seul dorsal = MQTT**, HomeKit **uniquement aux
bords** — aiohomekit *lit* le FP2 (imposé) ; un **ré‑expose HAP‑python** (pont scénario C,
`bridge/mqtt-homekit-occupancy/`) donne les **tuiles iPhone**, et pourrait exposer un
**HeaterCooler** piloté par le state MQTT **si** on veut la clim dans l'app Maison — **sans**
HomeSpan, **sans** perdre la télémétrie SUZUMI, la traduction vivant sur le **Pi5** (capable),
pas sur l'ESP32 (contraint). Firmware ESP32 = **Rust + MQTT**, source de vérité.

> **Seul cas où HomeSpan gagnerait** : si le contrôle **natif Apple Home** de la clim primait
> sur l'automatisation + la télémétrie — non pertinent pour un projet de gestion d'énergie.
>
> **Source** : github.com/HomeSpan/HomeSpan (lib HomeKit Arduino‑ESP32).

### 18.12 **Matter** — évaluation « tout‑C++ (A) vs tout‑Rust (B) sur l'ESP32 » + **bridge Matter sur le Pi5** (retenu)

**Contexte** : viser une **passerelle smart‑home** (Homey Pro, Apple, Google…) *en parallèle
d'energy‑manager*. Deux options proposées mettent le stack **Matter** sur l'ESP32 (cluster
Thermostat) : **A = ESP‑Matter (C++)**, **B = rs‑matter (Rust)**.

**✅ Matter est le bon *objectif*** (mieux que HomeKit §18.9 / Homie §18.10) : **multi‑admin /
multi‑fabric** — un appareil Matter est partagé **simultanément** dans Homey **+** Apple **+**
Google (≥ 5 fabrics imposés ; Matter 1.6 juin 2026 = Joint Fabric). HomeKit (mono‑contrôleur)
et Homie ne le font pas. La vraie question n'est pas « Matter ou pas » mais **où** vit le stack.

**Évaluation A vs B — pour NOUS (pas un projet vierge)** :

- La couche protocole **SUZUMI est déjà en Rust**, vérifiée 2 sources, **39 tests**, et
  **transport‑agnostique** (§4). Donc :
  - **Option A (C++)** = **jeter** ce crate, revenir au C++, **annuler §0.2 #1**. Son « avantage »
    (récupérer le C++) ne vaut **que** pour un greenfield. Pour nous = **régression + réécriture**
    (verdict HomeSpan §18.11). **Écartée.**
  - **Option B (Rust)** = **garde** le crate (branché comme un transport de plus) ; le « downside »
    annoncé (« traduire le protocole octet par octet ») est **déjà fait**. Plus cohérente **pour
    nous**, mais **bloquée** par la maturité de **rs‑matter *embarqué*** (1ʳᵉ release, `no_std`,
    exemple ESP32‑C3, mais **expérimental / certif non éprouvée**). ESP‑Matter (A) est le stack
    **mûr/certifiable** — mais mauvais langage.
- **Piège commun A+B (récurrence §18.11)** : mettre **tout Matter sur 7 MCU** = (1) **empreinte**
  — le stack Matter (WiFi/Thread + mbedTLS + clusters) **domine** flash/RAM quel que soit le
  langage (l'« empreinte minime » de B ne vaut que pour le *parsing*) ; serré sur ESP32‑C3
  (pousse vers C6) vs firmware **MQTT plume** ; (2) **télémétrie aplatie** — le cluster
  Thermostat a un jeu d'attributs **fixe** (consignes/mode/temp) ; **presets, self‑clean,
  diagnostics ODU/IDU** non représentables (trou climate Matter **confirmé**) ; (3) **commande** —
  energy‑manager n'est pas contrôleur Matter → MQTT reste nécessaire (ou dual‑stack ESP32 =
  encore plus lourd).

**✅ RETENU : bridge Matter sur le Pi5** (dorsal MQTT inchangé ; même patron que scénario C).
Expose les clim comme **endpoints Thermostat Matter** (device‑type **Bridge/Aggregator**),
traduits depuis `santuario/toshiba/*`. Bénéfices : stack Matter **mûr là où c'est facile** (Pi5
Linux, pas 7 MCU) ; **multi‑fabric** (le bridge se commissionne dans Homey+Apple+Google) ; ESP32
**léger** (Rust+MQTT, crate 39‑tests intact) ; **télémétrie complète** préservée sur MQTT ; **un
seul point** à faire évoluer (versions Matter). **Supersède l'adaptateur Homie (§18.10)** et
peut **aussi** exposer la **présence FP2** en *Occupancy* Matter → un seul bridge pour clim **+**
présence.

**Étude d'implémentation du bridge Pi5 — 2 candidats** :

| | **Matterbridge + `matterbridge-mqtt-gateway`** | **rs‑matter (std) — bridge Rust maison** |
|---|---|---|
| Techno | matter.js / **Node.js** (tourne en 512 Mo, UI :8283) | **Rust** (rs‑matter côté *std* = son côté le plus mûr) |
| Effort | **clé en main** : plugin MQTT→Matter **thermostat** existant ; mapping = **config** | **projet** : Aggregator + N Thermostat + FanControl + commissioning (PASE/CASE) |
| Maturité | **éprouvé**, multi‑écosystème documenté | jeune même en std |
| Ajustement projet | ⚠️ **ajoute Node.js** (posture anti‑churn) mais **outil légitime** (vrai bridge Matter, ≠ Homebridge détourné §18.8) | ✅ tout‑Rust, pas de Node |

**Mapping cluster Thermostat** (`santuario/toshiba/<zone>/state` → Matter) : `LocalTemperature`
← `current_temp` (×100, centi‑°C) ; `OccupiedHeating/CoolingSetpoint` ← `target_temp` ;
`SystemMode` ← `power`+`mode` (Off/Auto/Cool/Heat/Dry/FanOnly) ; ventilation → cluster
**FanControl** séparé. **Écriture Matter → MQTT** : `SystemMode`→`{"power","mode"}`, setpoint→
`{"target_temp":N}` sur `.../command`. **Non représentable** : presets (8°/Fireplace/ECO), pwr_level,
self_clean, diagnostics ODU/IDU (restent sur MQTT/Grafana). **Coexistence EM** : le bridge est une
**2ᵉ surface de commande** (utilisateur via gateway) qui publie sur le **même** `.../command` que la
boucle présence EM → arbitrage de priorité à définir le jour venu (plomberie identique, décision = politique).

**Livré (voie tout‑Rust, choix utilisateur — pas de Node)** : crate **détaché**
`bridge/matter-toshiba-rs/` (même isolation que `firmware/toshiba-suzumi-rs`, zéro impact CI
daly-bms). **Cœur pur testé** (`cargo test` = **15 tests**, deps `serde` uniquement) :
`mapping.rs` (état↔attributs Thermostat + écriture Matter→commande), `config.rs` (`NodeConfig`
+ validation commissioning : discriminateur 0..4095, passcode non‑interdit par la spec + topics),
`bridge.rs` (orchestration transport‑agnostique, cache par zone). **Reste** derrière la feature
`matter` (deps + API rs‑matter à figer) : `matter.rs` (nœud rs‑matter = Aggregator + 1 endpoint
Thermostat/zone), `mqtt.rs` (rumqttc), `main.rs` — **pur relais** vers `bridge::Bridge`.
Détail → `bridge/matter-toshiba-rs/README.md`.

**Reco / trigger** : **ne pas câbler la couche transport maintenant** (aucune passerelle
adoptée, aucun firmware ne publie encore de `state` → rien à exposer). Le **cœur Rust est prêt**
d'avance ; la voie **Matterbridge (Node)** reste le MVP *si* on veut une preuve multi‑écosystème
immédiate sans écrire le transport rs‑matter. **À surveiller pour le natif‑B (Matter sur ESP32)** :
rs‑matter embarqué devenant *certifiable + stable* (aujourd'hui non).

> **Sources** : github.com/project-chip/rs-matter (Rust, crates.io, no_std, ex. ESP32‑C3) ;
> docs.espressif.com/projects/esp-matter (ESP‑Matter C++, production) ; Matter multi‑admin
> (matteralpha.com) ; Matter 1.6 Joint Fabric (matter-smarthome.de) ; Matterbridge
> (github.com/Luligu/matterbridge) + plugin MQTT (github.com/jyvern/matterbridge-mqtt-gateway).

---

*Bon courage ! Si vous bloquez sur un point précis (handshake, checksum, parsing d'une trame spécifique), n'hésitez pas à demander avec un extrait de log hexadécimal.*
