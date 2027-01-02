# Energy-Manager — Référence Complète — Daly-BMS-Rust

> Document de référence du binaire **energy-manager** : automatisation énergie Pi5 (port 8081, remplace Node-RED).
> Couvre l'architecture interne, les 12 modules logiques, les décisions métier en **Rust pur** (`logic/<module>/rules.rs`), les clients HTTP, le MQTT, le WebSocket live, la configuration et le dépannage.
> Fait partie de l'[architecture documentaire](./ARCHITECTURE.md).
> Dernière consolidation : 2026-06-23 (migration des règles `.grl`/`rust-rule-engine` → fonctions Rust pures).

---

## Table des matières

- [1. Vue d'ensemble](#1-vue-densemble)
  - [1.1 Rôle et positionnement](#11-rôle-et-positionnement)
  - [1.2 Flux de données général](#12-flux-de-données-général)
  - [1.3 AppBus — le bus central](#13-appbus--le-bus-central)
  - [1.4 EnergyState — état partagé](#14-energystate--état-partagé)
- [2. Structure du crate](#2-structure-du-crate)
  - [2.1 Arborescence des fichiers clés](#21-arborescence-des-fichiers-clés)
  - [2.2 Supervision fail-fast (supervise.rs / spawn_critical)](#22-supervision-fail-fast-supervisers--spawn_critical)
  - [2.3 Démarrage séquentiel (main.rs)](#23-démarrage-séquentiel-mainrs)
- [3. Modules logiques — inventaire](#3-modules-logiques--inventaire)
- [4. Modules de décision métier (rules.rs Rust pur)](#4-modules-de-décision-métier-rulesrs-rust-pur)
  - [4.1 INVERTER — publication VEBus (aucune décision)](#41-inverter--publication-vebus-aucune-décision)
  - [4.2 CHARGE_CURRENT](#42-charge_current)
  - [4.3 DEYE_COMMAND](#43-deye_command)
  - [4.4 WATER_HEATER](#44-water_heater)
  - [4.5 SOLAR_POWER](#45-solar_power)
  - [4.6 SMARTSHUNT](#46-smartshunt)
  - [4.7 IRRADIANCE](#47-irradiance)
- [5. Modules sans logique de décision](#5-modules-sans-logique-de-décision)
  - [5.1 METEO](#51-meteo)
  - [5.2 TASMOTA](#52-tasmota)
  - [5.3 SWITCH_ATS — ⚠️ dead code (keepalive seul)](#53-switch_ats---️-dead-code-keepalive-seul)
  - [5.4 PLATFORM](#54-platform)
  - [5.5 VICTRON_KEEPALIVE](#55-victron_keepalive)
- [6. Sources de données externes](#6-sources-de-données-externes)
  - [6.1 Open-Meteo (météo)](#61-open-meteo-météo)
  - [6.2 LG ThinQ (PAC chauffe-eau)](#62-lg-thinq-pac-chauffe-eau)
- [7. Topics MQTT — référence complète](#7-topics-mqtt--référence-complète)
  - [7.1 Topics souscrits (dynamiques)](#71-topics-souscrits-dynamiques)
  - [7.2 Topics souscrits (hardcodés)](#72-topics-souscrits-hardcodés)
  - [7.3 Topics publiés par energy-manager](#73-topics-publiés-par-energy-manager)
  - [7.4 Topics de persistance](#74-topics-de-persistance)
- [8. Measurements écrits dans metrics-store (redb)](#8-measurements-écrits-dans-metrics-store-redb)
  - [8.1 solar_power](#81-solar_power)
  - [8.2 solar_persist](#82-solar_persist)
  - [8.3 battery_status](#83-battery_status)
  - [8.4 inverter_status](#84-inverter_status)
  - [8.5 switch_ats](#85-switch_ats)
  - [8.6 deye_relay](#86-deye_relay)
- [9. WebSocket live events (:8081/live)](#9-websocket-live-events-8081live)
- [10. API HTTP (:8081)](#10-api-http-8081)
  - [10.1 Endpoints disponibles](#101-endpoints-disponibles)
  - [10.2 Payload /api/rules-status](#102-payload-apirules-status)
- [11. Persistance et restauration au démarrage](#11-persistance-et-restauration-au-démarrage)
- [12. Configuration — [energy_manager]](#12-configuration--energy_manager)
  - [12.1 Sections et paramètres complets](#121-sections-et-paramètres-complets)
  - [12.2 Secrets (.env)](#122-secrets-env)
- [13. Guide : modifier une fonctionnalité existante](#13-guide--modifier-une-fonctionnalité-existante)
  - [13.1 Changer un seuil ou délai (config, restart)](#131-changer-un-seuil-ou-délai-config-restart)
  - [13.2 Changer une règle de décision (recompilation requise)](#132-changer-une-règle-de-décision-recompilation-requise)
- [14. Guide : ajouter un nouveau module logique](#14-guide--ajouter-un-nouveau-module-logique)
- [15. Guide : ajouter un nouveau publish MQTT](#15-guide--ajouter-un-nouveau-publish-mqtt)
- [16. Guide : supprimer un module](#16-guide--supprimer-un-module)
- [17. Tests unitaires des règles](#17-tests-unitaires-des-règles)
- [18. Installation initiale du service](#18-installation-initiale-du-service)
- [19. Débogage](#19-débogage)
- [20. Dépannage spécifique](#20-dépannage-spécifique)
- [21. Annexe historique — IMPLEMENTATION_VERIFICATION.md (OBSOLÈTE)](#21-annexe-historique--implementation_verificationmd-obsolète)
- [22. Annexe historique — DASHBOARD_EXTENSION_GUIDE.md, parties energy-manager (OBSOLÈTE)](#22-annexe-historique--dashboard_extension_guidemd-parties-energy-manager-obsolète)
- [Voir aussi](#voir-aussi)
- [Sources consolidées](#sources-consolidées)

---

## 1. Vue d'ensemble

### 1.1 Rôle et positionnement

`energy-manager` est un binaire Rust autonome qui **remplace Node-RED** (anciennement utilisé comme orchestrateur de flux d'automatisation énergétique). Il tourne en service systemd sur le Pi5 (`energy-manager.service`), écoute le broker MQTT Mosquitto local, applique la logique métier via des modules Rust (décisions en fonctions pures `rules.rs`), et publie sur MQTT et WebSocket.

Positionnement dans l'architecture :
```
Pi5 (192.168.1.141, pi5compute)
  energy-manager (systemd, :8081)
    ├── MQTT subscribe/publish → 127.0.0.1:1883 (broker local Mosquitto natif)
    ├── Logique solaire, DEYE, chauffe-eau, charge, météo
    ├── WebSocket live events :8081/live
    └── publication MQTT → consommée par daly-bms-server (writes metrics-store)
```

Voir [./mqtt-mosquitto.md] pour l'architecture détaillée du broker MQTT et du bridge GX.
Voir [./metriques-redb-architecture.md] pour le détail de metrics-store/redb.
Voir [./deploiement-exploitation.md] pour le déploiement et la gestion systemd.

### 1.2 Flux de données général

```
MQTT (Mosquitto :1883)
        │ Publish (N/... Victron, stat/... Tasmota, etc.)
        ▼
  mqtt/client.rs  ──broadcast──▶  AppBus.mqtt_in
                                      │
                        ┌─────────────┼────────────── ... ──┐
                        ▼             ▼                      ▼
                  logic/solar   logic/deye      logic/water_heater ...
                  _power.rs     _command.rs         (11 modules)
                        │             │                      │
             ┌──────────┴─────────────┴──────────────────────┘
             │         │                     │
             ▼         ▼                     ▼
     AppBus.  AppBus.mqtt_out     AppBus.live
             │         │                     │
      /      mqtt/client.rs       live_ws/server.rs
      client.rs    (publisher)          (WebSocket :8081/live)
             │         │
            MQTT publish
               (W/... Victron, santuario/...)
```

### 1.3 AppBus — le bus central

`bus.rs` expose **4 canaux** :

| Canal | Type | Usage |
|-------|------|-------|
| `mqtt_in` | `broadcast::Sender<MqttIncoming>` | Tous les messages MQTT entrants → tous les modules |
| `mqtt_out` | `mpsc::Sender<MqttOutgoing>` | Publish MQTT depuis n'importe quel module |
| `live` | `broadcast::Sender<LiveEvent>` | Événements WebSocket live |

Cloner `AppBus` est gratuit (tous les champs sont `Arc`-backed).

### 1.4 EnergyState — état partagé

`Arc<RwLock<EnergyState>>` dans `types.rs` — struct avec tous les champs mesurés. Les modules écrivent via `.write().await`, lisent via `.read().await`.

| Groupe | Champs |
|--------|--------|
| Solaire | `dc_pv_power_w`, `pvinverter_power_w`, `solar_total_w`, `house_power_w`, `mppts` (une entrée `MpptState` par instance de `mppt_instances`) |
| Batterie | `soc_pct`, `battery_voltage_v`, `battery_current_a`, `battery_power_w`, `battery_state`, `time_to_go_sec` |
| AC/Grid | `ac_ignore` (0=réseau, 1=hors-réseau), `ac_frequency_hz` |
| VEBus | `dc_voltage_v`, `dc_current_a`, `dc_power_w`, `ac_out_voltage_v`, `ac_out_current_a`, `ac_out_power_w` |
| Chauffe-eau | `water_heater_mode`, `water_heater_temp_c`, `water_heater_target_c`, `water_heater_last_read`, `water_heater_last_change`, `water_heater_send_count`, `water_heater_temp_max_since` |
| DEYE | `deye_on`, `deye_last_change`, `deye_lockout_until` |
| Compteurs | `total_yield_today_kwh`, `pvinv_baseline_kwh`, `yield_yesterday_kwh`, `ah_charged_today`, `ah_discharged_today`, `shunt_charged_today_kwh`, `shunt_discharged_today_kwh` |

---

## 2. Structure du crate

### 2.1 Arborescence des fichiers clés

```
crates/energy-manager/
  src/
    config.rs          ← chargement [energy_manager] depuis Config.toml
    types.rs           ← types partagés (EnergyState, MqttIncoming, ...)
    bus.rs             ← AppBus (broadcast MQTT)
    main.rs            ← démarrage séquentiel de tous les modules
    monitoring.rs      ← métriques système + tokio (TODO : republier dans metrics-store)
    supervise.rs       ← spawn_critical (supervision fail-fast)
    logic/
      charge_current/  ← mod.rs + rules.rs (décision Rust pure)
      deye_command/    ← mod.rs + rules.rs (décision Rust pure, stateless)
      inverter/mod.rs  ← publication VEBus uniquement (aucune décision)
      irradiance/      ← mod.rs + rules.rs (décision Rust pure)
      meteo.rs
      platform/        ← mod.rs (état des sauvegardes du Pi5, lu dans systemd)
      smartshunt/      ← mod.rs + rules.rs (décision Rust pure)
      solar_power/     ← mod.rs + rules.rs (décision Rust pure)
      switch_ats.rs    ← ⚠️ ne lit jamais le MQTT (keepalive seul)
      tasmota.rs
      victron_keepalive/mod.rs
      water_heater/    ← mod.rs + rules.rs (décision Rust pure)
    mqtt/
      client.rs        ← client MQTT rumqttc
      topics.rs        ← constantes et fonctions de topics
    http_clients/
      open_meteo.rs    ← client Open-Meteo (météo)
      lg_thinq.rs      ← client LG ThinQ (PAC)
    live_ws/
      server.rs        ← WebSocket live events (:8081/live)
    persist/
      mod.rs           ← restauration baselines au démarrage
      batterie.rs      ← compteurs du jour de la batterie, gardés d'un démarrage à l'autre
```

> Chaque module de décision place sa logique dans un fichier `rules.rs` à côté
> de son `mod.rs` : une **fonction pure** (entrées booléennes/numériques → sortie)
> avec ses tests unitaires. Plus de fichiers `.grl` ni de moteur `rust-rule-engine`
> (retirés 2026-06 — cf. §4).

### 2.2 Supervision fail-fast (supervise.rs / spawn_critical)

Les boucles de service longue durée passent par `spawn_critical` (défini dans `supervise.rs`). Si une boucle retourne ou panique (via `panic=abort`), le process s'arrête → redémarrage automatique par systemd (`Restart=on-failure`).

**Règle absolue** : ne jamais appeler `spawn_critical` sur une tâche transitoire (one-shot, timer, traitement par-snapshot) : elle se termine normalement, ce qui provoquerait un exit indésirable.

Conséquence : plus de boucle de polling morte silencieuse pendant que le service paraît « up ».

### 2.3 Démarrage séquentiel (main.rs)

Les modules sont démarrés séquentiellement dans `main.rs`, chacun recevant un clone de `AppBus` et un `Arc<RwLock<EnergyState>>` :

```
1. Client MQTT (connexion broker local)
2. Restauration baselines (persist/)
3. Démarrage séquentiel des 12 modules logic/ via spawn_critical ou tokio::spawn
4. Démarrage serveur HTTP/WS Axum (:8081)
5. Run principal (boucle tokio)
```

---

## 3. Modules logiques — inventaire

| Fichier | Rôle | Entrées MQTT | Sorties |
|---------|------|--------------|---------|
| `solar_power.rs` | Puissance solaire temps réel, baseline journalière | MPPT power/yield, PVInverter power/energy | `solar_power` (1/s), MQTT `santuario/em/solar` (1/s), LiveEvent `solar` |
| `meteo.rs` | Publication météo Venus + reset minuit | état partagé | MQTT `santuario/meteo/venus`, `santuario/heat/1/venus`, `solar_persist` (1/jour) |
| `inverter.rs` | Données onduleur VEBus | `N/.../vebus/...` | EnergyState, LiveEvent `inverter`, MQTT `santuario/inverter/venus` |
| `smartshunt.rs` | Données batterie SmartShunt + intégration Ah | `N/.../system/0/Dc/Battery/...` | EnergyState, LiveEvent `battery`, MQTT `santuario/system/venus` |
| `irradiance.rs` | Capteur irradiance PRALRAN | HTTP GET daly-bms-server (30s) | EnergyState, LiveEvent `irradiance` |
| `tasmota.rs` | Relais chauffe-eau Tasmota | `stat/{id}/POWER`, `tele/{id}/SENSOR` | EnergyState, LiveEvent `tasmota_wh*` |
| `deye_command.rs` | Coupure DEYE — fréquence AC + état MPPT (seuil unique 51,0) | fréquence Inverter RS (`rs_ac_frequency_hz`, `freq_source`), état MPPT | MQTT Shelly RPC, EnergyState |
| `water_heater.rs` | Contrôle mode chauffe-eau LG ThinQ | état partagé (SOC, solaire, grid) | MQTT `santuario/heatpump/1/venus`, API LG ThinQ |
| `charge_current.rs` | Courant de charge VEBus | `IgnoreAcIn1`, PV power, consumption | MQTT `W/.../MaxChargeCurrent`, `W/.../PowerAssistEnabled` |
| `switch_ats.rs` | ⚠️ Keepalive ATS CHINT (ne lit JAMAIS MQTT) | aucune (timer 60s) | MQTT `santuario/switch/1/venus` |
| `platform/mod.rs` | État des sauvegardes du Pi5 (systemd) | aucune (timer configurable) | MQTT `santuario/platform/venus` |
| `victron_keepalive/mod.rs` | Keepalive Venus OS (GX broker) | aucune (timer 30s) | MQTT `R/{portal_id}/keepalive` (vide) |

---

## 4. Modules de décision métier (rules.rs Rust pur)

Chaque décision vit dans `logic/<module>/rules.rs` sous forme de **fonction Rust pure**
(entrées pré-calculées → sortie), accompagnée de ses tests unitaires. Le `mod.rs` du
module pré-calcule les booléens/numériques d'entrée (minuteries, fraîcheur, seuils de
config) puis appelle la fonction.

> **Migration 2026-06 — fin de `rust-rule-engine`/`.grl`.** Les décisions étaient
> auparavant exprimées en fichiers `.grl` évalués par le crate `rust-rule-engine`,
> avec un mécanisme de hot-reload sur disque. Ce moteur a été **entièrement retiré** :
> son modificateur `no-loop` renvoyait des **résultats faux** (7/16 combinaisons sur
> `deye_command`) quand plusieurs règles coexistaient. Les décisions sont désormais du
> Rust pur (zéro dépendance, vérifié au compilateur, testé exhaustivement). Changer une
> règle nécessite une recompilation (cf. §13.2) — comme tout changement de code.

### 4.1 INVERTER — publication VEBus (aucune décision)

**Fichier** : `logic/inverter/mod.rs` (pas de `rules.rs` — aucune logique de décision)

> ℹ️ Module listé ici pour continuité historique. Il ne porte **aucune décision** :
> c'est un pur publieur de mesures VEBus. (L'ancien « rule engine INVERTER » documenté
> comme dead code a été supprimé avec le reste de `rust-rule-engine`.)

**Rôle effectif** : Lire et publier les mesures VEBus vers MQTT.

**Topics en entrée** : `N/{pid}/vebus/{vb}/*` (voltage DC/AC, courant, puissance, fréquence, état, IgnoreAcIn1)

**Publication MQTT retained** (`santuario/inverter/venus`) :
```json
{
  "Voltage":     "<dc_voltage_v>",
  "Current":     "<dc_current_a>",
  "Power":       "<dc_power_w>",
  "AcVoltage":   "<ac_out_voltage_v>",
  "AcCurrent":   "<ac_out_current_a>",
  "AcPower":     "<ac_out_power_w>",
  "AcFrequency": "<ac_frequency_hz>",
  "State":       "on",
  "Mode":        "inverter",
  "IgnoreAcIn":  "<ac_ignore>",
  "VebusState":  "<vebus_state>"
}
```

Champs `State` et `Mode` sont **hardcodés** (`"on"` / `"inverter"`).

**Événement live WebSocket** : stream `"inverter"`.

---

### 4.2 CHARGE_CURRENT

**Fichier** : `logic/charge_current.rs`

**Rôle** : Ajuster le courant de charge VEBus selon l'état réseau et l'excédent PV.

**Topics en entrée** :
- `N/{pid}/vebus/{vb}/Ac/State/IgnoreAcIn1` → `ac_ignore`
- `N/{pid}/system/0/Ac/PvOnOutput/L1/Power` → `ac_pv_on_output_w` (PV AC disponible en sortie onduleur, distinct de la puissance DC des MPPT)
- `N/{pid}/system/0/Ac/ConsumptionOnOutput/L1/Power` → `house_power_w`

**Logique de décision** (`rules.rs::evaluate`, fonction pure) :

```rust
// pv_excess = (pv_w - cons_w) > pv_excess_threshold_w   (pré-calculé dans mod.rs)
fn evaluate(offgrid: bool, pv_excess: bool) -> &str {
    if offgrid          { "offgrid" }        // ac_ignore == 1
    else if pv_excess   { "grid_pv_excess" } // réseau + excédent PV
    else                { "grid_no_excess" } // réseau, pas d'excédent
}
```

**Arbre de décision** :
```
ac_ignore == 1 ?
├─ OUI → offgrid (70A, assist=1)
└─ NON → (pv_w - cons_w) > 50W ?
         ├─ OUI → grid_pv_excess (4A, assist=0, feed_in=0)
         └─ NON → grid_no_excess (0A, assist=0, feed_in=0)
```

**Sorties MQTT transient** :
- `W/{pid}/vebus/{vb}/Dc/0/MaxChargeCurrent` → charge_a (70A / 4A / 0A selon mode)
- `W/{pid}/vebus/{vb}/Settings/PowerAssistEnabled` → 1 (offgrid) ou 0
- `W/{pid}/settings/0/Settings/CGwacs/MaxFeedInPower` → 0 (si réseau)

| Mode | Condition | charge_a | power_assist |
|------|-----------|----------|--------------|
| offgrid | ac_ignore==1 | 70A (déf) | 1 |
| grid_pv_excess | réseau + excédent | 4A (déf) | 0 |
| grid_no_excess | réseau + pas excédent | 0A (déf) | 0 |

**Config** : `[energy_manager.charge_current]` — `offgrid_max_a`, `grid_pv_excess_a`, `grid_no_excess_a`, `pv_excess_threshold_w=50W`

---

### 4.3 DEYE_COMMAND

> ⚠️ **2026-06 — décision STATELESS en Rust pur (plus de machine d'états latchable, plus de `.grl`).**
> L'ancienne implémentation (`rust-rule-engine` + machine à 5 états `On→PendingCut→Lockout→Off→PendingRestore→On`)
> pouvait **rester coincée en `Lockout`** (relais figé OFF des heures, même fréquence redescendue et MPPT en Bulk),
> car la sortie du `Lockout` dépendait d'un timer évalué dans la boucle. Le problème n'était pas tant le moteur
> que l'**état latchable** porté entre les évaluations. La décision est désormais une **fonction Rust pure**
> (`rules::decide`, cohérente avec les autres modules) **sans état latchable** : un simple **mapping** de flags
> pré-calculés en Rust vers l'état du relais, ré-évalué chaque seconde :
>
> ```
> couper (OFF)    si  freq >= freq_high_hz  OU  mppt_full
> restaurer (ON)  si  freq <  freq_high_hz  ET  !mppt_full
>   • coupe immédiate si freq >= freq_hard_hz (51,3)
>   • sinon coupe après cut_delay_secs (3 s) de condition « cut » soutenue
>   • restaure après reenable_delay_secs (45 s) de condition « clair » soutenue
> ```
>
> `rules::decide` ne porte **aucun état** : on lui passe `relay_on` + les flags `hard_cut`/`cut_debounced`/`restore_debounced`
> (les minuteries de débounce sont tenues en Rust, comme `water_heater` tient son chrono `temp_max` en Rust),
> elle renvoie `desired_on`. Le relais SUIT cette décision → tant que le ticker 1 Hz tourne, il **converge toujours**
> → impossible de rester coincé. Plus de `lockout_secs`/`mppt_cut_delay_secs` ; gardes de fraîcheur conservées.

**Fichiers** : `logic/deye_command/mod.rs` (boucle + minuteries de débounce) + `rules.rs` (`decide`, fonction pure + table de vérité exhaustive)

**Rôle** : Couper/restaurer les onduleurs DEYE via un Shelly Pro 2PM (**un canal par DEYE**). Le but est de **pré-empter l'auto-coupure des DEYE à 51,5 Hz** (qui provoque des micro-coupures sur AC Out) par une déconnexion relais propre et déterministe, dès 51,0 Hz.

> **Décision : Fréquence AC + état des MPPT, UNIQUEMENT.** Aucune autre variable
> n'intervient : ni réseau (`grid_connected`/`ac_ignore`/`ac_connected`), ni SmartShunt
> (SOC/irradiance/courant). La décision se résume à deux signaux :
> 1. la **fréquence AC-Out** (seuil unique 51,0 Hz, immédiat à 51,3) ;
> 2. l'**état des MPPT** : « batterie pleine » dès qu'**un** des MPPT suivis (`mppt_instances`,
>    6 chargeurs) ayant publié récemment passe en `4`=Absorption, `5`=Float ou `6`=Storage
>    (`mppt_full_states`).

> 📘 **Contexte — curtailment PV : AC-couplé vs DC-couplé**
> L'installation a deux sources PV avec deux mécanismes de bridage **distincts** :
> - **DC-couplé** (MPPT Victron sur Lynx, inst. 273, 288–292) : bridage **continu et progressif** par la régulation de charge du MPPT (Bulk → Absorption → Float). Batterie pleine ⇒ le MPPT tient sa tension de consigne en **sortant du point de puissance maximale (MPP)** → courant réduit, **sans à-coup**. DVCC est activé (BMS agrégé, `docs/PLAN-dvcc-bms-agrege.md`) : cette consigne est la CVL de 55,2 V envoyée par le GX, et le courant total est plafonné à la CCL des packs.
> - **AC-couplé** (micro-onduleurs DEYE sur AC Out) : onduleurs réseau **non pilotables en courant**. Seul levier = le **décalage de fréquence** de l'onduleur qui forme leur réseau, l'**Inverter RS** (réseau AC-2) (≈ 50,2 → 51,5 Hz), avec un **trip dur et brutal à 51,5 Hz** → micro-coupures. D'où ce module + le relais Shelly.
>
> Conséquence : le Victron a un levier **fin et continu** sur le DC-couplé (courant), mais seulement un levier **grossier et discret** sur l'AC-couplé (fréquence).
>
> **Signal « batterie pleine », indépendant de DVCC** : l'état des MPPT
> `N/{pid}/solarcharger/{instance}/State` est publié sur MQTT **indépendamment de DVCC**
> (la télémétrie ≠ le contrôle) et **déjà** stocké dans `EnergyState`
> (`mppts[instance].state`). Codes : `0`=Off, `2`=Fault, `3`=Bulk,
> `4`=Absorption, `5`=Float, `6`=Storage, `7`=Equalize, `11`=Other(Hub-1),
> `252`=External control. **`Absorption`/`Float`/`Storage` (4/5/6) ⇒ batterie pleine**
> (MPPT en régulation de tension) → coupe/maintien coupé ; **`Bulk` (3) ⇒ la batterie
> accepte encore de la charge** → autorise la restauration.
> Voir [./integration-materiel.md] pour le détail matériel.

**Topics en entrée** :
- `N/{pid}/vebus/{vb}/Ac/Out/L1/F` → fréquence AC (Hz) — **autorité de coupure**. Le ticker (1 Hz) lit la valeur partagée `ac_frequency_hz` (maintenue par le module `inverter`, **identique au widget**) : la décision ne peut donc jamais diverger de l'affichage. (Abonnement freq propre à la boucle deye supprimé — un seul lecteur, l'inverter.)
- État des MPPT (`mppts[instance].state` dans `EnergyState`, alimentés par `solar_power`, pour chaque instance de `mppt_instances`) — second et **seul autre** signal de décision
- `N/{pid}/vebus/{vb}/Ac/ActiveIn/Connected` → `ac_connected` — **purement informatif** (ligne « Réseau » du widget), **n'intervient plus** dans la décision
- `Ac/State/IgnoreAcIn1` → `ac_ignore` — **purement informatif** (idem)

> ℹ️ **Réseau retiré de la décision** : la fonction `is_grid_connected(ac_ignore, ac_connected)`
> est conservée **uniquement pour l'affichage** (widget monitor → ligne « Réseau (info) »).
> Elle ne supprime plus aucune coupure et ne force plus aucune reconnexion. Conséquence
> assumée : si un MPPT atteint un palier plein **alors que le réseau EDF est présent**, les
> DEYE sont quand même coupés.

**Conception** : fonction Rust pure (cohérent avec les autres modules) et **stateless**. Le Rust pré-calcule les flags, `rules::decide` les mappe vers `desired_on`, ré-évalué **chaque seconde**. **Aucun état latchable** → le relais SUIT en continu la décision dérivée des deux entrées :

```
couper (OFF)    si  freq ≥ freq_high_hz (51,0)  OU  mppt_full
restaurer (ON)  si  freq < freq_high_hz (51,0)  ET  !mppt_full
   • coupure immédiate si freq ≥ freq_hard_hz (51,3)
   • sinon coupe après cut_delay_secs (3 s) de condition « cut » soutenue
   • restaure après reenable_delay_secs (45 s) de condition « clair » soutenue
```

**Arguments de `rules::decide(relay_on, hard_cut, cut_debounced, restore_debounced) -> bool`** (pré-calculés par `DeyeController::flags()` en Rust, qui tient les minuteries de débounce — exactement comme les autres modules pré-calculent leurs booléens) :

| Argument | Sens |
|---|---|
| `relay_on` | état courant du relais |
| `hard_cut` | `freq ≥ freq_hard_hz` (51,3) → coupe immédiate |
| `cut_debounced` | condition « cut » (freq ≥ 51,0 OU mppt_full) tenue ≥ `cut_delay_secs` |
| `restore_debounced` | condition « clair » (freq < 51,0 ET !mppt_full) tenue ≥ `reenable_delay_secs` |
| *retour* `bool` | état du relais à appliquer (`true` = ON) |

Mapping pur : `if relay_on { !(hard_cut || cut_debounced) } else { restore_debounced }`. Soit : un relais ON coupe sur `hard_cut` OU `cut_debounced` ; un relais OFF restaure sur `restore_debounced` ; sinon inchangé. Garde de non-régression : table de vérité exhaustive sur les **16 combinaisons** (`rules.rs::matches_truth_table_on_all_combos`).

- **`freq`** : autorité de coupure (mesure Victron), lue sur l'appareil qui forme le réseau des DEYE, choisi par `freq_source` : `"inverter_rs"` (défaut) → `rs_ac_frequency_hz`, recopiée par le module `inverter_rs` depuis `N/{pid}/inverter/{inverter_rs_instance}/Ac/Out/L1/F` (réseau AC-2) ; `"vebus"` → `ac_frequency_hz` du module `inverter` (MultiPlus, réseau AC-1). Même valeur que le widget, avec garde de fraîcheur (cf. ci-dessous).
- **`mppt_full`** : au moins un MPPT suivi **et frais** (State reçu depuis ≤ `input_max_age_secs`) dans `mppt_full_states` — l'état d'un chargeur muet est ignoré, un Float figé ne peut pas maintenir le relais coupé (défaut `[4,5,6]` = Absorption/Float/Storage), désactivable via `mppt_cut_enabled`. **Bulk (3) ⇒ pas plein ⇒ restauration autorisée.** But : couper les DEYE dès le palier d'absorption pour finir la charge sur le seul MPPT (DC-couplé), avant toute montée en fréquence.
- **Anti-rebattement** : purement temporel via les deux débounces. `reenable_delay_secs` (45 s de clair continu) garantit qu'un relais coupé ne rebascule pas en rafale ; `cut_delay_secs` (3 s) filtre les pics brefs (la coupure dure ≥ 51,3 reste immédiate).

> **Pourquoi cette réécriture (2026-06)** — l'ancienne implémentation (moteur `rust-rule-engine` +
> machine à 5 états `On→PendingCut→Lockout→Off→PendingRestore`) pouvait **rester coincée en `Lockout`** :
> la sortie du Lockout dépendait d'un timer évalué dans la boucle, donc si la boucle cessait de
> progresser, le relais restait **figé OFF** (incident terrain : 4 h coincé alors que freq=50,08 Hz et
> les 2 MPPT en Bulk). La nouvelle logique n'a **aucun état qui se latch** : tant que le ticker 1 Hz
> tourne, le relais **converge toujours** → impossible de rester coincé. Test de non-régression :
> `never_stuck_off_when_conditions_allow_restore` (5 min de conditions claires → restaure forcément).

**Driver unique = ticker 1 Hz.** À chaque tick : `read_inputs()` (freq + MPPT depuis l'état partagé, avec fraîcheur) → `DeyeController::flags()` (met à jour les minuteries, pré-calcule les booléens) → `rules::decide()` → si l'état du relais change, commande Shelly + persistance ; les champs d'observabilité (`deye_on`, `deye_state` = `"On"`/`"Off"`, `deye_restore_blocked`, `deye_mppt_full`, `freq_stale`, `deye_freq_hz`, `deye_freq_source`, `mppt_stale`) sont rafraîchis **à chaque tick**. L'abonnement MQTT n'est conservé que pour `ac_connected` (info widget « Réseau »).

**Gardes de fraîcheur (anti-blocage sur télémétrie figée)** : `read_inputs` n'utilise jamais une entrée périmée. Chaque source est horodatée (`rs_ac_frequency_last_ts` par `inverter_rs`, `ac_frequency_last_ts` par `inverter`, `mppt_*.state_last_ts` par `solar_power`). Une fréquence RS stable n'est republiée qu'au keepalive (toutes les 30 s), ce qui suffit ; une valeur `null` (RS absent) efface l'horodatage → fréquence périmée. Au-delà de `input_max_age_secs` (90 s, 3× le keepalive Venus 30 s, topic muet) :
- **MPPT périmé** → traité **NON plein** → ne bloque pas la restauration ;
- **fréquence périmée** → traitée **nominale (50 Hz)** → restauration permise, aucune coupure fréquence ; le filet est l'**auto-trip matériel DEYE à 51,5 Hz**.

Les drapeaux `freq_stale`/`mppt_stale` sont exposés (`/api/rules-status`) et signalés en rouge dans le widget « Gestion Relais DEYE ».

**Commande Shelly MQTT transient** (envoyée sur **chaque** canal) :
```
Topic   : {shelly_id}/rpc  (ex: shellypro2pm-ec62608840a4/rpc)
Payload (pour chaque canal de shelly_deye_channels) :
{
  "id": 1,
  "src": "energy-manager",
  "method": "Switch.Set",
  "params": { "id": <channel>, "on": true|false }
}
```

**Re-synchronisation idempotente** : toutes les `relay_resync_secs` (60 s), l'état logique courant est ré-émis sur tous les canaux → le relais physique reconverge après un message MQTT manqué ou un reboot du Shelly. La première émission a lieu au démarrage (affirme l'état restauré). Log en `DEBUG` ; seules les transitions réelles sont en `INFO`.

**Arrêt demandé** : une voie arrêtée depuis l'application de la maison, home-rules ou la page Tasmota
de daly-bms-server le reste jusqu'à ce qu'on la remette en marche. daly-bms-server publie la demande,
retenue, sur `santuario/shelly/<id>/ch<voie>/demande` = `{shelly_id, voie, on}` ; `energy-manager` n'arme
que les voies que la règle autorise **et** que personne n'a arrêtées. « Marche » rend la main à la règle : sa
coupure de sécurité reste prioritaire, la voie se fermera avec les autres. `arrets` (voies arrêtées)
figure dans l'état publié du relais et dans `/api/rules-status`.

**Persistance de l'état DEYE** : L'état du relais (On/Off) est persisté en MQTT retained sur `santuario/persist/deye_state`. Au redémarrage, le service attend 3 secondes avant d'activer la logique DEYE pour laisser le broker MQTT livrer le message retained.

États persistés (le relais n'a plus que deux états) :
- `"On"` — DEYE alimentés (relais fermé)
- `"Off"` — DEYE coupés (relais ouvert)

**Config** (`[energy_manager.deye]`) : `freq_source="inverter_rs"` (source de la fréquence ; `"vebus"` = MultiPlus), `freq_high_hz=51.0` (seuil unique coupe/restaure), `freq_hard_hz=51.3` (coupe immédiate), `cut_delay_secs=3`, `reenable_delay_secs=45` (= anti-rebattement restauration), `relay_resync_secs=60`, `mppt_cut_enabled=true`, `mppt_full_states=[4,5,6]`, `input_max_age_secs=90` (garde de fraîcheur freq + MPPT). *(Retirés : `lockout_secs` et `mppt_cut_delay_secs` — l'anti-rebattement est désormais `cut_delay_secs`/`reenable_delay_secs` ; ainsi que `freq_low_hz`, `restore_soc_pct`, `restore_irradiance_wm2`, `corroboration_max_age_secs`, `mppt_charging_states`.)*
Canaux : `[energy_manager.victron] shelly_deye_channels = [0, 1]` (un canal par DEYE ; fallback mono-canal `shelly_deye_channel` si la liste est vide).

**Réglages de la coupure** (`reglages_pilote`, rechargeable à chaud ; en service :
`automatismes`, programme `deye-reglages-programme` actif) : les cinq réglages
réglés par les curseurs du programme `deye-reglages-programme` (`freq_high_hz`,
`freq_hard_hz`, `cut_delay_secs`, `reenable_delay_secs`, `mppt_cut_enabled`) :
- `energy-manager` (défaut) : ceux du fichier de configuration ;
- `automatismes` : ceux que le programme publie (bloc `Publication`, retenu, seulement quand
  ils changent) sur `santuario/em/deye/reglages` = `{freq_high_hz, freq_hard_hz,
  cut_delay_secs, reenable_delay_secs, mppt_cut_enabled}` ; ceux du fichier tant qu'aucun
  n'est reçu. Appliqués à la décision suivante (≤ 1 s). La décision, ses minuteries, les
  gardes de fraîcheur et la commande du Shelly restent dans energy-manager ; `freq_source`,
  `mppt_full_states`, `relay_resync_secs` et `input_max_age_secs` restent ceux du fichier ;
  le filet matériel des DEYE (auto-coupure à 51,5 Hz) reste en place.
- Document strict : un objet avec exactement ces cinq valeurs, `freq_high_hz` entre 50,2 et
  51,4 Hz, `freq_hard_hz` entre 50,2 et 51,45 Hz et ≥ `freq_high_hz`, `cut_delay_secs` entier
  de 0 à 60 s, `reenable_delay_secs` entier de 10 à 3600 s, `mppt_cut_enabled` booléen. Les
  mêmes bornes valident le fichier au démarrage et au rechargement. Document refusé :
  réglages en service inchangés, refus journalisé (`DEYE: réglages de home-rules refusés
  (raison)`) et donné dans `deye.reglages.refus`. Document vide (retenu effacé) : réglages du
  fichier.
- Le récepteur est créé avant la connexion MQTT : le document retenu n'est jamais manqué au
  démarrage. Chaque changement des réglages en service est journalisé (`DEYE: réglages en
  service (source) : …`).
- État de la règle publié, retenu, à chaque changement (sans horodatage) sur
  `santuario/em/deye/regle` = `{relais ("On"/"Off", voulu), frequence_haute, coupure_immediate,
  mppt_plein, freq_perimee, mppt_perime, source_freq, reglages: {les cinq réglages en service,
  source}}` ; lu par home-rules (objet `deye:relais`) pour comparer avec les curseurs.
- Rechargement : `curl -s -X POST http://127.0.0.1:8081/api/v1/em/rules/reload -d
  '{"name":"deye"}'` relit `reglages_pilote` et les cinq réglages ; les autres clés de
  `[energy_manager.deye]` exigent un redémarrage (`restart_required`).

---

### 4.4 WATER_HEATER

**Fichiers** : `logic/water_heater/mod.rs` (tâches, mesure batterie, envoi LG) +
`logic/water_heater/rules.rs` (décision, fonctions pures testées).

**Rôle** : Piloter la PAC LG ThinQ (modes `HEAT_PUMP` / `TURBO` / `VACATION`) avec le seul
surplus solaire — **aucune énergie batterie pour le chauffe-eau**.

**Tâches Tokio** : keepalive Venus (25 s) ; échantillonnage batterie SmartShunt (10 s) ;
control task = cycle de décision (5 min) + coupure rapide (30 s).

**Entrées de la décision** :
- `grid_connected` ← `ac_ignore == 0` (réseau connecté)
- `soc_low` ← `soc_pct < soc_min_pct` (90 %)
- `irradiance_low` ← `irradiance_wm2 < irradiance_min_wm2` (200 W/m²) : solaire **disponible**
  insuffisant ; irradiance pas encore reçue → considérée faible
- `temp_max_reached` ← cuve ≥ `temp_max_c` (60 °C) tenue `temp_max_hold_secs` (10 min)
- `battery_full` ← `turbo_wanted` : SOC > `turbo_soc_enter_pct` (95 %), ou déjà en TURBO et
  SOC ≥ `turbo_soc_exit_pct` (92 %) — hystérésis sur le mode LG relu
- `battery_discharging` ← décharge **imputable au chauffe-eau** (`rules::discharge_counts`) :
  puissance SmartShunt moyenne < −`discharge_block_w` (50 W), **hors production bridée** et
  **hors tolérance de démarrage** (voir plus bas). Échantillon toutes les 10 s, mesure fraîche
  ≤ 30 s ; moyenne du **cycle** (5 min) pour la décision, de la **dernière minute** pour la
  coupure rapide ; jamais de décision sur une mesure instantanée. La puissance MPPT n'est pas
  utilisable pour ce critère : batterie pleine, elle est bridée à la consommation.
- `current` ← mode LG relu avant la décision
- `ceiling` ← verrou actif après une descente pour décharge (voir plus bas)

**Décision du cycle** (`rules::evaluate`, toutes les 5 min) :
```
1. réseau connecté, SOC < 90 %, irradiance < 200 W/m² ou cuve à 60 °C tenue 10 min
                                              → VACATION (cible 45 °C)
2. décharge imputable (moyenne du cycle < −50 W) → un cran sous le mode actuel :
       TURBO → HEAT_PUMP,  HEAT_PUMP → VACATION,  VACATION reste VACATION
3. batterie pleine (SOC > 95 %, maintien ≥ 92 % une fois en TURBO)
                                              → TURBO (cible 60 °C)
4. sinon                                      → HEAT_PUMP (cible 60 °C)
puis plafonné par le verrou de décharge s'il est actif.
```
TURBO ne fait que remplacer HEAT_PUMP : jamais sur réseau, la nuit, cuve chaude, décharge
imputable ni sous verrou. En VACATION, une décharge imputable (consommation de la maison non
couverte par le solaire) empêche le démarrage. Un passage manuel (app LG) est conservé tant que
la règle le permet ; sinon le cycle suivant le corrige (la coupure rapide s'applique aussi à un
TURBO/HEAT_PUMP manuel).

**Production bridée batterie pleine** (`rules::production_curtailed`) : au moins un MPPT suivi
en absorption/float/storage (`State` 4/5/6) ou en « External control » (`State` 252) avec
`MppOperationMode` = 1 (limité en tension), mesures fraîches (≤ 120 s), et SOC ≥
`full_battery_soc_pct` (98 %). Sous DVCC + BMS (NetworkMode 13), les MPPT en charge restent
en 252 quelle que soit l'étape (bulk/absorption/float) : seul `MppOperationMode` distingue
alors la limitation (1) du suivi MPP (2), et le filet SOC écarte une limitation en courant
batterie non pleine. Constaté le 07/12/2026 à SOC 98,3 % / 55,09 V : 3 MPPT en 252 avec
`MppOperationMode` = 1 → production bridée = vrai. Batterie pleine, les MPPT
régulent sur leur tension de charge (la CVL de 55,2 V du BMS agrégé, DVCC activé sur le
GX) et les DEYE ne produisent plus (DEYE à 0) : la batterie, au-dessus de cette tension,
fournit la consommation (−40 à −150 W en régime établi, −130 W avec la maison seule) alors que
du solaire est disponible. Cette décharge de régulation n'est pas imputée au chauffe-eau : elle
a lieu avec ou sans lui, jusqu'à ce que la batterie redescende à la tension de régulation. Le
seuil de SOC borne ce qu'elle peut céder (au plus 2 % à 98 %). Un vrai manque de soleil fait
baisser la tension sous la consigne des MPPT : ils passent en suivi MPP (`MppOperationMode`
= 2), la production n'est plus bridée et la décharge compte de nouveau.

**Tolérance de démarrage** : après un passage vers un mode qui consomme plus (VACATION →
HEAT_PUMP/TURBO, HEAT_PUMP → TURBO), la décharge ne déclenche pas de descente pendant
`start_grace_secs` (300 s : ~60 s de démarrage du LG, puis 1 à 4 min pour que la tension
redescende au point de régulation et que les MPPT remontent ; 10 à 25 Wh mesurés batterie
pleine), **sauf** si la batterie a fourni plus de `start_grace_max_wh` (40 Wh) depuis le
démarrage : un cran de moins immédiatement. Toute descente referme la tolérance.

**Coupure rapide** (`rules::fast_cut`, toutes les 30 s) : chauffe-eau en TURBO ou HEAT_PUMP
→ **un cran de moins, immédiatement** (TURBO → HEAT_PUMP, HEAT_PUMP → VACATION), sans attendre
la fin du cycle ni `mode_change_min_secs`, si :
- pendant la tolérance de démarrage : budget `start_grace_max_wh` dépassé ;
- sinon : moyenne batterie de la **dernière minute** < −`discharge_block_w`, production non
  bridée.

Le TURBO coupé laisse la HEAT_PUMP chauffer avec le solaire disponible ; si elle fait elle
aussi décharger, une seconde coupure la passe en VACATION (au plus tôt 80 s après la
première : 20 s d'attente + 1 min de mesure). Minute incomplète ou mesure périmée → pas de
coupure. Échec d'envoi → nouvel essai après 120 s.

**Verrou après une descente pour décharge** (`discharge_lockout_secs`, 1800 s), posé par la
coupure rapide comme par le cycle :

| Descente | Interdit pendant 30 min |
|---|---|
| TURBO → HEAT_PUMP | TURBO |
| HEAT_PUMP → VACATION | HEAT_PUMP et TURBO |

Il évite les cycles courts du compresseur quand le solaire est tout juste suffisant. À
l'échéance, le cycle réessaie le mode quitté si les conditions le permettent. Le verrou est
tenu en mémoire : un redémarrage du service l'efface.

**Mesure batterie après un changement de mode** : chaque envoi de mode remet à zéro la
moyenne du cycle et la minute glissante, puis ignore les 2 échantillons suivants (20 s, le
temps que le LG applique le mode — l'arrêt de la résistance du TURBO se voit sur la batterie
en 10 à 15 s). La HEAT_PUMP est ainsi jugée sur sa seule consommation, pas sur celle du TURBO
qui la précédait. Moins de 6 échantillons frais (1 min) sur un cycle → évaluation sautée, mode
conservé (démarrage du service, changement de mode récent, mesure périmée).

**Condition « cuve à température cible »** : la température actuelle de la cuve
est lue régulièrement (poller LG ThinQ + control_task 5 min) et stockée dans
`water_heater_temp_c`. Le control_task date le premier instant où elle atteint
`temp_max_c` (défaut **60 °C**) via `water_heater_temp_max_since`. Si elle reste
≥ ce seuil pendant ≥ `temp_max_hold_secs` (défaut **600 s = 10 min**), le fait
`temp_max_reached` passe à `true` → la PAC bascule en `VACATION` (inutile de
continuer à chauffer). Le suivi est réarmé dès que la température redescend.

**Limites** :
- Une chauffe déclenchée par le LG lui-même (programme horaire, anti-légionellose) alors qu'il
  reste en VACATION n'est pas visible dans le mode et n'est pas coupée.
- Tant que le solaire ne couvre pas le TURBO, celui-ci est réessayé à chaque fin de verrou
  (environ toutes les 35 min) : chaque essai peut coûter jusqu'au budget de démarrage
  (`start_grace_max_wh`, 40 Wh) avant la descente vers HEAT_PUMP.
- Production bridée : la batterie peut céder jusqu'à (100 − `full_battery_soc_pct`) % de sa
  capacité avant que la décharge compte de nouveau.

**Chauffe garantie** (`water_heater/garantie.rs`) : de l'eau chaude au moins tous les
`garantie_jours` jours (2), même quand la batterie ne se remplit pas.
- Une « vraie chauffe » est un jour où le LG a pris au moins 2 kWh (prise Tongou), ou une chauffe
  garantie menée à son terme. Le soleil seul peut donc suffire : la garantie ne joue pas.
- Sinon, LG en veille et règle qui le laisse en veille, une chauffe HEAT_PUMP à
  `garantie_consigne_c` (45 °C) démarre entre `garantie_debut_h` (12 h) et `garantie_fin_h` (16 h).
  Elle attend si le réseau est connecté, si le SOC est sous `garantie_soc_min_pct` + `garantie_batterie_pct`
  (55 %), si la cuve est déjà à la consigne ou si le verrou de décharge est posé.
- Pendant qu'elle dure, la coupure rapide et la descente pour décharge ne s'appliquent pas. Elle
  s'arrête, vérifiée toutes les 30 s : cuve à la consigne, LG arrêté de lui-même (sous 300 W pendant 10 min), part de
  batterie prise (`garantie_batterie_pct` = 5 % de `batterie_capacite_kwh`, soit 3,3 kWh ; seule la part
  du LG est comptée, toute la décharge si la prise du LG est muette), SOC sous `garantie_soc_min_pct`
  (50 %), réseau connecté, ou 5 h. Sans chauffe du LG après 30 min, ou LG remis en veille à la
  main : reportée au lendemain. Une seule par jour.
- **45 °C au plus sous 90 % de batterie.** Le LG continue parfois au-delà de sa consigne, et ne transmet la
  température de la cuve que de loin en loin (deux fois par jour, ou à un changement). Entre deux lectures
  elle est estimée par l'énergie qu'il prend : `garantie_degres_par_kwh` (7 °C par kWh, mesuré sur 270 L).
  La chauffe s'arrête sur la première des deux ; `cuve_estimee_c` dans l'état. Au-dessus de `soc_min_pct`
  (90 %), la règle solaire monte jusqu'à `temp_max_c` (60 °C).
- Prise du LG coupée à la main pendant une chauffe : elle se clôt, et le LG est remis en veille à son retour.
- Suivi retenu sur `santuario/persist/chauffe_eau`, repris au démarrage (rien ne démarre avant) : une
  chauffe en cours continue avec son compte d'énergie.
- État : `/api/rules-status` → `water_heater.rule.garantie` (`etat` = `prevue`, `attend`, `en_cours` ou
  `desactivee`, `prochaine`, `attente`, `en_cours`, dernier `bilan`), phrase `garantie` de
  `santuario/em/water_heater/regle`, ligne « Chauffe garantie » de la carte Eau chaude.
- `garantie_jours = 0` la désactive.

**Mode manuel** (`water_heater/manuel.rs`) : un mode choisi pour une durée, devant toute la logique
(seuils, soleil, plan, décision de home-rules, chauffe garantie, coupure pour décharge, délai entre deux bascules).
- Demandé par `POST /api/v1/em/water_heater/manuel` : `{"mode": "TURBO", "duree_min": 120, "par": "…"}`
  (`TURBO`, `HEAT_PUMP` ou `VACATION` ; 5 min à 24 h), `{"mode": "AUTO"}` pour finir avant l'heure. Deux
  usages : boutons « Lancer » et « Revenir à la logique » de `chauffe-eau-programme` (Logic-Mesh), partie
  « Mode manuel » de la fiche Eau chaude de l'application.
- Appliqué aussitôt. `VACATION` tient le LG à l'arrêt, chauffe garantie comprise ; une chauffe garantie en
  cours est interrompue et reportée au lendemain.
- Finit à l'heure prévue, à la demande, ou, s'il chauffe, quand le SOC passe sous `garantie_soc_min_pct`
  (50 %), ou quand la cuve atteint `garantie_consigne_c` (45 °C) avec un SOC sous `soc_min_pct` (90 %) :
  LG remis en veille. La logique décide de nouveau tout de suite après.
- Mode changé sur le LG pendant ce temps : le mode manuel est renvoyé au cycle suivant.
- Retenu sur `santuario/persist/chauffe_eau_manuel`, repris au démarrage ; `water_heater.rule.manuel` de
  `/api/rules-status` ; phrase `manuel` de `santuario/em/water_heater/regle` (« aucun » sinon).

**Flux du cycle** (toutes les 5 min) :
1. `lg.get_state()` → mode actuel, température, consigne ; contrôle de la consigne (voir
   « Consigne : relecture et renvoi »)
2. Suivi « cuve à température cible »
3. Moyenne batterie du cycle — moins de 6 échantillons → cycle sauté
4. Données MQTT (ac_ignore, soc) — cycle sauté si absentes
5. `rules::turbo_wanted(...)` puis `rules::evaluate(...)` → cible + raison (publiées dans
   `/api/rules-status`)
6. Si cible ≠ mode actuel **et** `mode_change_min_secs` (900 s) écoulé depuis le dernier
   changement : `lg.set_mode(cible)` (synchrone), remise à zéro de la mesure batterie, puis
   consigne après `temp_set_delay_secs` (15 s) dans une tâche Tokio séparée **non bloquante**,
   relue 30 s plus tard
7. Démarrage (mode qui consomme plus) → tolérance de démarrage ; descente pour décharge →
   verrou

> Le délai de 15 min entre deux changements ne s'applique qu'au cycle ; la coupure rapide
> passe outre (un changement par la coupure rapide relance aussi ce délai).

**Consigne : relecture et renvoi.** Une réponse « OK » du cloud ThinQ ne garantit pas que le
LG applique la consigne : un autre client ThinQ (intégration Home Assistant) peut la ramener
à sa propre valeur en ~12 s. La règle ne considère donc que la consigne **relue** :
- 30 s après chaque envoi, relecture du LG ; écart → avertissement dans le journal ;
- à chaque cycle de 5 min (au moins 60 s après un envoi de mode), LG dans le mode demandé et
  consigne relue ≠ demandée (à 0,5 °C près) → renvoi, au plus 3 fois
  (`rules::target_check`) ; ensuite une seule erreur dans le journal et plus de renvoi
  jusqu'au prochain envoi ;
- l'état partagé, Venus et `wh_target_temp_c` portent toujours la consigne relue ;
  `wh_target_requested_c` porte la consigne demandée.

**Sorties** :
- API LG ThinQ POST `/control` (mode + temp)
- MQTT retained `santuario/heatpump/1/venus` (keepalive toutes les 25 s)
- Métriques redb via metrics-store (toutes les 5 min)
- WebSocket live `"water_heater_venus"`
- `/api/rules-status` → `water_heater.rule` : cible et raison de la dernière décision,
  batterie (moyenne du cycle, moyenne de la dernière minute rafraîchie toutes les 30 s), verrou
  (mode maximal + échéance), production bridée, tolérance de démarrage (échéance + Wh fournis
  par la batterie), consigne demandée (valeur, mode, depuis quand elle n'est pas appliquée,
  renvois), pilote et source de la cible (`pilote`, `source`, `fallback`), cible des règles
(`rule_target`, `rule_reason`) et dernière décision de home-rules reçue (`hr_decision` :
`mode`, `raison`, `automatisme`, `actif`, `ts`). La carte « Gestion Chauffe-eau » de `monitor.html` affiche cette décision
  telle quelle (elle ne recalcule pas la règle) ; « Temp. cible » est la consigne relue,
  en orange avec un avertissement si elle diffère de la consigne demandée.

**Pilote du chauffe-eau** (`pilote`, rechargeable à chaud ; en service : `automatismes`,
programme `chauffe-eau-programme` actif) :
- `energy-manager` (défaut) : la cible est celle des règles ci-dessus ;
- `automatismes` : la cible est la décision de home-rules lue sur `decision_topic`
  (`santuario/home-rules/decision/lg:chauffe-eau`, retenue, publiée toutes les 60 s par le
  bloc `Decision` du programme `chauffe-eau-programme` : `{appareil, valeur, raison,
  automatisme, etat, ts, periode_s}`), appliquée seulement si `valeur` vaut exactement
  `VACATION`, `HEAT_PUMP` ou `TURBO`, si `etat` = `actif` et si elle a au plus
  `decision_max_age_secs` (180 s). Sinon **retour automatique** aux règles, signalé une fois
  dans le journal (`retour aux règles d'energy-manager (raison)`) et dans
  `water_heater.rule.fallback`. Message vide ou illisible : la décision précédente est oubliée.
- Garde-fous gardés quelle que soit la source : plafond du verrou de décharge (une décision
  au-dessus du plafond est ramenée au plafond), `mode_change_min_secs`, tolérance de
  démarrage et son budget, coupure rapide toutes les 30 s, lecture LG avant décision,
  évaluation sautée sans données SmartShunt / SOC / `ac_ignore`. Les règles sont toujours
  évaluées (`rule_target`, `rule_reason`) pour comparaison.
- État de la règle publié pour home-rules, retenu, à chaque changement seulement (aucun
  horodatage dans le message) : `santuario/em/water_heater/regle` = `{pilote, source, mode,
  raison, regle_mode, regle_raison, plafond, retour, seuils, garantie}`, modes en 0 VACATION, 1 HEAT_PUMP,
  2 TURBO ; `mode`/`raison` = cible appliquée depuis `source`, `regle_mode`/`regle_raison` =
  cible des règles (verrou compris), `plafond` = mode maximal du verrou (null sans verrou),
  `retour` = raison du retour aux règles (null sinon), `seuils` = seuils de la règle en service
  et leur `source` (voir ci-dessous). home-rules (objet `lg:chauffe-eau`, clé `regle`) y compare
  sa table : écart = mode voulu, plafonné par le verrou, différent de `regle_mode` ; voyant
  « seuils d'energy-manager identiques » = curseurs du programme égaux à `seuils`.

**Seuils de la règle** (`seuils_pilote`, rechargeable à chaud ; en service : `automatismes`,
programme `chauffe-eau-programme` actif) : les cinq seuils réglés par
les curseurs du programme `chauffe-eau-programme` (`soc_min_pct`, `irradiance_min_wm2`,
`temp_max_c`, `turbo_soc_enter_pct`, `turbo_soc_exit_pct`) et les quatre réglages de la chauffe
garantie (`garantie_jours`, `garantie_consigne_c`, `garantie_batterie_pct`, `garantie_soc_min_pct`) :
- `energy-manager` (défaut) : ceux du fichier de configuration ;
- `automatismes` : ceux que le programme publie (bloc `Publication`, retenu, seulement quand
  ils changent) sur `santuario/em/water_heater/seuils` = `{soc_min_pct, irradiance_min_wm2,
  temp_max_c, turbo_soc_enter_pct, turbo_soc_exit_pct}`, plus les quatre `garantie_*`
  (facultatifs : absents, ceux du fichier) ; ceux du fichier tant qu'aucun n'est
  reçu. Ils remplacent ceux du fichier dans la configuration en service, donc partout : règle
  (y compris le retour automatique quand la décision manque), état `regle`, `/api/rules-status`,
  ancrage « cuve à température cible » du poller LG. Les autres réglages restent ceux du
  fichier.
- Document strict : un objet avec les cinq premiers nombres et aucune clé inconnue, SOC et TURBO
  entre 0 et 100 %, irradiance entre 0 et 1500 W/m², cuve entre 30 et 80 °C, `turbo_soc_exit_pct` ≤
  `turbo_soc_enter_pct` ; garantie : 0 à 30 jours, 35 à 60 °C, 0 à 20 % de batterie, plancher 20 à 100 %. Document refusé : seuils en service inchangés, refus journalisé
  (`seuils de home-rules refusés (raison)`) et donné dans `water_heater.seuils.refus`. Document
  vide (retenu effacé) : seuils du fichier.
- Le récepteur est créé avant la connexion MQTT : le document retenu n'est jamais manqué au
  démarrage. Le rechargement à chaud relit les seuils du fichier puis réapplique ceux de
  home-rules si l'interrupteur est sur `automatismes`.
- `/api/rules-status` → `water_heater.seuils` = `{pilote, source, recus, recus_ts, refus,
  fichier}` ; les seuils affichés par la carte (`soc_min_pct`…) sont ceux en service.

**Config** : `soc_min_pct=90`, `irradiance_min_wm2=200`, `mode_change_min_secs=900`, `heat_pump_target_c=60`, `vacation_target_c=45`, `temp_set_delay_secs=15`, `keepalive_secs=25`, `temp_max_c=60`, `temp_max_hold_secs=600`, `turbo_soc_enter_pct=95`, `turbo_soc_exit_pct=92`, `turbo_target_c=60`, `discharge_block_w=50`, `discharge_lockout_secs=1800`, `start_grace_secs=300`, `start_grace_max_wh=40`, `full_battery_soc_pct=98`, `pilote="energy-manager"`, `decision_topic="santuario/home-rules/decision/lg:chauffe-eau"`, `decision_max_age_secs=180`, `seuils_pilote="energy-manager"`, `garantie_jours=2`, `garantie_consigne_c=45`, `garantie_batterie_pct=5`, `garantie_soc_min_pct=50`, `garantie_debut_h=12`, `garantie_fin_h=16`, `batterie_capacite_kwh=66.56`

**Rechargement à chaud** : après modification de `/etc/daly-bms/config.toml`,
`curl -s -X POST http://127.0.0.1:8081/api/v1/em/rules/reload -d '{"name":"water_heater"}'`
relit et valide le fichier, remplace la section en mémoire et renvoie les valeurs modifiées
(`changes`). Appliqué au prochain cycle (≤ 5 min). Config invalide → HTTP 422, config en
service conservée. `keepalive_secs`, `vm_url` et `decision_topic` exigent un redémarrage
(`restart_required`). Bascule du pilote : ajouter `pilote = "automatismes"` sous
`[energy_manager.water_heater]` puis recharger ; retour : `pilote = "energy-manager"` (ou
ligne retirée) puis recharger.

---

### 4.5 SOLAR_POWER

**Fichier** : `logic/solar_power.rs`

**Rôle** : Agréger la puissance MPPT + ET112 micro-onduleurs, gérer la baseline journalière, publier vers daly-bms-server.

**Deux tâches** : `mqtt_task` (écoute MQTT + gestion baseline) + `writer_task` (POST HTTP toutes les 1 s).

**Topics en entrée** :
- Chaque MPPT de `mppt_instances` : power, yield today, max power today, state, pv voltage, dc current
  (production du jour MPPT = somme des `History/Daily/0/Yield` de tous les chargeurs suivis)
- ET112 energy forward (`N/{pid}/pvinverter/{pv}/#`)
- Consommation maison (`N/{pid}/system/0/Ac/ConsumptionOnOutput/L1/Power`)

**Logique de décision** (`rules.rs::baseline_decision`, fonction pure) :
```rust
fn baseline_decision(new_day: bool, baseline_absent: bool) -> BaselineDecision {
    BaselineDecision { reset: new_day, capture: new_day || baseline_absent }
}
// nouveau jour → reset + capture ; baseline absente (restart) → capture seul
```

**Logique baseline ET112** :
```
pvinv_yield_today_kwh = (kwh_current - baseline).max(0.0)
```

**Sorties** :
- MQTT retained `santuario/persist/pvinv_baseline` (format `"{day}:{kwh:.3}"`)
- MQTT `santuario/em/solar` (toutes les 1 s) → consommé par daly-bms-server
  (remplace l'ancien POST HTTP `/api/v1/solar/mppt-yield`, conservé en fallback
  côté serveur — la rétention par requête HTTP était le moteur de la fuite RSS
  résiduelle, cf. `docs/diagnostic-depannage.md` §17)
- WebSocket live `"solar"`

---

### 4.6 SMARTSHUNT

**Fichier** : `logic/smartshunt.rs`

**Rôle** : Monitorer la batterie, intégrer les Ah, utiliser les compteurs kWh natifs du SmartShunt.

**Topics en entrée** :
- `N/{pid}/battery/{shunt}/Dc/0/*` (voltage, current, power, soc, state)
- `N/{pid}/battery/{shunt}/History/ChargedEnergy`, `DischargedEnergy`
- Fallback : `N/{pid}/system/0/Dc/Battery/*`

> ⚠️ **Note de correction** : Le code **n'a pas de priorité explicite** entre la source primaire (shunt) et le fallback (system). Les deux sources sont acceptées — "dernier écrit gagne". La documentation originale était trompeuse en parlant de "fallback avec priorité".

**Logique de décision** (`rules.rs::baseline_decision`, fonction pure) :
```rust
// chargé et déchargé décidés indépendamment
capture_charged    = charged_new_day    || charged_baseline_absent
capture_discharged = discharged_new_day || discharged_baseline_absent
```

**Intégration Ah** (time-based, hors décision `rules.rs`) :
```
Si delta_ms ∈ [1ms, 600_000ms] :
  ah_charged    += current_a * delta_h
  ah_discharged += |current_a| * delta_h
```

**Journée** : les Ah et les kWh du jour repartent de zéro à minuit, heure locale du Pi5
(`persist::batterie::jour_local`).

**Redémarrage** : les compteurs reprennent leur valeur (§11, `santuario/persist/compteurs_batterie`).
Le temps d'arrêt est compté avec le courant lu à la reprise, 10 min au plus.

**Secours du synoptique** : si `energy-manager` ne publie pas les Ah, la page les calcule par PromQL
sur `venus_shunt_current_a` (sous-requête à la minute, depuis minuit).

**Sortie MQTT retained** : `santuario/system/venus`
**Événement live WebSocket** : stream `"battery"`

---

### 4.7 IRRADIANCE

**Fichier** : `logic/irradiance.rs`

**Rôle** : Récupérer la valeur d'irradiance du capteur RS485 PRALRAN (adresse 0x05) via daly-bms-server.

**Source** : HTTP GET `{bms_server}/api/v1/irradiance/status` (toutes les 30 s)

**Logique de décision** (`rules.rs::validate`, fonction pure) :
```rust
fn validate(raw: f64) -> bool { (0.0..=2000.0).contains(&raw) } // W/m²
```

**Comportement** :
- `irradiance_wm2` toujours mis à jour dans EnergyState (même hors plage)
- LiveEvent WebSocket `"irradiance"` émis uniquement si `valid==true`
- Réponse `connected: false` (capteur jamais lu, ou dernière mesure de plus de 120 s : capteur
  muet, bus RS485 indisponible) → `irradiance_wm2 = None` (« irradiance inconnue », un warn au
  passage). La règle chauffe-eau traite l'inconnu comme une irradiance faible (VACATION) ; le
  payload `santuario/meteo/venus` envoie alors `Irradiance: 0` (dbus-mqtt-venus attend un nombre).

> ⚠️ **Note de correction** : Le topic MQTT `santuario/irradiance/raw` est **souscrit** dans `mqtt/topics.rs` mais **aucun module ne le traite** — dead code. La source réelle est le polling HTTP vers daly-bms-server.

---

## 5. Modules sans logique de décision

### 5.1 METEO

**Fichier** : `logic/meteo.rs`

**Rôle** : Publier la météo vers Venus OS et effectuer le reset de minuit.

**Deux tâches** :
- Publish (toutes les 60 s) → MQTT `santuario/heat/1/venus` + `santuario/meteo/venus`
- Reset minuit (5 s après minuit) → sauvegarde `yield_yesterday`, efface les baselines journalières

**Contenu MQTT `santuario/meteo/venus`** : IrradianceWm2, MpptPower, TodaysYield (agrégat depuis EnergyState)

---

### 5.2 TASMOTA

**Fichier** : `logic/tasmota.rs`

**Rôle** : Surveiller le relais chauffe-eau Tasmota (Tongou).

**Topics en entrée (hardcodés)** :
- `stat/tongou_B459B8/POWER` → état ON/OFF (Tongou « LG », `victron.tasmota_waterheater_id`)
- `tele/tongou_B459B8/SENSOR` → métriques énergie

**Sorties WebSocket** :
- `"tasmota_wh"` — état du relais (on: bool)
- `"tasmota_wh_energy"` — métriques (power_w, voltage_v, current_a, today_kwh, total_kwh)

---

### 5.3 SWITCH_ATS — ⚠️ dead code (keepalive seul)

**Fichier** : `logic/switch_ats.rs`

> ⚠️ **Note de correction** : Ce module **ne lit JAMAIS** le MQTT. Il publie uniquement des valeurs par défaut (keepalive). Il n'y a **pas de suivi d'état** de l'ATS CHINT depuis ce module. La fonction `set_position()` est marquée `#[allow(dead_code)]` — jamais appelée.

**Rôle réel** : Keepalive uniquement. Toutes les 60 s, publie MQTT retained `santuario/switch/1/venus` :
```json
{"Position": 0, "State": 0}
```

Les champs `ats_position` et `ats_state` restent à leur valeur par défaut (0) dans EnergyState. Aucune source MQTT ne les met à jour.

> ⚠️ La documentation originale (DASHBOARD_EXTENSION_GUIDE.md) était totalement incorrecte sur ce module — elle présentait un "suivi ATS" inexistant.

---

### 5.4 PLATFORM

**Fichier** : `logic/platform/mod.rs`

**Rôle** : publier l'état réel des sauvegardes du Pi5, relayé sur le GX par `dbus-mqtt-venus`
(service `com.victronenergy.santuario.pi5`).

**Comportement** : toutes les 60 s (configurable via `[energy_manager.platform] publish_interval_secs`),
lit systemd en lecture seule (`systemctl show --timestamp=unix`) et publie sur
`santuario/platform/venus` (retained) :

- `Backup` : `daly-bms-backup.service` (base redb) ;
- `SdCard` : `pi5-sdcard-backup.service` (image de la carte SD) ;
- `Restore` : toujours `Status 0`, `LastRun 0` (restauration manuelle, non suivie).

`Status` : 0 = pas d'exécution depuis le démarrage du Pi5, 1 = en cours, 2 = OK, 3 = échec.
`LastRun` : fin de la dernière exécution, sinon date du fichier
`/var/lib/systemd/timers/stamp-<minuteur>` (dernier déclenchement, conservé au redémarrage),
sinon 0.

---

### 5.5 VICTRON_KEEPALIVE

**Fichier** : `logic/victron_keepalive/mod.rs`

**Rôle** : Maintenir le flux de données Venus OS actif.

Venus OS (Cerbo GX) publie les topics télémétriques `N/{portal_id}/...` en continu **tant qu'un client MQTT externe publie périodiquement sur `R/{portal_id}/keepalive`**. Sans ce signal, le GX cesse d'émettre après ~60 secondes, coupant toutes les données Venus OS reçues par energy-manager et daly-bms-server.

**Comportement** :
- Topic publié : `R/d81d13b31a8b/keepalive` (payload vide `""`, **non retained**)
- Fréquence : **30 s** (marge confortable avant le timeout de 60 s du GX)
- Démarré au lancement d'energy-manager — aucune condition préalable
- Journalisé en `DEBUG` uniquement (pas de pollution des logs en production)

**Configuration** : le `portal_id` est l'identifiant GX Victron visible dans VRM :
```toml
[energy_manager.victron]
portal_id = "d81d13b31a8b"   # ID Cerbo GX — ne pas modifier sans màj VRM
```

**Diagnostic** :
```bash
# Vérifier que les topics N/ arrivent bien (signe que le keepalive fonctionne)
mosquitto_sub -h 127.0.0.1 -p 1883 -t 'N/d81d13b31a8b/#' -C 5 -v

# Si rien n'arrive : vérifier que energy-manager tourne
systemctl status energy-manager
journalctl -u energy-manager --since "2 minutes ago" | grep -i keepalive

# Forcer un keepalive manuel (test ou dépannage)
mosquitto_pub -h 127.0.0.1 -p 1883 -t 'R/d81d13b31a8b/keepalive' -m ''
```

**Historique — suppression du conteneur Docker** : Avant mai 2026, ce keepalive était assuré par un conteneur Docker manuel `dalybms-venus-keepalive` (image `eclipse-mosquitto:2.0.18`, hors docker-compose) qui exécutait :
```sh
while true; do
  mosquitto_pub -h mosquitto -p 1883 -t 'R/d81d13b31a8b/keepalive' -m '' -q 0
  sleep 55
done
```
Ce conteneur pointait sur le hostname Docker `mosquitto` (l'ancien broker conteneurisé). Lors de la migration vers Mosquitto natif (mai 2026), il est devenu inopérant ("Unable to connect (Lookup error.)") **sans impacter le système** car le module Rust prenait déjà le relais. Le conteneur a été **supprimé définitivement** avec `cleanup-docker.sh`. Le keepalive est maintenant entièrement géré par energy-manager.

---

## 6. Sources de données externes

### 6.1 Open-Meteo (météo)

**Fichier** : `http_clients/open_meteo.rs`

**Config** : `[energy_manager.open_meteo]`
- `enabled` (défaut : `true`)
- `latitude` (défaut : `43.9025`)
- `longitude` (défaut : `7.8364`)
- `poll_interval_secs` (défaut : `300` — 5 min)

**Données collectées** : `temperature_c`, `humidity_pct`, `pressure_hpa`, `wind_speed_ms`

**Événement live WebSocket** : stream `"weather"` avec `temperature_c`, `humidity_pct`, `pressure_hpa`, `wind_speed_ms`

---

### 6.2 LG ThinQ (PAC chauffe-eau)

**Fichier** : `http_clients/lg_thinq.rs`

**Config** : `[energy_manager.lg_thinq]`
- `enabled` (défaut : `false` — doit être mis à `true` pour activer)
- `base_url`
- `device_id` — dans `/etc/daly-bms/.env`
- `bearer_token` — dans `/etc/daly-bms/.env`
- `api_key` — dans `/etc/daly-bms/.env`
- `poll_interval_secs` (défaut : `600` — 10 min)

**Endpoints utilisés** :
- `GET /devices/{device_id}/state` — lecture de l'état actuel (mode, temp, target_temp)
- `POST /devices/{device_id}/control` — écriture mode + température cible

**Utilisation** : uniquement par le module `water_heater.rs` pour piloter la PAC. Si `lg_thinq.enabled=false`, le water_heater publie quand même le keepalive MQTT mais ne fait aucun appel API.

---

## 7. Topics MQTT — référence complète

Le broker est Mosquitto natif systemd sur Pi5 (:1883). Voir [./mqtt-mosquitto.md] pour l'architecture détaillée du broker et du bridge GX.

### 7.1 Topics souscrits (dynamiques)

Construits dynamiquement avec `portal_id` et les instances Victron :

```
N/{pid}/vebus/{vb}/#
  (IgnoreAcIn1, Ac/State/IgnoreAcIn1, Ac/Out/L1/F, Ac/ActiveIn/Connected,
   Dc/0/Voltage, Dc/0/Current, Dc/0/Power, Ac/Out/L1/V, Ac/Out/L1/I,
   Ac/Out/L1/P, Ac/Out/L1/F, VebusMode, State)

N/{pid}/battery/{shunt}/#
  (Dc/0/Voltage, Dc/0/Current, Dc/0/Power, Soc, State,
   History/ChargedEnergy, History/DischargedEnergy)

N/{pid}/solarcharger/{m}/…  pour chaque m de mppt_instances
  (Yield/Power, History/Daily/0/Yield, History/Daily/0/MaxPower, State, Pv/V, Dc/0/Current,
   MppOperationMode)

N/{pid}/pvinverter/{pv}/#  (power, energy forward)

N/{pid}/system/0/#
  (Dc/Battery/Soc, Dc/Battery/Voltage, Dc/Battery/Current, Dc/Battery/Power,
   Ac/PvOnOutput/L1/Power, Ac/ConsumptionOnOutput/L1/Power)
```

Instances configurées dans `[energy_manager.victron]` :
- `vebus_instance = 276`
- `mppt_instances = [273, 288, 289, 290, 291, 292]` (absent/vide → repli sur `[mppt1_instance, mppt2_instance]` = `[273, 289]`)
- `pvinverter_instance = 32`
- `smartshunt = 274`

### 7.2 Topics souscrits (hardcodés)

```
santuario/irradiance/raw         ⚠️ souscrit mais AUCUN module ne traite ce topic — dead code
santuario/persist/pvinv_baseline  (persistance baseline)
santuario/persist/yield_yesterday (persistance production hier)
santuario/persist/deye_state      (persistance état relais DEYE)
santuario/persist/compteurs_batterie (Ah et repères des kWh du jour de la batterie)
santuario/shelly/+/+/demande      (arrêt ou reprise d'une voie DEYE, retenu)
shellypro2pm-ec62608840a4/events/rpc  (réponses Shelly — hardcodé)
stat/{tasmota_waterheater_id}/POWER   (Tasmota du chauffe-eau, tongou_B459B8)
tele/{tasmota_waterheater_id}/SENSOR  (idem)
{water_heater.decision_topic}         (décision de home-rules, défaut santuario/home-rules/decision/lg:chauffe-eau)
```

**ABSENT** du code : `santuario/switch/+/venus` (contrairement à ce que pouvait laisser croire l'ancienne documentation).

### 7.3 Topics publiés par energy-manager

| Topic | Type | Contenu | Fréquence |
|-------|------|---------|-----------|
| `santuario/inverter/venus` | retained | JSON VEBus (tensions, courants, état) | À chaque mise à jour |
| `santuario/system/venus` | retained | JSON SmartShunt (tension, courant, SOC) | À chaque mise à jour |
| `santuario/meteo/venus` | retained | JSON météo + agrégats solaires | Toutes les 60 s |
| `santuario/heat/1/venus` | retained | JSON température capteur ext. | Toutes les 60 s |
| `santuario/heatpump/1/venus` | retained | JSON PAC chauffe-eau | Toutes les 25 s (keepalive) |
| `santuario/switch/1/venus` | retained | JSON ATS keepalive `{"Position":0,"State":0}` | Toutes les 60 s |
| `santuario/platform/venus` | retained | JSON `{"Backup":{…},"SdCard":{…},"Restore":{…}}` | Configurable (60 s déf.) |
| `R/{portal_id}/keepalive` | transient | vide `""` | Toutes les 30 s |
| `W/{pid}/vebus/{vb}/Dc/0/MaxChargeCurrent` | transient | charge_a | Sur changement |
| `W/{pid}/vebus/{vb}/Settings/PowerAssistEnabled` | transient | 0 ou 1 | Sur changement |
| `W/{pid}/settings/0/Settings/CGwacs/MaxFeedInPower` | transient | 0 | Sur changement |
| `{shelly_id}/rpc` | transient | JSON Switch.Set | Sur coupure/restauration DEYE |
| `santuario/persist/pvinv_baseline` | retained | `"{day}:{kwh:.3}"` | Sur reset journalier |
| `santuario/persist/compteurs_batterie` | retained | JSON : date locale, dernière mesure, Ah chargés et déchargés, repères des kWh | Toutes les 10 s |

### 7.4 Topics de persistance

| Topic | Format | Restauré au démarrage |
|-------|--------|----------------------|
| `santuario/persist/pvinv_baseline` | `"{day}:{kwh:.3}"` | Oui, si même jour |
| `santuario/persist/yield_yesterday` | `"{kwh:.3}"` | Oui |
| `santuario/persist/deye_state` | `"On"` ou `"Off"` | Oui, après 3 s |
| `santuario/persist/compteurs_batterie` | JSON (`persist::batterie::Compteurs`) | Oui, si même jour local |

---

## 8. Measurements écrits dans metrics-store (redb)

Les métriques sont publiées via HTTP POST vers `daly-bms-server`, qui les écrit dans redb. Voir [./metriques-redb-architecture.md] pour les détails du moteur de stockage.

### 8.1 solar_power

> Source : `logic/solar_power.rs` — fréquence : **1 point par seconde**

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `day` | Date locale `YYYY-MM-DD` |
| Field (f64) | `solar_total_w` | Puissance solaire totale (MPPT + PVInverter) |
| Field (f64) | `mppt_power_w` | Puissance MPPT totale = agrégat Victron `system/0/Dc/Pv/Power` (tous les MPPT) |
| Séries | `venus_mppt_*{instance=…}` | Détail par MPPT (power, yield du jour, max power, état, tension PV, courant DC) : tableau `Mppts` de `santuario/meteo/venus` (un élément par instance de `mppt_instances`), écrit par daly-bms-server |
| Field (f64) | `pvinv_power_w` | Puissance micro-onduleurs ET112 (W) |
| Field (f64) | `pvinv_yield_kwh` | Production micro-onduleurs du jour (kWh) |
| Field (f64) | `total_yield_kwh` | Production totale du jour (kWh) |
| Field (f64) | `house_power_w` | Consommation maison (Ac/ConsumptionOnOutput) |

### 8.2 solar_persist

> Source : `logic/meteo.rs` — fréquence : **1 point par jour, à minuit**

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `day` | Date du jour qui se termine `YYYY-MM-DD` |
| Field (f64) | `total_yield_today_kwh` | Production totale du jour (kWh) |
| Field (f64) | `mppt_yield_today_kwh` | Production MPPT seuls (kWh) |
| Field (f64) | `pvinv_yield_today_kwh` | Production micro-onduleurs (kWh) |

### 8.3 battery_status

> Source : `logic/smartshunt.rs` — fréquence : **à chaque mise à jour MQTT** (~1/s)

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `host` | `"pi5"` |
| Field (f64) | `soc_pct` | État de charge batterie (%) |
| Field (f64) | `voltage_v` | Tension batterie (V) |
| Field (f64) | `current_a` | Courant batterie (A, + = charge, - = décharge) |
| Field (f64) | `power_w` | Puissance batterie (W) |
| Field (i64) | `state` | État : 0=idle, 1=charging, 2=discharging |
| Field (i64) | `time_to_go_sec` | Temps restant (s, -1 si inconnu) |

### 8.4 inverter_status

> Source : `logic/inverter.rs` — fréquence : **à chaque mise à jour MQTT** (~1/s)

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `host` | `"pi5"` |
| Field (f64) | `dc_voltage_v` | Tension DC bus (V) |
| Field (f64) | `dc_current_a` | Courant DC (A) |
| Field (f64) | `dc_power_w` | Puissance DC (W) |
| Field (f64) | `ac_out_voltage_v` | Tension AC sortie (V) |
| Field (f64) | `ac_out_current_a` | Courant AC sortie (A) |
| Field (f64) | `ac_out_power_w` | Puissance AC sortie (W) |
| Field (f64) | `ac_frequency_hz` | Fréquence AC sortie (Hz) |
| Field (i64) | `vebus_state` | État VEBus (2=inverter, 3=on, 9=passthrough…) |
| Field (i64) | `ac_ignore` | 0=grid connecté, 1=mode îlot |

### 8.5 switch_ats

> Source : `logic/switch_ats.rs` — fréquence : **toutes les 60 secondes** (keepalive)

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `host` | `"pi5"` |
| Field (i64) | `position` | Position ATS : 0=Réseau, 1=Génératrice (toujours 0 — dead code) |
| Field (i64) | `state` | État ATS : 0=inactif, 1=actif, 2=alerte (toujours 0 — dead code) |

### 8.6 deye_relay

> Source : `logic/deye_command.rs` — fréquence : **à chaque changement d'état** (coupure ou réactivation)

| Type | Nom | Valeur |
|------|-----|--------|
| Tag | `host` | `"pi5"` |
| Tag | `shelly_id` | ID du Shelly (ex: `"shellypro2pm-ec62608840a4"`) |
| Field (i64) | `on` | État relais DEYE : 1=ON, 0=OFF (coupé) |

---

## 9. WebSocket live events (:8081/live)

**Endpoint** : `ws://<pi5>:8081/live`

Chaque événement est un JSON :
```json
{ "stream": "<nom>", "ts": "<ISO8601>", "data": {...} }
```

| Stream | Émis par | Contenu `data` |
|--------|----------|----------------|
| `solar` | `solar_power.rs` (1/s) | `solar_total_w`, `mppt_power_w`, `house_power_w` |
| `inverter` | `inverter.rs` | tension/courant/puissance DC+AC, état VEBus, `ac_ignore` |
| `battery` | `smartshunt.rs` | `soc_pct`, `current_a`, `voltage_v`, `battery_state`, `time_to_go_sec` |
| `irradiance` | `irradiance.rs` | `wm2` |
| `weather` | `open_meteo.rs` | `temperature_c`, `humidity_pct`, `pressure_hpa`, `wind_speed_ms` |
| `tasmota_wh` | `tasmota.rs` | `on` (bool) |
| `tasmota_wh_energy` | `tasmota.rs` | `power_w`, `voltage_v`, `current_a`, `today_kwh`, `total_kwh` |
| `water_heater_venus` | `water_heater.rs` | état PAC (mode, températures) |

**Diagnostic WebSocket** :
```bash
# Avec websocat (à installer si absent)
websocat ws://192.168.1.141:8081/live
```

---

## 10. API HTTP (:8081)

**Serveur** : Axum (écoute sur `0.0.0.0:8081`)

### 10.1 Endpoints disponibles

| Endpoint | Méthode | Description |
|----------|---------|-------------|
| `/live` | WS | Stream LiveEvent (voir §9) |
| `/health` | GET | Retourne `"energy-manager ok"` |
| `/api/water-heater` | GET | État PAC LG ThinQ (JSON) |
| `/api/water-heater/mode` | POST | Set mode PAC — body: `{"mode": "HEAT_PUMP"|"VACATION"|"TURBO"}` |
| `/api/v1/em/water_heater/manuel` | POST | Mode manuel du chauffe-eau pour une durée, ou retour à la logique (§ « Mode manuel ») |
| `/api/rules-status` | GET | Snapshot agrégé des décisions (cartes du dashboard monitor, JSON) |
| `/api/v1/em/rules/reload` | POST | Recharge à chaud la section chauffe-eau — body optionnel `{"name":"water_heater"}` (voir §4.4) ; `{"name":"toshiba_ac"}` : seulement `pilotes`, `budget_pilote` et `decision_max_age_secs` de `[energy_manager.toshiba_ac]` (interrupteurs des Shorai et du budget, toshiba-mise-en-service-shorai.md § 8.2) ; `{"name":"deye"}` : seulement `reglages_pilote` et les cinq réglages de la coupure de `[energy_manager.deye]` (§4.3) |

### 10.2 Payload /api/rules-status

```json
{
  "water_heater": {
    "mode": "VACATION|HEAT_PUMP|TURBO",
    "current_temp_c": null,
    "target_temp_c": null,
    "last_read_ts": null,
    "last_change_ts": null,
    "send_count": 0,
    "lg_enabled": false,
    "temp_max_c": 60.0,
    "temp_max_hold_secs": 600,
    "temp_max_since": null,
    "temp_max_reached": false,
    "soc_min_pct": 90.0,
    "irradiance_min_wm2": 200.0,
    "turbo_soc_enter_pct": 95.0,
    "turbo_soc_exit_pct": 92.0,
    "discharge_block_w": 50.0,
    "start_grace_secs": 300,
    "start_grace_max_wh": 40.0,
    "full_battery_soc_pct": 98.0,
    "target_resends_max": 3,
    "rule": {
      "target": "TURBO",
      "reason": "batterie pleine",
      "decided_ts": "2026-11-21T12:06:19Z",
      "battery_cycle_avg_w": -130.0,
      "battery_minute_avg_w": -640.0,
      "lock_ceiling": null,
      "lock_until": null,
      "production_curtailed": true,
      "start_grace_until": "2026-11-21T12:11:19Z",
      "start_used_wh": 12.0,
      "target_requested_c": 60.0,
      "target_requested_mode": "TURBO",
      "target_refused_since": null,
      "target_resends": 0
    }
  },
  "charge_current": {
    "current_a": null,
    "power_assist": null,
    "last_ts": null
  },
  "deye": {
    "on": true,
    "state": "On",
    "last_change": null,
    "restore_blocked": false,
    "grid_connected": true,
    "freq_hz": 50.0,
    "freq_source": "inverter_rs",
    "ac_connected": 1,
    "mppt_full": false,
    "mppt_states": { "273": 3, "288": 3, "289": 3, "290": 3, "291": 3, "292": 3 },
    "freq_stale": false,
    "mppt_stale": false
  },
  "soc_pct": null,
  "irradiance_wm2": null,
  "ac_ignore": null
}
```

Champs `deye` :
- `state` — état du relais : `On` (alimenté) / `Off` (coupé). (Plus de machine à 5 états : le modèle stateless n'a que ces deux états.)
- `restore_blocked` — restauration différée car la batterie est pleine côté MPPT (un MPPT en `mppt_full_states` = 4/5/6). Seul gate de restauration (plus de garde SmartShunt).
- `grid_connected` — prédicat d'îlotage combiné (`ac_ignore != 1` **et** `ac_connected != 0`). **Informatif uniquement** : n'intervient plus dans la décision DEYE.
- `freq_hz` — fréquence AC-Out pilotant le seuil unique (≥51,0 coupe / <51,0 restaure) : dernière valeur reçue de la source, affichée même périmée (`freq_stale` le signale).
- `freq_source` — appareil lu : `inverter_rs` (Inverter RS, réseau AC-2 des DEYE) ou `vebus` (MultiPlus, AC-1).
- `ac_connected` — connexion physique réseau (`1`=connecté, `0`=panne). **Informatif.**
- `mppt_full` — au moins un MPPT signale « batterie pleine » (état dans `mppt_full_states`) → pilote la coupe anticipée et bloque la restauration.
- `mppt_states` — code State de chaque MPPT suivi (clé = instance) (`3`=Bulk, `4`=Absorption, `5`=Float, `6`=Storage, etc. — liste non exhaustive ; aussi `0`=Off, `2`=Fault, `7`=Equalize…).
- `freq_stale` — la télémétrie fréquence est périmée (topic muet > `input_max_age_secs`) → la décision la traite comme nominale (restauration permise ; filet = auto-trip DEYE 51,5 Hz).
- `mppt_stale` — la télémétrie d'état MPPT est périmée → traitée comme « pas plein » (ne bloque pas la restauration → anti-blocage relais).

- `reglages` — réglages de la coupure : `{pilote, source, en_service (les cinq réglages
  appliqués), recus, recus_ts, refus, fichier}` (§4.3).

Ces champs alimentent la carte **« Règles système → Gestion Relais DEYE »** de `/dashboard/monitor`.

---

## 11. Persistance et restauration au démarrage

Le module `persist/` écoute les topics MQTT retained au démarrage et restaure les baselines dans EnergyState.

**Topics restaurés** :

| Topic | Format | Condition de restauration |
|-------|--------|--------------------------|
| `santuario/persist/pvinv_baseline` | `"{day}:{kwh:.3}"` | Même jour que la date courante |
| `santuario/persist/yield_yesterday` | `"{kwh:.3}"` | Toujours restauré |
| `santuario/persist/deye_state` | `"On"` ou `"Off"` | Restauré après 3 s (attente broker) |
| `santuario/persist/compteurs_batterie` | JSON | Même jour local ; une seule fois par démarrage, jamais son propre message |

Le récepteur est créé avant le client MQTT : aucun message retenu ne se perd à la connexion.

**Mécanisme** : `spawn_persist_watcher` écoute les topics MQTT retained immédiatement après la connexion au broker, puis charge les valeurs si elles correspondent au jour courant.

---

## 12. Configuration — [energy_manager]

Le service lit `/etc/daly-bms/config.toml`, **PAS** `~/Daly-BMS-Rust/Config.toml`.

Après toute modification :
```bash
sudo cp Config.toml /etc/daly-bms/config.toml && sudo systemctl restart energy-manager
```

### 12.1 Sections et paramètres complets

```toml
[energy_manager.mqtt]
host                 = "192.168.1.141"   # Broker MQTT (déf: 192.168.1.141)
port                 = 1883              # Port MQTT
# client_id          = ""               # Auto-généré UUID si absent
# username           = ""               # Optionnel
# password           = ""               # Optionnel
keep_alive_secs      = 60
reconnect_delay_secs = 5

[energy_manager.victron]
portal_id            = "d81d13b31a8b"   # ID GX portal Victron (obligatoire)
vebus_instance       = 276              # Instance VEBus
mppt1_instance       = 273             # MPPT 1 (repli si mppt_instances absent)
mppt2_instance       = 289             # MPPT 2 (repli si mppt_instances absent)
mppt_instances       = [273, 288, 289, 290, 291, 292]   # tous les MPPT suivis
pvinverter_instance  = 32
smartshunt           = 274             # Instance SmartShunt (batterie)
shelly_deye_id       = "shellypro2pm-ec62608840a4"
shelly_deye_channel  = 0               # Fallback mono-canal (hérité)
shelly_deye_channels = [0, 1]          # Un canal par DEYE — coupe/restaure les deux
tasmota_waterheater_id = "tongou_B459B8"   # Tongou « LG » — relais + mesure du chauffe-eau

[energy_manager.deye]
# Décision : Fréquence AC + état des MPPT UNIQUEMENT (ni réseau, ni SmartShunt).
freq_high_hz               = 51.0   # Seuil UNIQUE coupe/restaure (pas de zone morte ; sous l'auto-trip DEYE 51.5)
freq_hard_hz               = 51.3   # Seuil de coupure immédiate (filet pré-trip)
cut_delay_secs             = 3      # Débounce : condition « cut » soutenue avant coupure douce
reenable_delay_secs        = 45     # Condition « clair » soutenue avant restauration (= anti-rebattement)
relay_resync_secs          = 60     # Ré-affirmation périodique de l'état des 2 canaux
mppt_cut_enabled           = true   # Coupe les DEYE sur l'état de charge MPPT (sans DVCC)
mppt_full_states           = [4, 5, 6]  # Codes State « batterie pleine » (4=Absorption,5=Float,6=Storage)
input_max_age_secs         = 90     # Garde de fraîcheur freq + MPPT (topic muet au-delà → entrée ignorée)
# reglages_pilote          = "automatismes" # Réglages de la coupure publiés par home-rules (§4.3)

[energy_manager.water_heater]
solar_min_w            = 1000     # Conservé pour compatibilité, non utilisé par la décision
debounce_secs          = 300      # Conservé pour compatibilité, non utilisé par la décision
mode_change_min_secs   = 900      # Intervalle minimal entre changements de mode du cycle (15 min)
heat_pump_target_c     = 60.0     # Température cible mode HEAT_PUMP
vacation_target_c      = 45.0     # Température cible mode VACATION
soc_min_pct            = 90.0     # SOC minimum pour HEAT_PUMP/TURBO
irradiance_min_wm2     = 200      # Irradiance minimale pour HEAT_PUMP/TURBO
temp_max_c             = 60.0     # Seuil « cuve à température cible »
temp_max_hold_secs     = 600      # Maintien ≥ ce seuil → VACATION (10 min)
turbo_soc_enter_pct    = 95.0     # Batterie pleine : SOC > seuil → TURBO à la place de HEAT_PUMP
turbo_soc_exit_pct     = 92.0     # Une fois en TURBO, maintien tant que SOC ≥ seuil (hystérésis)
turbo_target_c         = 60.0     # Température cible mode TURBO
discharge_block_w      = 50.0     # Batterie < −seuil (W) → un cran de moins (TURBO → HEAT_PUMP → VACATION)
discharge_lockout_secs = 1800     # Après une descente, mode quitté interdit 30 min
start_grace_secs       = 300      # Démarrage : décharge tolérée 5 min (LG + remontée des MPPT)…
start_grace_max_wh     = 40.0     # …dans la limite de ce que la batterie fournit (Wh)
full_battery_soc_pct   = 98.0     # Production bridée (MPPT limités) : décharge tolérée tant que SOC ≥ seuil
temp_set_delay_secs    = 15       # Délai entre set_mode et set_target_temp
keepalive_secs         = 25       # Fréquence keepalive MQTT PAC (redémarrage requis)
vm_url                 = "http://127.0.0.1:8080"  # URL daly-bms-server → metrics-store redb (redémarrage requis)
pilote                 = "energy-manager"  # ou "automatismes" : décision de home-rules (fraîche, automatisme actif)
decision_topic         = "santuario/home-rules/decision/lg:chauffe-eau"  # (redémarrage requis)
decision_max_age_secs  = 180      # Décision plus vieille → retour aux règles d'energy-manager
seuils_pilote          = "energy-manager"  # ou "automatismes" : seuils publiés par home-rules (rechargeable)

[energy_manager.charge_current]
offgrid_max_a          = 70.0    # Courant max en mode hors-réseau (A)
grid_pv_excess_a       = 4.0    # Courant en mode réseau + excédent PV (A)
grid_no_excess_a       = 0.0    # Courant en mode réseau sans excédent (A)
pv_excess_threshold_w  = 50.0   # Seuil excédent PV (W)

[energy_manager.lg_thinq]
enabled                = false   # true si LG ThinQ utilisé
# base_url, device_id, bearer_token, api_key → voir §12.2

[energy_manager.open_meteo]
enabled                = true
latitude               = 43.9025
longitude              = 7.8364
poll_interval_secs     = 300

[energy_manager.solar]
bms_server_url         = "http://192.168.1.141:8080"  # URL daly-bms-server

[energy_manager.platform]
publish_interval_secs  = 60
```

### 12.2 Secrets (.env)

Les valeurs sensibles sont lues depuis `/etc/daly-bms/.env` — **ne jamais committer ce fichier** :

```env
LG_DEVICE_ID=<ID appareil LG>
LG_BEARER_TOKEN=<Bearer token LG>
LG_API_KEY=<API key LG>
```

---

## 13. Guide : modifier une fonctionnalité existante

### 13.1 Changer un seuil ou délai (config)

Tous les seuils/délais métier sont exposés dans `Config.toml` (voir §12) — aucune
recompilation. La config est lue au démarrage ; **seule la section
`[energy_manager.water_heater]` se recharge à chaud** (sauf `keepalive_secs` et `vm_url`) :

```bash
# 1. Éditer Config.toml (localement), puis copier sur le Pi5
sudo cp Config.toml /etc/daly-bms/config.toml
# 2a. Seuils chauffe-eau : à chaud, appliqués au prochain cycle (≤ 5 min)
curl -s -X POST http://127.0.0.1:8081/api/v1/em/rules/reload -d '{"name":"water_heater"}'
# 2b. Autres sections, ou keepalive_secs / vm_url : redémarrage
sudo systemctl restart energy-manager
# 3. Vérifier (ex. seuils chauffe-eau en service)
curl -s http://192.168.1.141:8081/api/rules-status | python3 -m json.tool | grep -E "temp_max|turbo|discharge"
```

Le rechargement relit et valide tout le fichier, mais ne remplace que la section
`water_heater` ; il répond la liste des valeurs modifiées (`changes`) et celles qui exigent
un redémarrage (`restart_required`). Config invalide → HTTP 422, config en service
conservée ; autre `name` → HTTP 400.

### 13.2 Changer une règle de décision (recompilation requise)

La logique de décision vit dans `logic/<module>/rules.rs` (fonctions Rust pures). La
modifier nécessite une **recompilation** :

```bash
# 1. Éditer la fonction de décision, ex. logic/deye_command/rules.rs::decide
# 2. Mettre à jour / ajouter les tests dans le même fichier (#[cfg(test)] mod tests)
cargo test -p energy-manager          # valider localement
# 3. Compiler pour le Pi5 + déployer
make build-energy-arm
sudo systemctl stop energy-manager
sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/
sudo systemctl start energy-manager
```

> Avantage du Rust pur : la décision est vérifiée au compilateur et couverte par des
> tests exhaustifs (p. ex. `deye_command` : table de vérité sur les 16 combinaisons),
> sans dépendance ni format externe à maintenir.

**Tableau de référence — où changer quoi :**

| Besoin | Fichier | Ce qu'il faut changer |
|--------|---------|----------------------|
| Seuil DEYE fréquence | `Config.toml` `[energy_manager.deye]` | Paramètre `freq_high_hz` (config → restart, cf. §13.1) |
| Seuils chauffe-eau (temp_max_c, soc_min_pct, irradiance_min_wm2…) | `Config.toml` `[energy_manager.water_heater]` | Éditer + `systemctl restart` (config → restart, cf. §13.1) |
| Logique de décision (mapping flags → sortie) | `logic/<module>/rules.rs` | Éditer la fonction + tests, recompiler (§13.2) |
| Ajouter un MPPT | `config.rs` (VictronConfig), `mqtt/topics.rs`, `solar_power.rs`, `types.rs` | Nouvelle instance + topic |
| Nouveau topic Victron à surveiller | `mqtt/topics.rs` (`all_subscriptions`) + module concerné | Abonnement + handler |
| Changer fréquence d'écriture DB | `logic/solar_power.rs` ligne `interval(Duration::from_secs(1))` | Valeur en secondes |
| Ajouter un champ DB | Module concerné, appel `.field_f(...)` sur `DB` | Nouveau field |

Après modification :
```bash
make build-energy-arm
sudo systemctl stop energy-manager
sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/
sudo systemctl start energy-manager
journalctl -u energy-manager -f
```

---

## 14. Guide : ajouter un nouveau module logique

**Étape 1 — Créer le fichier** `crates/energy-manager/src/logic/mon_module.rs` :

```rust
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::bus::AppBus;
use crate::types::EnergyState;

pub async fn spawn(bus: AppBus, state: Arc<RwLock<EnergyState>>) {
    tokio::spawn(run(bus, state));
}

async fn run(bus: AppBus, state: Arc<RwLock<EnergyState>>) {
    let mut rx = bus.subscribe_mqtt();
    loop {
        let msg = match rx.recv().await {
            Ok(m) => m,
            Err(_) => continue,
        };
        if msg.topic != "mon/topic" {
            continue;
        }
        // Traitement...
        let mut s = state.write().await;
        // s.mon_champ = ...;
    }
}
```

**Étape 2 — Déclarer dans `logic/mod.rs`** :
```rust
pub mod mon_module;
```

**Étape 3 — Brancher dans `main.rs`** :
```rust
logic::mon_module::spawn(bus.clone(), state.clone()).await;
```

**Étape 4 — Si configuration nécessaire**, ajouter dans `config.rs` :
```rust
#[derive(Debug, Clone, Deserialize, Default)]
pub struct MonModuleConfig {
    #[serde(default = "default_ma_valeur")]
    pub ma_valeur: f64,
}
fn default_ma_valeur() -> f64 { 42.0 }
```

Ajouter `pub mon_module: MonModuleConfig` dans `EnergyManagerConfig` avec `#[serde(default)]`.
Ajouter `[energy_manager.mon_module]` dans `Config.toml`.
Passer `cfg.mon_module.clone()` au `spawn()`.

**Étape 5 — Si le module écrit des champs EnergyState**, ajouter dans `types.rs` :
```rust
pub struct EnergyState {
    // ...
    pub mon_champ: Option<f64>,
}
```

**Étape 6 — Si le module abonne un topic MQTT**, l'ajouter dans `mqtt/topics.rs` :
```rust
pub fn all_subscriptions(...) -> Vec<String> {
    vec![
        // ...
        "mon/nouveau/topic".to_string(),
    ]
}
```

**Étape 7 — Compile et déploie** :
```bash
make build-energy-arm
sudo systemctl stop energy-manager
sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/
sudo systemctl start energy-manager
journalctl -u energy-manager -f
```

---

## 15. Guide : ajouter un nouveau publish MQTT

**Étape 1 — Déclarer le topic** dans `mqtt/topics.rs` :
```rust
pub mod publish {
    // Constante simple :
    pub const MON_TOPIC: &str = "santuario/mon/venus";
    // Ou fonction dynamique :
    pub fn mon_topic_dynamique(id: u32) -> String {
        format!("santuario/mon/{id}/venus")
    }
}
```

**Étape 2 — Publier depuis un module** :
```rust
use crate::mqtt::topics::publish;
use crate::types::MqttOutgoing;

// Retained (Venus OS keepalive) :
bus.publish(MqttOutgoing::retained(publish::MON_TOPIC, &payload)).await;

// Non-retained (événement ponctuel) :
bus.publish(MqttOutgoing::transient(publish::MON_TOPIC, &payload)).await;

// Texte brut :
bus.publish(MqttOutgoing::raw(publish::MON_TOPIC, "valeur", false)).await;
```

---

## 16. Guide : supprimer un module

1. Supprimer le fichier `logic/mon_module.rs`
2. Retirer `pub mod mon_module;` dans `logic/mod.rs`
3. Retirer la ligne `logic::mon_module::spawn(...)` dans `main.rs`
4. Retirer la section de config dans `config.rs` et `Config.toml` (si applicable)
5. Retirer les champs orphelins dans `EnergyState` (`types.rs`) si plus utilisés
6. Retirer les topics MQTT orphelins dans `mqtt/topics.rs`
7. Recompiler et déployer

---

## 17. Tests unitaires des décisions

Chaque module de décision a une suite de tests unitaires : les fonctions pures dans
son `rules.rs`, et (pour `deye_command`) les minuteries de débounce dans son `mod.rs`.

```bash
# Lancer tous les tests (30 tests, ~0 s)
cargo test -p energy-manager

# Lancer les tests d'un module spécifique
cargo test -p energy-manager deye_command
cargo test -p energy-manager water_heater
```

Couverture des tests :

| Module | Nb tests | Cas couverts |
|--------|---------|--------------|
| `charge_current` | 3 | offgrid, grid+PV, grid sans PV |
| `deye_command` | 14 | table de vérité exhaustive (16 combos), débounce coupe/restaure, coupe MPPT, **jamais coincé OFF**, cycle complet, scénario 51,5 Hz |
| `irradiance` | 2 | plage 0–2000 W/m² valide / hors plage |
| `smartshunt` | 4 | capture baseline chargée/déchargée (nouveau jour, absente) |
| `solar_power` | 4 | nouveau jour, baseline absente |
| `water_heater` | 17 | HEAT_PUMP / TURBO / bloqueurs → VACATION, descente d'un cran sur décharge, plafond du verrou, hystérésis TURBO, coupure rapide TURBO → HEAT_PUMP → VACATION, tolérance de décharge, production bridée (MPPT limités, filet SOC, bulk exclu, State 252 sous DVCC), tolérance de démarrage (budget Wh), fenêtre de mesure batterie (minute glissante, mesure périmée, remise à zéro au changement de mode, énergie depuis le démarrage) |

**Ajouter un test** — dans le `rules.rs` concerné, dans `#[cfg(test)] mod tests` :

```rust
#[test]
fn mon_nouveau_cas() {
    // les fonctions de décision sont pures : appel direct, pas de moteur à instancier
    assert_eq!(evaluate(/* params */), "EXPECTED");
}
```

---

## 18. Installation initiale du service

```bash
# Depuis le repo sur Pi5 :
make build-energy-arm
sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/
sudo cp contrib/energy-manager.service /etc/systemd/system/
sudo cp Config.toml /etc/daly-bms/config.toml
# Créer /etc/daly-bms/.env avec les secrets LG ThinQ si activé
sudo systemctl daemon-reload
sudo systemctl enable energy-manager
sudo systemctl start energy-manager
journalctl -u energy-manager -f
```

Pour un déploiement complet incluant mosquitto et Grafana : voir [./deploiement-exploitation.md].

---

## 19. Débogage

```bash
# Logs en continu
journalctl -u energy-manager -f

# Dernières 50 lignes
journalctl -u energy-manager -n 50

# Augmenter le niveau de log (sans recompiler)
sudo systemctl edit energy-manager
# Ajouter dans le fichier :
# [Service]
# Environment=RUST_LOG=debug

# Voir les messages MQTT entrants en temps réel
mosquitto_sub -h 192.168.1.141 -t "santuario/#" -v
mosquitto_sub -h 192.168.1.141 -t "N/d81d13b31a8b/#" -v

# WebSocket live events
websocat ws://192.168.1.141:8081/live

# Vérifier l'état des décisions (cartes du dashboard monitor)
curl -s http://192.168.1.141:8081/api/rules-status | python3 -m json.tool

# Santé du service
curl -s http://192.168.1.141:8081/health

# Vérifier que le keepalive Venus OS fonctionne
mosquitto_sub -h 127.0.0.1 -p 1883 -t 'N/d81d13b31a8b/#' -C 5 -v
```

---

## 20. Dépannage spécifique

| Symptôme | Cause probable | Solution |
|----------|---------------|---------|
| `energy-manager ne démarre pas` | TOML manquant, section absente, ou `.env` absent | `journalctl -u energy-manager -n 50` — analyser l'erreur précise |
| `missing field energy_manager` | Section `[energy_manager]` absente du fichier de config | `sudo cp Config.toml /etc/daly-bms/config.toml` — vérifier que la section `[energy_manager]` est présente |
| `energy-manager ne reçoit pas MQTT` | `portal_id` incorrect, Mosquitto inaccessible sur `mqtt.host` | Vérifier `portal_id` dans Config.toml ; vérifier `systemctl status mosquitto-broker` ; tester `mosquitto_sub -h 127.0.0.1 -p 1883 -t '#' -v` |
| `LG ThinQ ne répond pas` | Bearer token expiré, API key invalide | Vérifier `LG_BEARER_TOKEN` et `LG_API_KEY` dans `/etc/daly-bms/.env` |
| Dashboard affiche cumul brut (pvinv) | Baseline MQTT absente ou incorrecte | Vérifier `pvinv_baseline` retained MQTT : `mosquitto_sub -h 127.0.0.1 -t 'santuario/persist/pvinv_baseline' -C 1` |
| Données Venus OS absentes (N/... silencieux) | Keepalive non reçu par le GX | Vérifier energy-manager actif ; forcer keepalive : `mosquitto_pub -h 127.0.0.1 -p 1883 -t 'R/d81d13b31a8b/keepalive' -m ''` |
| Mode PAC LG ne change pas | Cooldown (900 s) non expiré, ou irradiance/SOC non mis à jour | Vérifier `/api/rules-status` ; vérifier logs `journalctl -u energy-manager -f` |
| Consigne LG relue ≠ demandée (avertissement orange, « renvois abandonnés ») | Un autre client ThinQ impose sa consigne (ex. intégration LG ThinQ de Home Assistant ou une de ses automatisations) | Désactiver cet autre client ; vérifier en réglant la consigne depuis l'appli ou l'écran du LG : elle doit tenir |
| DEYE ne se coupe pas malgré fréquence haute | Fréquence lue sur un autre appareil ou une autre instance | `/api/rules-status` → `deye.freq_source` et `deye.freq_hz` ; vérifier `freq_source` (`[energy_manager.deye]`) et `inverter_rs_instance` (topic `N/{pid}/inverter/{rs}/Ac/Out/L1/F`) dans Config.toml |
| `panic=abort` → redémarrage systemd | Comportement normal (supervision fail-fast) | Inspecter les logs avant l'arrêt pour identifier la cause |

---

## 21. Annexe historique — IMPLEMENTATION_VERIFICATION.md (OBSOLÈTE)

> Statut : MIGRATION TERMINÉE — section historique, conservée pour référence.
> Ce document décrivait l'ancienne architecture à base de flows Node-RED (energy-manager).
> La référence actuelle est ce document (`docs/app-energy-manager.md`).
> Date de l'implémentation décrite : 2026-04-05.

### Contexte historique

Au départ (avant l'implémentation décrite dans ce document), le système n'avait **aucune** remontée temps réel des métriques Victron vers le Pi5 :
- Les batteries BMS s'affichaient (via RS485 direct)
- Les MPPT, SmartShunt, Onduleur Victron restaient invisibles
- Le dashboard affichait "En attente de données" pour ces appareils
- Aucune intégration D-Bus Victron → API web

### Checklist d'implémentation (état à 2026-04-05)

**Core Data Structures (`state.rs` — daly-bms-server)**
- [x] `VenusInverter` struct — DC voltage/current/power + AC output measurements + state/mode
- [x] `VenusMppt` struct — power, voltage, current, yield, status
- [x] `VenusSmartShunt` struct — voltage, current, power, SOC, state
- [x] `VenusTemperature` struct — temperature value + type + status
- [x] `AppState` fields pour chaque type avec `Arc<RwLock<Option<T>>>`
- [x] Helper methods : `on_venus_*()`, `venus_*_get()` pour chaque type

**MQTT Handlers (`bridges/mqtt.rs` — daly-bms-server)**
- [x] Subscribe à `santuario/inverter/venus` → `handle_inverter_topic()`
- [x] Subscribe à `santuario/system/venus` → `handle_system_topic()` (SmartShunt)
- [x] Subscribe à `santuario/meteo/venus` → `handle_meteo_topic()` (MPPT aggregates)
- [x] Parse JSON payloads → Rust structs
- [x] Store dans AppState avec timestamp
- [x] Correction calcul MPPT power (champ `MpptPower` réel, pas irradiance × 0,9)

**REST API Endpoints (`api/system.rs` — daly-bms-server)**
- [x] `GET /api/v1/venus/inverter`
- [x] `GET /api/v1/venus/smartshunt`
- [x] `GET /api/v1/venus/mppt`
- [x] `GET /api/v1/venus/temperatures`
- [x] Tous les endpoints incluent `"connected": true/false`

**ET112 Integration**
- [x] `"connected": true` dans `GET /api/v1/et112/{addr}/status`
- [x] `"connected": true` dans `GET /api/v1/et112` list

**Compilation**
- [x] `cargo build --release -p daly-bms-server` — 0 warnings, 0 errors
- [x] Warning `unused mut` retiré de `et112.rs`

**Git**
- [x] Tous les changements commités sur `claude/realtime-metrics-dashboard-lUKF3`
- [x] Branche à jour avec origin

### Topics MQTT publiés par l'ancienne architecture (flows Node-RED → Rust)

| Topic | Source originelle | Payload |
|-------|---|---|
| `santuario/inverter/venus` | `inverter.json` (energy-manager flow) | `{Voltage, Current, Power, AcVoltage, AcCurrent, AcPower, State, Mode}` |
| `santuario/system/venus` | `smartshunt.json` (energy-manager flow) | `{Voltage, Current, Power, SOC, State}` |
| `santuario/meteo/venus` | `Solar_power.json` + `meteo.json` | `{MpptPower, TodaysYield, IrradianceWm2, Irradiance}` |

Ces topics sont maintenant publiés par le binaire Rust `energy-manager` (modules `inverter.rs`, `smartshunt.rs`, `meteo.rs`/`solar_power.rs`).

### Tests de validation (référence historique)

Ces tests restent valides pour vérifier la chaîne complète :

```bash
# Test endpoint inverter
curl http://192.168.1.141:8080/api/v1/venus/inverter | jq '.'
# Attendu : "connected": true avec valeurs non-null

# Test endpoint SmartShunt
curl http://192.168.1.141:8080/api/v1/venus/smartshunt | jq '.'
# Attendu : "connected": true avec voltage/current/SOC

# Test endpoint MPPT
curl http://192.168.1.141:8080/api/v1/venus/mppt | jq '.'
# Attendu : count >= 1 avec power_w > 0

# Test endpoint ET112
curl http://192.168.1.141:8080/api/v1/et112/7/status | jq '.'
# Attendu : "connected": true avec power_w

# Vérifier topics MQTT
mosquitto_sub -h 192.168.1.141 -t 'santuario/inverter/venus' -C 1 | jq '.'
mosquitto_sub -h 192.168.1.141 -t 'santuario/system/venus' -C 1 | jq '.'
mosquitto_sub -h 192.168.1.141 -t 'santuario/meteo/venus' -C 1 | jq '.'

# Vérifier logs energy-manager (anciennement via Docker)
# Désormais via : journalctl -u energy-manager -f
```

### Matériel requis (référence validation)

| Appareil | Service D-Bus | Requis pour |
|----------|---|---|
| MultiPlus (Victron AC/DC inverter) | `com.victronenergy.system` | Données onduleur |
| SmartShunt (Victron battery monitor) | `com.victronenergy.system` | SOC/courant batterie |
| MPPT 273, 288–292 (SolarCharger) | `com.victronenergy.solarcharger.tty*` | Production, détail par chargeur, coupure DEYE « MPPT plein », production bridée (chauffe-eau) |
| ET112 Energy Counters | RS485 Modbus RTU | Métriques compteurs AC |

### Branche Git historique

```
Branche : claude/realtime-metrics-dashboard-lUKF3
Statut  : Mergée dans main (état à 2026-04-05)
Commits : 12+ commits incluant feat(state), feat(mqtt), feat(api), feat(visualization),
          fix(et112), fix(mqtt), feat(energy-manager)
```

---

## 22. Annexe historique — DASHBOARD_EXTENSION_GUIDE.md, parties energy-manager (OBSOLÈTE)

> Statut : ancienne architecture, conservée pour référence.
> Ce document décrivait les flows Node-RED (energy-manager) — remplacés par le binaire Rust.
> La référence actuelle est ce document (`docs/app-energy-manager.md`).
> Version : 2.0 — Date : 2026-04-05.

### Architecture historique (4 étapes Node-RED → Rust)

```
ÉTAPE 1 : COLLECTE (GX D-Bus)
  Victron Hardware D-Bus:
    com.victronenergy.system/Dc/Voltage          → 48.2V
    com.victronenergy.system/Dc/Current          → -12.4A
    com.victronenergy.system/Ac/Out/L1/V         → 229.8V
    com.victronenergy.system/Ac/Out/L1/P         → 1286W

ÉTAPE 2 : AGGRÉGATION (energy-manager - Pi5 Docker — maintenant Rust natif)
  Flows:
    inverter.json   → subscribe D-Bus → aggregate → publish MQTT
    smartshunt.json → subscribe D-Bus → aggregate → publish MQTT
    Solar_power.json → subscribe D-Bus → aggregate → publish MQTT
  Topics générés:
    santuario/inverter/venus
    santuario/system/venus
    santuario/meteo/venus

ÉTAPE 3 : STOCKAGE (daly-bms-server)
  MQTT Handlers :
    handle_inverter_topic()  → VenusInverter struct
    handle_system_topic()    → VenusSmartShunt struct
    handle_meteo_topic()     → MPPT metrics

ÉTAPE 4 : EXPOSITION (REST API daly-bms-server)
  GET /api/v1/venus/inverter
  GET /api/v1/venus/smartshunt
  GET /api/v1/venus/mppt
  GET /api/v1/venus/temperatures

ÉTAPE 5 : AFFICHAGE (ReactFlow Dashboard)
  visualization.html — fetch + setNodes + temps réel via WebSocket (40ms) ou polling (2s)
```

### Structures Rust historiques (maintenant dans daly-bms-server/src/state.rs)

```rust
// Inverter (MultiPlus Victron)
pub struct VenusInverter {
    pub voltage_v: Option<f32>,
    pub current_a: Option<f32>,
    pub power_w: Option<f32>,
    pub ac_output_voltage_v: Option<f32>,
    pub ac_output_current_a: Option<f32>,
    pub ac_output_power_w: Option<f32>,  // ← AFFICHÉ SUR DASHBOARD
    pub state: String,
    pub mode: String,
    pub timestamp: DateTime<Utc>,
}

// SmartShunt (Victron Battery Monitor)
pub struct VenusSmartShunt {
    pub voltage_v: Option<f32>,
    pub current_a: Option<f32>,      // ← AFFICHÉ
    pub power_w: Option<f32>,
    pub soc_percent: Option<f32>,
    pub state: String,
    pub timestamp: DateTime<Utc>,
}

// MPPT Solar Charger
pub struct VenusMppt {
    pub address: String,
    pub power_w: f32,                // ← AFFICHÉ
    pub voltage_v: f32,
    pub current_a: f32,
    pub yield_today_kwh: f32,
    pub status: String,
    pub timestamp: DateTime<Utc>,
}
```

### Flows Node-RED historiques (maintenant remplacés par les modules Rust)

| Fichier Flow | Module Rust de remplacement |
|---|---|
| `flux-energy-manager/inverter.json` | `logic/inverter.rs` |
| `flux-energy-manager/smartshunt.json` | `logic/smartshunt.rs` |
| `flux-energy-manager/Solar_power.json` | `logic/solar_power.rs` |
| `flux-energy-manager/meteo.json` | `logic/meteo.rs` |

### Checklist générique d'ajout de métrique (adaptée à l'architecture Rust courante)

```
1. Identifier la source (D-Bus GX / Pi5 / RS485 / API externe)
2. Ajouter la structure Rust (types.rs ou fichier dédié)
3. Ajouter un module logic/ (ou étendre un existant)
4. Brancher dans main.rs
5. Si topic MQTT → ajouter dans mqtt/topics.rs all_subscriptions()
6. Exposer via API REST :8081 si nécessaire
7. Émettre un LiveEvent si nécessaire
8. Compiler, déployer, vérifier les logs
```

### Guide de dépannage historique (applicable partiellement à l'architecture Rust)

| Problème | Symptôme | Solution |
|----------|----------|---------|
| Endpoint retourne `"connected": false` | API null | Vérifier que energy-manager tourne et publie sur le topic attendu |
| Dashboard affiche `"—"` | Valeur absente | Vérifier `curl http://192.168.1.141:8080/api/v1/venus/inverter \| jq '.'` |
| Compilation échoue (struct sans Serialize) | Erreur rustc | Ajouter `#[derive(Clone, Debug, Serialize, Deserialize)]` |
| Struct sans Clone | Erreur rustc | Ajouter `Clone` dans le derive |

---

## Voir aussi

- [./ARCHITECTURE.md](./ARCHITECTURE.md) — Vue d'ensemble système + index de toute la documentation.
- [./app-daly-bms-server.md](./app-daly-bms-server.md) — Serveur principal Pi5 (RS485, API REST, AppState, ring buffer). Consommateur des topics MQTT publiés par energy-manager.
- [./mqtt-mosquitto.md](./mqtt-mosquitto.md) — Architecture MQTT : Mosquitto natif, topics détaillés, bridge GX, anti-boucle.
- [./metriques-redb-architecture.md](./metriques-redb-architecture.md) — TSDB redb : moteur de stockage, tables, encodage, write path. Energy-manager écrit via POST HTTP vers daly-bms-server.
- [./deploiement-exploitation.md](./deploiement-exploitation.md) — Déploiement Pi5 : `make build-energy-arm`, systemd, workflow complet, logs/rétention.
- [./app-dbus-mqtt-venus.md](./app-dbus-mqtt-venus.md) — Bridge GX : MQTT → D-Bus Venus OS. Source des topics `N/{portal_id}/...` consommés par energy-manager.
- `CLAUDE.md` §8 (problèmes courants energy-manager), §9 règle 16 (supervision fail-fast) — conservé comme référence projet.

---

## Sources consolidées

Ce document fusionne et **remplace** les anciens fichiers suivants :
`docs/energy-manager-guide.md`, `docs/energy-manager-rules-reference.md`, `IMPLEMENTATION_VERIFICATION.md`, et les parties energy-manager de `DASHBOARD_EXTENSION_GUIDE.md`.

`CLAUDE.md` n'est **pas remplacé** — il est conservé comme mémoire projet transverse. Voir aussi `CLAUDE.md`.
