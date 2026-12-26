# AlertEngine — Moteur d'alertes natif Rust — Daly-BMS-Rust

> Moteur d'alertes intégré à `daly-bms-server` : évaluation de règles BMS avec hysteresis,
> durée minimale de déclenchement, règles PromQL déclarées dans un fichier, journal et état
> persistants SQLite, série `alerts_firing`, routage des notifications (silences, inhibitions,
> routes, groupement, rappels ; Telegram et MQTT), API REST.
> Remplace entièrement vmalert — aucune dépendance externe.
> Fait partie de l'[architecture documentaire](./ARCHITECTURE.md).
> Dernière consolidation : 2026-12-15.

## Table des matières

- [1. Vue d'ensemble](#1-vue-densemble)
- [2. Architecture](#2-architecture)
  - [2.1 Flux de données](#21-flux-de-données)
  - [2.2 Partage entre évaluation et API REST](#22-partage-entre-évaluation-et-api-rest)
- [3. Les 9 règles actives](#3-les-9-règles-actives)
  - [3.1 Règles cellule BMS](#31-règles-cellule-bms)
  - [3.2 Règles ESS niveau pack](#32-règles-ess-niveau-pack)
  - [3.3 Source courant : SmartShunt vs BMS interne](#33-source-courant--smartshunt-vs-bms-interne)
  - [3.4 Diagramme de séquence — déclenchement avec durée minimale](#34-diagramme-de-séquence--déclenchement-avec-durée-minimale)
- [4. Hysteresis et cooldown](#4-hysteresis-et-cooldown)
  - [4.1 Principe général](#41-principe-général)
  - [4.2 Tableau récapitulatif hysteresis et cooldown par règle](#42-tableau-récapitulatif-hysteresis-et-cooldown-par-règle)
- [5. Configuration](#5-configuration)
  - [5.1 Section `[alerts]` dans Config.toml](#51-section-alerts-dans-configtoml)
  - [5.2 Section `[alerts.thresholds]`](#52-section-alertsthresholds)
  - [5.3 Valeurs par défaut (section absente)](#53-valeurs-par-défaut-section-absente)
  - [5.4 Désactivation](#54-désactivation)
- [6. Persistance SQLite](#6-persistance-sqlite)
  - [6.1 Schéma `alert_events`](#61-schéma-alert_events)
  - [6.2 Index](#62-index)
  - [6.3 Migration backward-compatible](#63-migration-backward-compatible)
- [7. Notifications Telegram](#7-notifications-telegram)
  - [7.1 Activation](#71-activation)
  - [7.2 Format des messages](#72-format-des-messages)
  - [7.3 Cooldown et anti-spam](#73-cooldown-et-anti-spam)
- [8. Notifications SMTP (email)](#8-notifications-smtp-email)
  - [8.1 Configuration](#81-configuration)
  - [8.2 Statut d'implémentation](#82-statut-dimplémentation)
- [9. API REST alertes](#9-api-rest-alertes)
  - [9.1 `GET /api/v1/alerts/list`](#91-get-apiv1alertslist)
  - [9.2 `GET /api/v1/alerts/stats`](#92-get-apiv1alertsstats)
  - [9.3 `POST /api/v1/alerts/:id/acknowledge`](#93-post-apiv1alertsidacknowledge)
  - [9.4 Comportement si AlertEngine désactivé](#94-comportement-si-alertengine-désactivé)
- [10. Dashboard web `/dashboard/alerts`](#10-dashboard-web-dashboardalerts)
- [11. Intégration dans le code source](#11-intégration-dans-le-code-source)
  - [11.1 `main.rs` — création et démarrage](#111-mainrs--création-et-démarrage)
  - [11.2 `state.rs` — champ AppState](#112-staters--champ-appstate)
  - [11.3 API — pattern `spawn_blocking`](#113-api--pattern-spawn_blocking)
  - [11.4 Tâche background `run_alert_engine`](#114-tâche-background-run_alert_engine)
- [12. Ajouter ou modifier une règle](#12-ajouter-ou-modifier-une-règle)
  - [12.1 Structure d'une `AlertRule`](#121-structure-dune-alertrule)
  - [12.2 Contexte disponible dans les closures](#122-contexte-disponible-dans-les-closures)
  - [12.3 Ajouter un seuil configurable](#123-ajouter-un-seuil-configurable)
- [13. Fichiers concernés](#13-fichiers-concernés)
- [14. Règles PromQL (fichier de règles)](#14-règles-promql-fichier-de-règles)
  - [14.1 Fichier et chargement](#141-fichier-et-chargement)
  - [14.2 Sémantique d'une règle](#142-sémantique-dune-règle)
  - [14.3 Mode observation et notifications](#143-mode-observation-et-notifications)
  - [14.4 Série `alerts_firing`](#144-série-alerts_firing)
  - [14.5 Règles livrées et différences avec les règles natives](#145-règles-livrées-et-différences-avec-les-règles-natives)
  - [14.6 API des règles](#146-api-des-règles)
  - [14.7 Versions des règles et éditeur](#147-versions-des-règles-et-éditeur)
  - [14.8 Routage des notifications](#148-routage-des-notifications)
  - [14.9 Silences](#149-silences)
  - [14.10 API du routage et des silences](#1410-api-du-routage-et-des-silences)
- [Voir aussi](#voir-aussi)
- [Sources consolidées](#sources-consolidées)

---

## 1. Vue d'ensemble

`AlertEngine` est le moteur d'alertes intégré à `daly-bms-server`. Il remplace entièrement **vmalert**
(ancienne solution externe) sans aucune dépendance externe. Le moteur évalue deux familles de
règles :

- les **9 règles natives**, codées en Rust, sur chaque snapshot BMS reçu par un canal dédié ;
- les **règles PromQL** d'un fichier TOML (`/etc/daly-bms/alert-rules.toml`), évaluées toutes
  les 15 s sur la base de métriques redb ([§14](#14-règles-promql-fichier-de-règles)).

Il journalise les événements dans SQLite, y garde l'état de chaque alerte (relu au démarrage),
écrit la série `alerts_firing` et envoie les notifications selon le routage : Telegram, MQTT
([§14.8](#148-routage-des-notifications)).

**Statut : déployé en production** (depuis mai 2026).

| Fonction | Détail |
|----------|--------|
| **9 règles actives** | Cellules, pack, SOC, température, courant |
| **`for:` duration** | Condition doit rester vraie X secondes avant déclenchement |
| **Hysteresis** | Seuil de réarmement distinct du seuil de déclenchement |
| **Cooldown par règle** | Évite le spam de notifications |
| **Journal SQLite** | Tous les événements `triggered`/`cleared` persistés via `rusqlite` |
| **Acquittement** | Via dashboard ou API REST `POST /api/v1/alerts/:id/acknowledge` |
| **Telegram** | Notification push à chaque déclenchement/effacement, selon le routage |
| **Routage** | Silences, inhibitions, routes par étiquettes, groupement, rappels ; récepteurs Telegram et MQTT ; sans configuration, tout part sur Telegram ([§14.8](#148-routage-des-notifications)) |
| **Source SmartShunt** | Courant Victron SmartShunt prioritaire sur courant BMS interne pour la règle `high_current` |
| **Règles PromQL** | Déclarées dans un fichier, relues sans redémarrage ; mode observation (sans notification) |
| **État persisté** | Alertes déclenchées et cooldowns relus au démarrage (table `alert_state`) : le redémarrage quotidien ne renvoie pas une alerte déjà notifiée |
| **Série `alerts_firing`** | 1 tant qu'une alerte est déclenchée, 0 à l'effacement — lisible dans Grafana et par PromQL |

---

## 2. Architecture

### 2.1 Flux de données

```
BmsSnapshot (canal mpsc dédié, rempli par AppState::on_snapshot)
        │
        ▼
run_alert_engine()          ← tâche Tokio background
        │  lit shunt_current_a depuis AppState.venus_smartshunt
        │
        ▼
AlertEngine::evaluate()     ← évalue chaque règle native sur le BMS du snapshot
        │
        ├─ RuleState (en mémoire, HashMap keyed sur (bms_address, rule_id))
        │     ├─ active, active_since_ms, value
        │     ├─ last_notified_ms                 ← cooldown
        │     └─ pending_since: Option<Instant>   ← timer "for:" (non persisté)
        │
        ├─ SQLite alert_events                    ← journal
        ├─ SQLite alert_state                     ← état relu au démarrage
        └─ routage des notifications (§14.8)      → Telegram, MQTT

run_promql_alerts()         ← tâche Tokio background, toutes les interval_secs (15 s)
        │
        ├─ évalue les règles PromQL du fichier sur redb (spawn_blocking)
        ├─ SQLite alert_events (origin = 'promql') + alert_state
        ├─ routage des notifications si notify = true
        └─ écrit alerts_firing{…} pour toutes les alertes déclenchées (natives et PromQL)

run_alert_router()          ← tâche Tokio background, toutes les 2 s
        │
        └─ groupes échus, fins de silence ou d'inhibition, rappels → Telegram, MQTT
```

La boucle native reçoit chaque snapshot par un canal `mpsc` dédié (capacité 64), et non par le
broadcast WebSocket. Pour chaque snapshot, elle lit le courant SmartShunt depuis
`AppState.venus_smartshunt_get()`, puis appelle `engine.evaluate()`.

### 2.2 Partage entre évaluation et API REST

`Arc<AlertEngine>` est partagé entre :
- la tâche background `run_alert_engine` (évaluation continue)
- `AppState.alert_engine` (accès API REST via `spawn_blocking`, car `rusqlite` est synchrone)

L'état en mémoire (`HashMap<(u8, &'static str), RuleState>`) est protégé par un `Mutex` standard.
L'état des règles PromQL (`PromqlRules` : fichier chargé, instances, erreurs) a son propre `Mutex`,
de même que la connexion SQLite.

---

## 3. Les 9 règles actives

### 3.1 Règles cellule BMS

| ID | Description | Sévérité | Source champ | Seuil trigger | Seuil clear | Durée min | Cooldown |
|----|-------------|----------|--------------|---------------|-------------|-----------|----------|
| `cell_ovp` | Sur-tension cellule | Critical | `snap.system.max_cell_voltage` | > 3.60 V | < 3.55 V (−50 mV) | immédiat | 5 min |
| `cell_uvp` | Sous-tension cellule | Critical | `snap.system.min_cell_voltage` | < 2.90 V | > 2.95 V (+50 mV) | immédiat | 5 min |
| `cell_imbalance` | Déséquilibre cellules | Warning | `snap.system.cell_delta_mv()` | > 100 mV | < 90 mV (−10 mV) | immédiat | 10 min |

### 3.2 Règles ESS niveau pack

| ID | Description | Sévérité | Source champ | Seuil trigger | Seuil clear | Durée min | Cooldown |
|----|-------------|----------|--------------|---------------|-------------|-----------|----------|
| `soc_low` | SOC bas | Warning | `snap.soc` | < 20 % | > 25 % (+5 %) | 5 min | 15 min |
| `soc_critical` | SOC critique | Critical | `snap.soc` | < 15 % | > 17 % (+2 %) | 3 min | 5 min |
| `temp_high` | Sur-température batterie | Critical | `snap.system.max_cell_temperature` | > 45 °C | < 43 °C (−2 °C) | 3 min | 5 min |
| `high_current` | Sur-courant décharge | Warning | SmartShunt¹ ou `snap.dc.current` | > 100 A | < 95 A (−5 A) | 2 min | 1 min |
| `pack_ovp` | Tension pack trop haute | Critical | `snap.dc.voltage` | > 57.0 V | < 56.5 V (−0.5 V) | 1 min | 5 min |
| `pack_uvp` | Tension pack trop basse | Critical | `snap.dc.voltage` | < 44.0 V | > 44.5 V (+0.5 V) | 1 min | 5 min |

> ¹ La règle `high_current` ne surveille que la **décharge** : courant du Victron SmartShunt en
> priorité, sinon `snap.dc.current` (courant BMS interne), compté positivement en décharge et à 0
> en charge. Ce comportement respecte la règle de priorisation des mesures Victron
> (CLAUDE.md règle 13). Le courant SmartShunt est celui de tout le parc : la règle se déclenche
> donc sur chacun des BMS (une instance par adresse).

> **Note sur les seuils de production** : les valeurs ci-dessus sont celles du `Config.toml`
> de production (`/etc/daly-bms/config.toml`). Les valeurs par défaut du code (section absente)
> diffèrent pour certaines règles — voir [§5.3](#53-valeurs-par-défaut-section-absente).

### 3.3 Source courant : SmartShunt vs BMS interne

La règle `high_current` illustre la priorité des mesures Victron sur les mesures BMS internes :

```rust
fn discharge_current_a(ctx: &AlertContext) -> f32 {
    let i = ctx.shunt_current_a.unwrap_or(ctx.snap.dc.current);
    (-i).max(0.0)
}
```

Le courant SmartShunt est lu depuis `AppState.venus_smartshunt_get().await` (cache MQTT Victron).
Sa valeur est en ampères, signée (positif = charge, négatif = décharge) ; seule la décharge est
comparée au seuil (la valeur absolue déclenchait l'alerte sur la charge solaire, > 100 A à midi).

### 3.4 Diagramme de séquence — déclenchement avec durée minimale

```
Temps →
Condition vraie :  ────────────────────────────────────────────────────
                   t0               t0+for_secs        t0+for_secs+ε
                                    │
pending_since = t0                  │ elapsed ≥ for_secs → déclencher
                                    │ state.active = true
                                    │ state.pending_since = None
                                    │ log_event("triggered")
                                    │ Telegram ← notif

Condition redevient fausse avant t0+for_secs :
                   pending_since = None (timer réinitialisé)
                   ← pas de déclenchement

Règles sans durée minimale (cell_ovp, cell_uvp, cell_imbalance) :
                   déclenche dès t0 (min_duration = None)
```

---

## 4. Hysteresis et cooldown

### 4.1 Principe général

L'hysteresis évite le flapping (oscillation rapide déclenchement/effacement) autour du seuil.
Le seuil de **déclenchement** (`trigger`) et le seuil de **réarmement** (`clear`) sont distincts :

- Pour se **déclencher** : la valeur doit franchir le seuil trigger.
- Pour s'**effacer** : la valeur doit repasser du côté opposé avec une marge définie (hysteresis).

Exemple pour `cell_ovp` :
- Déclenchement : `max_cell_voltage > 3.60 V`
- Effacement : `max_cell_voltage < 3.55 V` (hysteresis 50 mV)

Le **cooldown** contrôle la fréquence des notifications Telegram : une règle qui se déclenche de
nouveau moins d'un cooldown après la dernière notification est journalisée et marquée active, mais
n'est pas notifiée. L'état `active` et le journal SQLite ne sont pas affectés par le cooldown.

### 4.2 Tableau récapitulatif hysteresis et cooldown par règle

| Règle | Seuil trigger | Hysteresis seuil clear | Cooldown notif |
|-------|---------------|------------------------|----------------|
| `cell_ovp` | > 3.60 V | −50 mV (< 3.55 V) | 5 min |
| `cell_uvp` | < 2.90 V | +50 mV (> 2.95 V) | 5 min |
| `cell_imbalance` | > 100 mV | −10 mV (< 90 mV) | 10 min |
| `soc_low` | < 20 % | +5 % (> 25 %) | 15 min |
| `soc_critical` | < 15 % | +2 % (> 17 %) | 5 min |
| `temp_high` | > 45 °C | −2 °C (< 43 °C) | 5 min |
| `high_current` | > 100 A | −5 A (< 95 A) | 1 min |
| `pack_ovp` | > 57.0 V | −0.5 V (< 56.5 V) | 5 min |
| `pack_uvp` | < 44.0 V | +0.5 V (> 44.5 V) | 5 min |

---

## 5. Configuration

### 5.1 Section `[alerts]` dans Config.toml

```toml
[alerts]
# Chemin de la base SQLite pour journal des alertes.
# Laisser vide pour désactiver complètement les alertes.
db_path = "/var/lib/daly-bms/alerts.db"

# Intervalle d'évaluation des règles (secondes)
check_interval_sec = 1.0

# Telegram (optionnel)
telegram_token   = ""
telegram_chat_id = ""

# Fichier des règles d'alerte PromQL (§14). Défaut : /etc/daly-bms/alert-rules.toml.
# Importé comme version n°1 au premier démarrage, puis seulement par « Relire le fichier »
# (§14.7). Chemin vide : évaluation PromQL désactivée.
# rules_file = "/etc/daly-bms/alert-rules.toml"

# Email SMTP (optionnel)
smtp_host     = ""
smtp_port     = 587
smtp_username = ""
smtp_password = ""
smtp_from     = "dalybms@santuario.local"
smtp_to       = "admin@santuario.local"

# Durées minimales "for:" avant déclenchement (secondes).
# 0 = déclencher immédiatement (comportement legacy).
soc_critical_for_secs = 180   # 3 minutes
soc_low_for_secs      = 300   # 5 minutes
temp_high_for_secs    = 180   # 3 minutes
current_high_for_secs = 120   # 2 minutes
voltage_for_secs      = 60    # 1 minute
```

### 5.2 Section `[alerts.thresholds]`

```toml
# Seuils d'alertes logicielles (indépendants des seuils hardware BMS)
[alerts.thresholds]
cell_ovp_v           = 3.60
cell_uvp_v           = 2.90
cell_delta_mv        = 100
soc_low_percent      = 20.0
soc_critical_percent = 15.0   # SOC critique ESS (valeur de production)
temp_high_c          = 45.0
current_high_a       = 100.0  # Courant décharge max via SmartShunt
pack_ovp_v           = 57.0   # Tension pack trop haute (V)
pack_uvp_v           = 44.0   # Tension pack trop basse (V)
```

### 5.3 Valeurs par défaut (section absente)

Si la section `[alerts]` ou `[alerts.thresholds]` est absente de `Config.toml`, les valeurs
suivantes sont utilisées (définies dans `config.rs`, constantes préfixées `DEFAULT_`) :

| Champ | Défaut code | Valeur production | Unité |
|-------|-------------|-------------------|-------|
| `cell_ovp_v` | 3.60 | 3.60 | V |
| `cell_uvp_v` | 2.90 | 2.90 | V |
| `cell_delta_mv` | 100.0 | 100 | mV |
| `soc_low_percent` | 20.0 | 20.0 | % |
| `soc_critical_percent` | **10.0** | **15.0** | % |
| `temp_high_c` | 45.0 | 45.0 | °C |
| `current_high_a` | **80.0** | **100.0** | A |
| `pack_ovp_v` | 57.0 | 57.0 | V |
| `pack_uvp_v` | 44.0 | 44.0 | V |
| `*_for_secs` | 0 | (voir §5.1) | s (immédiat) |

> **Divergence notable** : deux seuils divergent entre les défauts code et la configuration de
> production :
> - `soc_critical_percent` : défaut code = **10.0 %**, production = **15.0 %** (aligné avec la
>   stratégie ESS ; la valeur 10.0 % correspond à l'ancienne configuration vmalert).
> - `current_high_a` : défaut code = **80.0 A** (BMS seul), production = **100.0 A** (SmartShunt).
>
> La valeur `current_high_a = 100.0 A` de production est volontaire : le SmartShunt mesure le
> courant total batterie (plus précis que le courant interne BMS), ce qui justifie un seuil plus
> élevé.

> **Divergence avec Readme.md** : le Readme.md mentionne les seuils suivants dans sa table
> « Alertes configurables » :
> - `soc_critical < 10%` / hysteresis `+2%`
> - `high_current > 80 A` / hysteresis `−5 A`
>
> Ces valeurs correspondent aux **défauts code** (avant configuration de production), non aux
> valeurs actives dans `Config.toml`. La configuration de production (`/etc/daly-bms/config.toml`)
> fait autorité : `soc_critical = 15 %`, `current_high_a = 100 A`.

### 5.4 Désactivation

Pour désactiver complètement l'AlertEngine, laisser `db_path` vide :

```toml
[alerts]
db_path = ""
```

Le service démarre normalement ; les routes API retournent `503 Service Unavailable`.
Le dashboard `/dashboard/alerts` affiche le message « AlertEngine désactivé ».

Pour désactiver seulement les règles PromQL, mettre `rules_file = ""` dans `[alerts]` puis
redémarrer : supprimer le fichier ne suffit plus dès qu'une version existe (§14.7).

---

## 6. Persistance SQLite

La base SQLite est ouverte via `rusqlite` à l'initialisation du moteur. Le chemin est configurable
(`db_path`). Le répertoire parent est créé automatiquement par `main.rs` si absent.

### 6.1 Schéma `alert_events`

```sql
CREATE TABLE IF NOT EXISTS alert_events (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    bms_address     INTEGER NOT NULL,
    rule_id         TEXT    NOT NULL,
    description     TEXT    NOT NULL DEFAULT '',
    severity        TEXT    NOT NULL DEFAULT 'warning',
    event           TEXT    NOT NULL,          -- 'triggered' | 'cleared'
    value           REAL    NOT NULL,
    timestamp       TEXT    NOT NULL,          -- datetime('now') UTC
    acknowledged    INTEGER NOT NULL DEFAULT 0,
    acknowledged_at TEXT,                      -- NULL si non acquittée
    origin          TEXT    NOT NULL DEFAULT 'bms',  -- 'bms' (natives) | 'promql'
    labels          TEXT    NOT NULL DEFAULT ''      -- étiquettes de l'instance (objet JSON)
);
```

`bms_address` vaut 0 pour une règle PromQL ; ses étiquettes (`{"bms_id":"0x01"}`,
`{"source":"tasmota_3"}`…) sont dans `labels`. Les événements natifs portent aussi
`{"bms_id":"0x01"}`. Chaque déclenchement est journalisé, cooldown ou pas.

### 6.1 bis Table `alert_state`

État courant de chaque instance d'alerte, écrit à chaque changement et relu au démarrage :

```sql
CREATE TABLE IF NOT EXISTS alert_state (
    rule_id          TEXT    NOT NULL,
    instance         TEXT    NOT NULL,   -- étiquettes (objet JSON)
    origin           TEXT    NOT NULL,   -- 'bms' | 'promql'
    phase            TEXT    NOT NULL,   -- 'firing' | 'pending' | 'inactive'
    since_ms         INTEGER NOT NULL DEFAULT 0,
    last_notified_ms INTEGER,            -- cooldown
    value            REAL    NOT NULL DEFAULT 0,
    PRIMARY KEY (rule_id, instance)
);
```

Au démarrage : une alerte `firing` reste déclenchée sans nouvelle notification (son effacement
sera notifié), une attente `pending` repart de zéro, le cooldown est conservé. Une ligne PromQL
dont la règle a disparu du fichier est supprimée ; une instance PromQL effacée est oubliée une
fois son cooldown écoulé.

### 6.1 ter Table `alert_rule_versions`

Versions des règles PromQL (§14.7) : `id` (croissant), `saved_at_ms`, `origin` (`fichier`,
`editeur`, `restauration`), `note`, `rule_count`, `toml` (texte complet). La dernière ligne est
la version en vigueur ; les 200 dernières sont conservées. Table créée au démarrage si absente.

### 6.1 quater Table `alert_silences`

Silences des notifications (§14.9), hors versions :

```sql
CREATE TABLE IF NOT EXISTS alert_silences (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    created_ms INTEGER NOT NULL,
    starts_ms  INTEGER NOT NULL,
    ends_ms    INTEGER NOT NULL,   -- fin prévue, ou instant de la levée
    matchers   TEXT    NOT NULL,   -- filtres (tableau JSON)
    comment    TEXT    NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_alert_silences_ends ON alert_silences(ends_ms);
```

Relue au démarrage (silences en cours ou à venir) ; les silences terminés depuis plus de 30 jours
sont supprimés à ce moment.

### 6.2 Index

```sql
CREATE INDEX IF NOT EXISTS idx_alert_ts
    ON alert_events(timestamp);
CREATE INDEX IF NOT EXISTS idx_alert_bms_rule
    ON alert_events(bms_address, rule_id);
CREATE INDEX IF NOT EXISTS idx_alert_event
    ON alert_events(event);
CREATE INDEX IF NOT EXISTS idx_alert_ack
    ON alert_events(acknowledged);
CREATE INDEX IF NOT EXISTS idx_alert_origin
    ON alert_events(origin);
```

### 6.3 Migration backward-compatible

Au démarrage, `init_db()` tente silencieusement d'ajouter les colonnes absentes sur une base
existante. Les erreurs `duplicate column` sont ignorées — une base ancienne est migrée sans perte
de données :

```sql
ALTER TABLE alert_events ADD COLUMN description     TEXT    NOT NULL DEFAULT '';
ALTER TABLE alert_events ADD COLUMN severity        TEXT    NOT NULL DEFAULT 'warning';
ALTER TABLE alert_events ADD COLUMN acknowledged    INTEGER NOT NULL DEFAULT 0;
ALTER TABLE alert_events ADD COLUMN acknowledged_at TEXT;
ALTER TABLE alert_events ADD COLUMN origin          TEXT    NOT NULL DEFAULT 'bms';
ALTER TABLE alert_events ADD COLUMN labels          TEXT    NOT NULL DEFAULT '';
```

Cette approche garantit la compatibilité avec les bases créées avant l'ajout des colonnes
`description`, `severity`, `acknowledged`, `origin` et `labels` (événements anciens : origine
`bms`, étiquettes vides).

---

## 7. Notifications Telegram

### 7.1 Activation

Renseigner `telegram_token` et `telegram_chat_id` dans la section `[alerts]` de `Config.toml` :

```toml
telegram_token   = "<votre-token-bot>"
telegram_chat_id = "<votre-chat-id>"
```

Si l'un des deux champs est vide, la notification Telegram est silencieusement ignorée (le journal
SQLite est toujours mis à jour).

Telegram est le récepteur `telegram` du routage (§14.8). Sans section `[routing]`, toute
notification due y part immédiatement, au format ci-dessous.

### 7.2 Format des messages

Message de déclenchement :

```
🔴 Alerte DÉCLENCHÉE — BMS 0x01
Règle : SOC critique
Valeur : 13.50
Sévérité : critical
```

Message d'effacement :

```
✅ Alerte EFFACÉE — BMS 0x01
Règle : SOC critique
Valeur : 0.00
Sévérité : critical
```

Rappel d'une alerte toujours déclenchée (route avec `repeat_secs`, §14.8) :

```
🔁 Alerte TOUJOURS DÉCLENCHÉE (rappel) — BMS 0x02
Règle : Déséquilibre cellules
Valeur : 72.00
Sévérité : warning
Depuis : 15/12 08:56
```

Un déclenchement retenu par un silence ou une inhibition, puis envoyé à sa fin, porte
« 🔴 Alerte DÉCLENCHÉE (silence ou inhibition terminé) ».

Message groupé (route avec `group_wait_secs`) : une ligne par alerte, 30 lignes au plus.

```
🔴 3 alertes DÉCLENCHÉE — Sur-tension cellule
Sévérité : critical
• BMS 0x01 : 3.62
• BMS 0x02 : 3.61
• BMS 0x03 : 3.63
```

Un groupe qui mêle plusieurs règles ou types commence par « 🔔 N notifications d'alerte », puis
une ligne par notification avec son type.

Le message est envoyé via l'API Telegram Bot (`https://api.telegram.org/bot{token}/sendMessage`)
avec `parse_mode: "HTML"`. L'adresse BMS est affichée en hexadécimal (ex. `0x01`).

### 7.3 Cooldown et anti-spam

Les notifications respectent le cooldown défini par règle (voir [§4.2](#42-tableau-récapitulatif-hysteresis-et-cooldown-par-règle)).
L'instant de la dernière notification est conservé dans `RuleState.last_notified_ms` et dans la
table `alert_state` : il survit au redémarrage quotidien du service. Le journal SQLite n'est pas
affecté par le cooldown : tous les événements sont journalisés, notifiés ou non. Silences et
inhibitions (§14.8, §14.9) retiennent aussi des notifications, sans effet sur le journal.

### 7.4 Bilan quotidien

Chaque jour à `daily_report_time` (heure locale du Pi5, `"23:55"` par défaut, `""` = désactivé),
`daly-bms-server` envoie sur le même Telegram un bilan de minuit à l'heure d'envoi
(`bridges/daily_report.rs`). L'heure locale est celle du fuseau du système (Europe/Paris) :
l'envoi reste à 23:55 en heure d'été comme en heure d'hiver ; le jour d'un changement d'heure,
la période couverte fait 22 h 55 (dernier dimanche de mars) ou 24 h 55 (dernier dimanche
d'octobre). Un redémarrage du service pendant la minute d'envoi fait manquer le bilan du jour.

```
📊 Bilan du vendredi 4 décembre (00:00 → 23:55)

☀️ Production : 9,5 kWh · pic 6 352 W à 10:49
🏠 Consommation : ≈ 7,8 kWh · pic 4 820 W à 19:32
🔋 Batterie : 85 % à 23:55 · min 62 % à 06:15 · max 98 % à 14:30
```

| Ligne | Source (metrics-store, un point toutes les 5 s) |
|-------|-------------------------------------------------|
| Production, énergie | max de `solar_yield_kwh` : compteurs journaliers Victron (MPPT + micro-onduleurs), remis à zéro chaque soir entre 21 h et 22 h : le maximum de la journée reste celui d’avant la remise à zéro |
| Production, pic | max de `solar_total_w` |
| Consommation | `house_power_w` = charges AC des deux réseaux (`system/0/Ac/ConsumptionOnOutput`), la « Maison » de la Visualisation ; énergie ≈ intégration, trous de plus de 60 s exclus ; « mesurée sur N % de la période » si moins de 90 % est couvert |
| Batterie | `venus_shunt_soc_percent` (SOC système, SmartShunt) |
| Automatismes | section de home-rules, `GET {daily_report_home_rules_url}/api/bilan?debut=…&fin=…` sur la même période (`"http://127.0.0.1:8092"` par défaut, `""` = pas de section) : décisions publiées et écarts des règles prioritaires, commandes envoyées (objets indisponibles, refus), messages, erreurs, alertes, verdict des brouillons de l'IA ; home-rules injoignable : « bilan indisponible » |

Exemple de section :

```
🤖 Automatismes : 11 actifs, 6 en observation
· chauffe-eau : 12 décisions publiées, 1 écart sur 96 comparaisons
· shorai-31 : 8 décisions publiées, 0 écart sur 40 comparaisons
· Commandes : 14 envoyées, 3 déjà dans l'état demandé
· Messages : 1 envoyé
· Brouillons : prêts à activer : piles-faibles ; pas encore déclenchés : molette-b2-canal1
```

Une valeur absente s'affiche « données indisponibles ». Trois essais à 5 min d'intervalle si
Telegram ne répond pas. Un redémarrage du service pendant la minute d'envoi fait manquer le
bilan du jour.

- `GET /api/v1/alerts/daily-report` : aperçu du bilan de minuit à maintenant, sans envoi.
- `POST /api/v1/alerts/daily-report/send` : envoie ce bilan tout de suite (test).

---

## 8. Notifications SMTP (email)

### 8.1 Configuration

Les champs SMTP sont présents dans `AlertsConfig` et dans `Config.toml` :

```toml
smtp_host     = ""
smtp_port     = 587
smtp_username = ""
smtp_password = ""
smtp_from     = "dalybms@santuario.local"
smtp_to       = "admin@santuario.local"
```

### 8.2 Statut d'implémentation

> **Note d'implémentation** : le fichier source `bridges/alerts.rs` porte le commentaire
> « notifications Telegram/SMTP » en en-tête de module, et les champs SMTP sont déclarés dans
> `AlertsConfig`. Cependant, la fonction d'envoi SMTP n'est **pas encore implémentée** dans le
> code actuel (seule `send_telegram()` est présente). Les champs SMTP sont disponibles pour une
> implémentation future. En production, seules les notifications Telegram et le journal SQLite
> sont actifs.

---

## 9. API REST alertes

Toutes les routes nécessitent que `db_path` soit configuré (AlertEngine actif).
Si l'AlertEngine est désactivé, toutes les routes retournent `503 Service Unavailable`.

### 9.1 `GET /api/v1/alerts/list`

Liste les événements d'alerte avec pagination et filtres optionnels.

**Paramètres de requête :**

| Param | Type | Défaut | Description |
|-------|------|--------|-------------|
| `limit` | usize | 100 | Nombre max d'événements retournés (maximum : 500) |
| `offset` | usize | 0 | Décalage pour la pagination |
| `severity` | string | — | Filtrer par sévérité : `critical` ou `warning` |
| `active` | bool | false | `true` = événements `triggered` seulement (déclenchements) |
| `origin` | string | — | Filtrer par origine : `bms` (règles natives) ou `promql` |

**Exemple de requête :**

```
GET /api/v1/alerts/list?limit=50&offset=0&severity=critical&active=true
```

**Réponse (200 OK) :**

```json
{
  "total": 42,
  "events": [
    {
      "id": 17,
      "bms_address": 1,
      "rule_id": "soc_critical",
      "description": "SOC critique",
      "severity": "critical",
      "event": "triggered",
      "value": 13.5,
      "timestamp": "2026-05-01 14:32:11",
      "acknowledged": false,
      "acknowledged_at": null,
      "origin": "bms",
      "labels": "{\"bms_id\":\"0x01\"}"
    }
  ]
}
```

**Tri** : anti-chronologique (`ORDER BY timestamp DESC, id DESC`). `timestamp` est en UTC.

### 9.2 `GET /api/v1/alerts/stats`

Retourne les compteurs agrégés du journal, toutes origines ou une seule
(`?origin=bms` ou `?origin=promql`).

**Réponse (200 OK) :**

```json
{
  "total": 142,
  "triggered": 3,
  "cleared": 139,
  "critical": 78,
  "warning": 64,
  "unacknowledged": 2
}
```

**Détail des compteurs :**

| Champ | Description |
|-------|-------------|
| `total` | Nombre total d'événements dans la base |
| `triggered` | Événements de type `triggered` (déclenchements) |
| `cleared` | Événements de type `cleared` (effacements) |
| `critical` | Événements de sévérité `critical` |
| `warning` | Événements de sévérité `warning` |
| `unacknowledged` | Événements `triggered` non acquittés (`acknowledged = 0`) |

### 9.3 `POST /api/v1/alerts/:id/acknowledge`

Acquitte l'alerte identifiée par son `id` SQLite. Met à jour `acknowledged = 1` et
`acknowledged_at = datetime('now')` UTC.

**Réponses :**
- `200 OK` — alerte acquittée avec succès.
- `404 Not Found` — aucun enregistrement avec cet `id`.
- `503 Service Unavailable` — AlertEngine désactivé.

Les routes des règles (`GET /api/v1/alerts/rules`, `POST /api/v1/alerts/rules/reload`) sont
décrites au [§14.6](#146-api-des-règles).

### 9.4 Comportement si AlertEngine désactivé

```rust
let engine = state.alert_engine.as_ref()
    .ok_or(StatusCode::SERVICE_UNAVAILABLE)?
    .clone();
```

Toutes les routes API vérifient la présence du moteur avant d'appeler SQLite.
Le pattern `spawn_blocking` est utilisé car `rusqlite` est synchrone :

```rust
let result = spawn_blocking(move || engine.query_events(limit, offset, only_active, severity, origin))
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
```

---

## 10. Dashboard web `/dashboard/alerts`

URL : `http://<Pi5>:8080/dashboard/alerts`. Lien dans la sidebar : **Alertes** (section Système,
icône cloche). L'ancienne adresse `/dashboard/alerts/graph` redirige vers cette page.

**En-tête** : heure du dernier rafraîchissement ; badge d'après l'état courant des règles (rouge :
N alerte(s) déclenchée(s), dont celles des règles PromQL en observation ; vert : aucune) ; mode des
règles PromQL (observation, notifications actives, désactivées) ; intervalle et dernière évaluation.

La page a quatre onglets : Graphe (sans fragment), En cours (`#encours`), Indicateurs
(`#indicateurs`) et Journal (`#journal`). La barre de navigation commune (groupe Alarmes)
ouvre chacun d'eux ; sa pastille donne le nombre d'alarmes à traiter.

### Onglet « Graphe » (principal)

Les règles en nœuds, en lecture et en édition. React 18 et ReactFlow 11 sont embarqués dans le
binaire (`/static/vendor/`, provenance dans `static/vendor/README.md`) : la page ne charge aucune
bibliothèque depuis Internet.

- **Barre du haut** : version des règles PromQL et du routage en vigueur (numéro, date, origine,
  note), « Modifier les règles », « Relire le fichier ».
- **Liste** : entrée « routage » (groupe Notifications, avec le nombre de silences actifs), règles
  PromQL puis les 9 règles natives, avec leur état (inactive, en attente, déclenchée, erreur) et
  une recherche par identifiant ou description.
- **Graphe** : la règle choisie en nœuds reliés : métrique (et filtre), opération éventuelle
  (−x), seuil (seuil de retour, durée minimale), alerte (gravité, délai entre notifications),
  sorties (journal, `alerts_firing`, notifications selon le routage ou coupées en observation). Une
  expression qui ne se découpe pas en métrique et filtre s'affiche en un seul nœud
  « expression PromQL ». Un clic sur un nœud, ou sur son nom au-dessus des propriétés, affiche ses
  propriétés.
- **Valeurs en direct** : valeur actuelle de chaque série (`GET /api/v1/query` sur l'expression)
  et état d'après l'AlertEngine. Pour une règle native, les valeurs viennent de l'expression
  PromQL qui lit la même donnée (`condition.expr`, §14.6) ; l'état reste celui du moteur natif.
- **Définition TOML / Versions** : texte de la version en vigueur ; historique des versions
  (§14.7) avec « Voir » et « Restaurer ».
- Rafraîchissement à chaque intervalle d'évaluation (`interval_secs`, 5 s au moins) ; la règle
  choisie est gardée dans l'adresse (`#promql:pq_soc_low`, `#bms:soc_low`, `#routage`). Un
  changement d'adresse sans rechargement (lien, précédent/suivant) change la sélection et,
  pour `#journal`, l'onglet.

**Vue « routage »** (entrée « routage » de la liste, §14.8) :

- **Graphe** : notifications → silences → inhibitions → routes (dans l'ordre) et route par
  défaut → récepteurs Telegram et MQTT, avec les compteurs du moment (alertes déclenchées,
  silences actifs, alertes couvertes ou inhibées). Un clic sur un nœud affiche ses propriétés.
- **Essayer le routage** : une règle, un BMS, d'autres étiquettes → silence ou inhibition qui
  retiendrait la notification, routes et récepteurs ; le chemin est surligné dans le graphe
  (arrêt en rouge). En édition, l'essai porte sur le brouillon. N'envoie rien.
- **Alertes déclenchées** : chemin des notifications de chacune ; « Chemin » (essai sur cette
  alerte) ; « Silence 2 h » (silence sur la règle et les étiquettes de cette alerte, après
  confirmation).
- **Silences** (§14.9) : en cours et terminés depuis 7 jours, alertes couvertes, « Lever » ;
  « Nouveau silence » : règle, BMS, gravité, autres filtres, durée (15 min à 30 jours),
  commentaire. Effet immédiat, hors édition et hors versions.
- **Décisions du routage** : groupes en attente, 50 dernières décisions (envoyée, groupée,
  retenue, non envoyée, rappel).

**Édition** (« Modifier les règles ») : un brouillon des règles PromQL ; rien n'est appliqué avant
« Enregistrer et appliquer ».

| Nœud | Champs |
|------|--------|
| Métrique | Constructeur : métrique (suggestions tirées de `/api/v1/label/__name__/values`), filtre de séries (`bms_id="0x01"`), changement de signe (−x) ; ou expression libre |
| Seuil | Condition (au-dessus, en dessous, toute série renvoyée), seuil, seuil de retour, durée minimale ; phrase de synthèse |
| Alerte | Identifiant, description, gravité, délai entre notifications |
| Sorties | Lecture seule ; les notifications suivent le réglage global « Notifications » et le routage |
| Routage : route | Nom, filtres (un par ligne), récepteurs, attente et étiquettes de groupement, rappel, effacements envoyés, continuer ; monter, descendre, supprimer |
| Routage : inhibitions | Source, cible (filtres), étiquettes égales ; ajouter, supprimer |
| Routage : par défaut | Récepteurs des notifications qu'aucune route ne prend |

- Réglages globaux dans la barre d'édition : intervalle d'évaluation, notifications des règles
  PromQL (`notify`). Activer les notifications demande une confirmation à l'enregistrement.
- « + Route » et « + Inhibition » dans l'en-tête de la vue « routage ». Le routage est enregistré
  avec les règles, dans la même version ; un changement de routage demande une confirmation à
  l'enregistrement. Un enregistrement des seules règles renvoie le routage en vigueur tel quel.
- Nouvelle règle, dupliquer, supprimer. Les règles natives restent en lecture seule (seuils dans
  `config.toml`).
- Validation à chaque modification : saisie (nombres, identifiant) dans le navigateur, puis
  `POST /api/v1/alerts/rules/validate`, qui applique la validation de l'enregistrement (§14.1).
  Les erreurs s'affichent sous la règle et en rouge sur le nœud concerné ; l'enregistrement reste
  bloqué tant qu'il y en a.
- Pendant l'édition, « Valeurs en direct » interroge l'expression du brouillon ; la colonne
  « Brouillon » indique quelles séries déclencheraient avec le seuil modifié.
- Barre d'édition : résumé des changements (nouvelles, modifiées, supprimées, réglages globaux,
  routage), note de version, « Enregistrer et appliquer », « Annuler les modifications ». Quitter la page
  avec un brouillon modifié demande une confirmation.
- Changer l'identifiant d'une règle la traite comme une nouvelle règle : son état et ses
  instances repartent de zéro.

### Onglet « En cours » (`#encours`)

Le cycle de vie ISA-18.2 des alarmes ([§14.11](#1411-cycle-de-vie-isa-182)) :

- **Compteurs** : à traiter (actives non acquittées et revenues non acquittées, hors
  sommeil), dont critiques, puis chaque état, les alarmes masquées par une cause racine et
  les silences actifs. L'onglet porte le nombre d'alarmes à traiter.
- **Liste** : une ligne par alarme active ou revenue sans acquittement, la plus urgente
  d'abord (active non acquittée, revenue non acquittée, active acquittée, en sommeil ; puis
  critique avant avertissement). Barre de priorité (critique, avertissement), état, règle et
  étiquettes, « Masquée par » quand une inhibition du routage la couvre, début, valeur.
- **Actions** : « Acquitter » (tous les déclenchements non acquittés de l'alarme),
  « Mettre en sommeil… » (durée de 30 min à 7 jours, motif obligatoire), « Réveiller » (lève
  le silence qui l'endort), « Acquitter les alarmes revenues » (pas les actives).
- **Maintenance…** : filtres d'étiquettes (un par ligne, ex. `bms_id="0x02"`), durée et motif
  obligatoire ; toutes les alarmes couvertes sont mises en sommeil (silence du routage).
- Rafraîchissement toutes les 15 s tant que l'onglet est affiché.

### Onglet « Indicateurs » (`#indicateurs`)

Charge d'alarmes sur 7, 30 ou 90 jours : déclenchements et moyenne par jour (cible 144, une
alarme par 10 minutes), pointe en 10 minutes et avalanches (plus de 10 en 10 minutes),
alarmes permanentes (actives depuis plus de 24 h), battantes (3 déclenchements ou plus en
1 minute), part acquittée et délai médian d'acquittement ; barres par jour (critiques et
avertissements) ; top 10, battantes et permanentes. Une valeur hors cible est en orange.

### Onglet « Journal » (`#journal`)

- **Stats bar** (4 tuiles, selon le filtre d'origine) : déclenchements (total du journal),
  non acquittées, critiques (total), total journalisés.
- **Filtres** : sévérité, statut (tous / déclenchements seulement), origine (règles BMS natives,
  règles PromQL), « Réinitialiser », « Rafraîchir ».
- **Liste paginée** (50 événements/page), anti-chronologique, bouton **Acquitter** par
  déclenchement non acquitté.
- Rafraîchissement toutes les 30 s tant que l'onglet est affiché.

**État désactivé** : si `alerts.db_path` est vide dans `Config.toml`, la page affiche un encart
« AlertEngine désactivé », sans onglets.

Les templates Askama sont compilés dans le binaire (`templates/alerts.html`, qui inclut
`templates/alerts_routing.js`, `templates/alerts_editor.js` et `templates/alerts_isa.js`). Tout changement de template
nécessite `make build-arm` et un redéploiement du binaire. Ces fichiers passent par Askama :
jamais deux accolades ouvrantes de suite, ni une accolade ouvrante suivie de `%` ou `#`, dans le
JavaScript ou le CSS.

---

## 11. Intégration dans le code source

### 11.1 `main.rs` — création et démarrage

```rust
let alert_engine = if !config.alerts.db_path.is_empty() {
    // crée le répertoire parent, puis :
    match alerts::AlertEngine::new(config.alerts.clone()) {   // relit alert_state + rules_file
        Ok(e)  => Some(e),
        Err(e) => { warn!(...); None }
    }
} else { None };

// canal mpsc dédié (64) → AppState::new(config, log_buffer, alert_engine, alert_tx, None)

spawn_critical(alerts::run_alert_engine(state, engine, rx));             // règles natives
spawn_critical(alerts_promql::run_promql_alerts(state, engine));         // PromQL + alerts_firing
```

Si la création de l'AlertEngine échoue (ex. SQLite inaccessible), le serveur démarre malgré tout
avec `alert_engine = None` (dégradation gracieuse). Un fichier de règles PromQL absent ou invalide
ne fait jamais échouer la création : l'évaluation PromQL est alors désactivée et l'erreur affichée
dans l'état des règles. `--check-config` valide aussi ce fichier (sortie en erreur s'il est
invalide).

### 11.2 `state.rs` — champ AppState

```rust
pub alert_engine: Option<Arc<AlertEngine>>,
```

### 11.3 API — pattern `spawn_blocking`

`rusqlite` est une bibliothèque synchrone (bloquante). Toutes les opérations SQLite depuis les
handlers Axum (async) passent par `spawn_blocking` pour ne pas bloquer le runtime Tokio :

```rust
let engine = state.alert_engine.as_ref().ok_or(StatusCode::SERVICE_UNAVAILABLE)?.clone();
let result = spawn_blocking(move || engine.query_events(limit, offset, only_active, severity))
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)??;
```

### 11.4 Tâche background `run_alert_engine`

```rust
pub async fn run_alert_engine(state: AppState, engine: Arc<AlertEngine>, mut rx: mpsc::Receiver<BmsSnapshot>) {
    while let Some(snap) = rx.recv().await {
        let shunt_current_a = state.venus_smartshunt_get().await.and_then(|s| s.current_a);
        engine.evaluate(&snap, shunt_current_a).await;
    }
}
```

Le `Sender` détenu par `AppState` vit aussi longtemps que le process : la boucle est infinie et
lancée par `spawn_critical` (sa fin arrêterait le process, relancé par systemd).

---

## 12. Ajouter ou modifier une règle

Toutes les règles sont définies dans la fonction `build_rules()` dans
`crates/daly-bms-server/src/bridges/alerts.rs`.

### 12.1 Structure d'une `AlertRule`

```rust
AlertRule {
    id:           "ma_regle",           // identifiant unique, snake_case
    description:  "Description lisible", // affiché dans le dashboard et les notifs
    severity:     Severity::Warning,    // ou Severity::Critical
    cooldown:     Duration::from_secs(300),
    min_duration: dur_opt(cfg.xxx_for_secs), // None = immédiat (0 s dans le config)
    // Affichage seulement (API, page « Règles en graphe ») : doit décrire trigger et clear.
    condition:    cond("above", t.ma_valeur, t.ma_valeur - 0.5, "V",
                       "tension du pack", "bms_voltage"),
    trigger: Box::new(|ctx| {
        // Retourner Some(valeur) si la règle doit se déclencher
        let v = ctx.snap.dc.voltage;
        if v > ctx.cfg.thresholds.ma_valeur { Some(v) } else { None }
    }),
    clear: Box::new(|ctx| {
        // Retourner true si la règle doit s'effacer (intègre l'hysteresis)
        ctx.snap.dc.voltage < ctx.cfg.thresholds.ma_valeur - 0.5
    }),
}
```

La fonction utilitaire `dur_opt(secs: u64) -> Option<Duration>` retourne `None` si `secs == 0`
(déclenchement immédiat, comportement legacy) et `Some(Duration::from_secs(secs))` sinon.

`cond(cmp, seuil, retour, unité, donnée, expr)` décrit la condition pour l'affichage : `"above"`
ou `"below"`, seuil, seuil de retour (le même calcul que la closure `clear`), unité, donnée lue,
et expression PromQL qui lit la même donnée. Elle n'intervient pas dans l'évaluation. Le test
`native_conditions_are_consistent` vérifie le côté du seuil de retour et la validité de
l'expression.

### 12.2 Contexte disponible dans les closures

| Champ | Type | Description |
|-------|------|-------------|
| `ctx.snap` | `&BmsSnapshot` | Snapshot complet du BMS |
| `ctx.snap.soc` | `f32` | SOC en % |
| `ctx.snap.dc.voltage` | `f32` | Tension pack (V) |
| `ctx.snap.dc.current` | `f32` | Courant BMS interne (A, + = charge) |
| `ctx.snap.system.max_cell_voltage` | `f32` | Tension max cellule (V) |
| `ctx.snap.system.min_cell_voltage` | `f32` | Tension min cellule (V) |
| `ctx.snap.system.max_cell_temperature` | `f32` | Température max (°C) |
| `ctx.snap.system.cell_delta_mv()` | `f32` | Delta cellules (mV) |
| `ctx.cfg.thresholds.*` | `f32` | Seuils depuis Config.toml |
| `ctx.shunt_current_a` | `Option<f32>` | Courant SmartShunt (A, signé) |

### 12.3 Ajouter un seuil configurable

1. Ajouter le champ dans `AlertThresholds` (`config.rs`) avec sa valeur par défaut.
2. Déclarer la valeur dans `Config.toml` (section `[alerts.thresholds]`).
3. Utiliser `ctx.cfg.thresholds.mon_seuil` dans la closure `trigger` ou `clear`.
4. Ajouter éventuellement un champ `mon_seuil_for_secs` dans `AlertsConfig` pour la durée
   minimale, et passer `dur_opt(cfg.mon_seuil_for_secs)` à `min_duration`.

---

## 13. Fichiers concernés

| Fichier | Rôle |
|---------|------|
| `crates/daly-bms-server/src/bridges/alerts.rs` | Moteur : `AlertEngine`, `AlertRule`, `RuleState`, `build_rules()`, `run_alert_engine()`, journal et état SQLite (`init_db()`, `persist()`, `alert_state`), règles PromQL : versions (`alert_rule_versions`, `save_promql_rules()`, `restore_promql_rules()`, `reload_promql_rules()`), rendu TOML (`render_rules()`), notification Telegram (`send_telegram()`) |
| `crates/daly-bms-server/src/bridges/alert_rules.rs` | Règles PromQL : format du fichier (section `[routing]` comprise), validation, machine d'états (`step`, `apply`) — logique pure, testée |
| `crates/daly-bms-server/src/bridges/alert_routing.rs` | Routage des notifications : configuration `[routing]`, filtres, silences, inhibitions, routes, groupement, rappels (`RouterState`), textes Telegram et charge MQTT — logique pure, testée |
| `crates/daly-bms-server/src/bridges/alerts_promql.rs` | Boucle `run_promql_alerts()` : évaluation redb, journal, notifications (routage), série `alerts_firing` |
| `crates/daly-bms-server/src/bridges/mqtt.rs` | Pont MQTT ; branche le récepteur `mqtt` du routage sur sa connexion (`set_mqtt`) |
| `contrib/alert-rules.toml` | Fichier de règles livré (modèle commenté), à copier dans `/etc/daly-bms/alert-rules.toml` |
| `crates/daly-bms-server/src/config.rs` | `AlertsConfig` (db_path, telegram, smtp, for_secs), `AlertThresholds` (9 seuils), constantes `DEFAULT_*`, `impl Default for AlertThresholds` |
| `crates/daly-bms-server/src/state.rs` | Champ `alert_engine: Option<Arc<AlertEngine>>` dans `AppState` |
| `crates/daly-bms-server/src/main.rs` | Création de l'AlertEngine, création du répertoire SQLite, `spawn_critical` des trois boucles (native, PromQL, routage), `--check-config` (règles PromQL et routage qui s'appliqueraient au démarrage) |
| `crates/daly-bms-server/src/api/alerts.rs` | Handlers REST : `list_alerts`, `get_stats`, `acknowledge_alert`, `list_rules`, `save_rules`, `validate_rules`, `reload_rules`, `list_rule_versions`, `get_rule_version`, `restore_rule_version`, `routing_status`, `preview_routing`, `list_silences`, `create_silence`, `expire_silence` |
| `crates/daly-bms-server/src/bridges/alert_simulation.rs` | Simulation d'une règle sur une période passée avec `alert_rules::apply` (épisodes, notifications, par jour) |
| `crates/daly-bms-server/src/api/mod.rs` | Routes `/api/v1/alerts/list`, `/stats`, `/:id/acknowledge`, `/rules` (GET, POST), `/rules/validate`, `/rules/simulate`, `/rules/drafts`, `/rules/reload`, `/rules/versions`, `/rules/versions/{id}`, `/rules/versions/{id}/restore`, `/routing`, `/routing/preview`, `/silences` (GET, POST), `/silences/{id}/expire` |
| `crates/daly-bms-server/src/dashboard/mod.rs` | Route `/dashboard/alerts` (rendu SSR Askama), redirection de `/dashboard/alerts/graph`, route `/static/vendor/{file}` |
| `crates/daly-bms-server/src/dashboard/vendor.rs` | Bibliothèques JavaScript embarquées (`include_bytes!`), servies avec un cache d'un an |
| `crates/daly-bms-server/static/vendor/` | React 18.3.1, ReactDOM 18.3.1, ReactFlow 11.11.4 (UMD et CSS), licences MIT, `README.md` (provenance, empreintes) |
| `crates/daly-bms-server/templates/alerts.html` | Template Askama de la page Alertes : onglets, journal, styles (compilé dans le binaire) |
| `crates/daly-bms-server/templates/alerts_editor.js` | Onglet « Graphe » : éditeur React/ReactFlow, inclus par `alerts.html` |
| `crates/daly-bms-server/templates/alerts_routing.js` | Vue « routage » de l'onglet Graphe (graphe du routage, essai, silences, décisions, édition des routes et inhibitions), incluse par `alerts.html` avant l'éditeur |
| `scripts/alerts-page-bench/` | Banc de test de la page dans Chrome sans écran, sans écriture en production (`README.md`) |
| `Config.toml` | Sections `[alerts]` et `[alerts.thresholds]` (configuration Pi5 production) |

---

## 14. Règles PromQL (fichier de règles)

Règles d'alerte déclarées en TOML (fichier de règles, puis versions modifiables depuis la page
Alertes, §14.7) au lieu d'être codées en Rust : une expression
PromQL, un seuil, une durée, une sévérité. Elles s'évaluent sur la base de métriques redb, donc sur
**toutes** les données du Pi5 (BMS, Victron, Tasmota, Shelly, ET112, fraîcheur des sources,
energy-manager…), pas seulement sur les snapshots BMS. Le moteur PromQL est celui du serveur
(sous-ensemble documenté dans [metriques-promql-reference.md](./metriques-promql-reference.md)).

### 14.1 Fichier et chargement

| Point | Comportement |
|-------|--------------|
| Emplacement | `[alerts] rules_file`, défaut `/etc/daly-bms/alert-rules.toml` ; modèle commenté : `contrib/alert-rules.toml` (aucun secret) |
| Démarrage | Dernière version enregistrée dans la base des alertes (§14.7). Aucune version : le fichier est importé comme version n°1, puis n'est plus lu au démarrage |
| Chemin vide (`rules_file = ""`) | Évaluation PromQL désactivée, édition refusée (les règles natives tournent normalement) |
| Fichier absent, aucune version | Évaluation PromQL désactivée |
| Version ou fichier invalide au démarrage | Évaluation PromQL désactivée, erreurs au journal système et dans l'état des règles ; le service démarre |
| Validation | Clés inconnues refusées ; `id` unique, `[a-z][a-z0-9_]*`, distinct des 9 règles natives ; `above` et `below` exclusifs ; `clear` ≤ `above` (ou ≥ `below`) ; `severity` = `warning` ou `critical` ; `interval_secs` entre 5 et 3600 ; expression PromQL acceptée par le moteur |
| Vérifier sans démarrer | `daly-bms-server --config /etc/daly-bms/config.toml --check-config` : décrit les règles qui s'appliqueraient au démarrage (version n°… ou fichier) ; sortie en erreur si elles sont invalides. Un fichier invalide alors que des versions existent est signalé sans bloquer |
| Prendre en compte le fichier modifié | `POST /api/v1/alerts/rules/reload` ou « Relire le fichier » (page Alertes) : le fichier devient une nouvelle version s'il diffère de la version en vigueur ; fichier refusé → 422 et règles en vigueur conservées. Modifier le fichier sans le relire n'a aucun effet, même après redémarrage |

En-tête du fichier :

```toml
interval_secs = 15   # intervalle d'évaluation (s)
notify = false       # false = observation (§14.3)
```

Une règle :

```toml
[[rule]]
id = "pq_soc_low"          # identifiant unique
description = "SOC bas"    # texte du journal et des notifications (défaut : id)
expr = "bms_soc"           # expression PromQL (vecteur instantané)
below = 20                 # ou above = … ; sans seuil : toute série renvoyée déclenche
clear = 25                 # hystérésis (optionnel)
for_secs = 300             # durée minimale (défaut 0)
severity = "warning"       # warning (défaut) | critical
cooldown_secs = 900        # délai minimal entre deux notifications (défaut 900)
observation = true         # optionnel : journal et alerts_firing, jamais de notification

[rule.brouillon]           # optionnel : règle rédigée par l'IA (santuario-mcp)
auteur = "ia"
demande = "…"              # demande de l'utilisateur
explication = "…"          # explication du modèle
cree_ms = 0                # création (ms Unix)
```

Un brouillon de l'IA est toujours ajouté en observation (`POST /api/v1/alerts/rules/drafts`).
Seul l'utilisateur l'en sort, depuis la page Alertes : la règle affiche sa demande, son
explication et un bouton « Simuler » (épisodes et notifications sur N jours) ; décocher
« Observation », puis enregistrer. La page garde `observation` et `brouillon` à chaque
enregistrement. Une règle en observation ne notifie jamais, même avec `notify = true`.

### 14.2 Sémantique d'une règle

- **Instances** : une par série renvoyée par `expr`, identifiée par ses étiquettes (sans
  `__name__`). `bms_soc` donne trois instances (`bms_id` 0x01, 0x02, 0x03).
- **Déclenchement** : `valeur > above` (ou `< below`) pendant `for_secs` d'évaluations
  successives. Sans seuil, la présence de la série suffit (la condition est dans `expr`, comme
  dans Prometheus).
- **Effacement** : `valeur < clear` (règle `above`) ou `> clear` (règle `below`) ; sans `clear`,
  dès que la condition de déclenchement n'est plus vraie. Une série **absente** du résultat
  efface l'alerte de son instance. Une valeur `NaN` ne déclenche pas une règle à seuil.
- **Erreurs** : redb pas encore ouvert, requête en échec → le cycle (ou la règle) est sauté sans
  changer l'état. Une erreur n'est jamais lue comme une absence ; elle est affichée dans l'état
  des règles.
- **Résolution** : les métriques BMS sont écrites toutes les 30 s
  (`[metrics_store] raw_write_interval_secs`), `bms_temp_max` toutes les 60 s ; une requête
  instantanée lit le dernier point des 5 dernières minutes. Une règle PromQL réagit donc jusqu'à
  « intervalle d'écriture + `interval_secs` » après la règle native correspondante, et ne voit
  pas un dépassement plus court que l'intervalle d'écriture.
- **Séries lentes** : une série écrite toutes les 5 min environ (sources d'`energy-manager`,
  comme `wh_current_temp_c`) manque parfois une minute ; la série absente efface l'instance et
  relance `for_secs`. Pour une durée longue, lisser sur une fenêtre plus longue que ces trous :
  `max_over_time(…[15m])` pour une règle `below`, `min_over_time(…[15m])` pour une règle
  `above` (la condition doit tenir sur toute la fenêtre).
- **Journal et état** : chaque transition est journalisée (`origin = 'promql'`, étiquettes dans
  `labels`) et l'état persiste dans `alert_state` (§6.1 bis).

### 14.3 Mode observation et notifications

| `notify` | Journal | `alerts_firing` | Notifications |
|----------|---------|-----------------|---------------|
| `false` (observation) | oui | oui | non (les alertes déclenchées peuvent inhiber, §14.8) |
| `true` | oui | oui | oui, selon le routage (§14.8), avec le cooldown de la règle |

Le message Telegram reprend le format natif, les étiquettes à la place de l'adresse BMS :

```
🔴 Alerte DÉCLENCHÉE — source=tasmota_3
Règle : Prise Tasmota ou Shelly muette
Valeur : 412.00
Sévérité : warning
```

### 14.4 Série `alerts_firing`

À chaque cycle (`interval_secs`), le serveur écrit dans redb, pour chaque alerte déclenchée,
**native ou PromQL** :

```
alerts_firing{rule="cell_ovp", severity="critical", origin="bms", bms_id="0x01"} 1
alerts_firing{rule="source_stale_mqtt_devices", severity="warning", origin="promql", source="tasmota_3"} 1
```

puis une fois 0 à l'effacement. Une alerte native déclenchée puis effacée entre deux cycles
n'apparaît pas dans la série (elle reste dans le journal). Exemples : `sum(alerts_firing)` (nombre
d'alertes déclenchées), `alerts_firing{origin="promql"}`.

### 14.5 Règles livrées et différences avec les règles natives

`contrib/alert-rules.toml` contient :

- les équivalents PromQL des 9 règles natives, préfixés `pq_` (mêmes seuils, durées et
  cooldowns que la production), pour comparer les deux jeux en observation ;
- cinq règles de **sources muettes** sur `source_last_update_age_seconds` et
  `em_source_last_update_age_seconds` :

| Règle | Sources | Seuil (effacement) | Durée | Sévérité |
|-------|---------|--------------------|-------|----------|
| `source_stale_bms` | `bms_*` | > 30 s (< 10 s) | 30 s | critical |
| `source_stale_rs485` | `et112_*`, `ats`, `irradiance` | > 60 s (< 20 s) | 60 s | warning |
| `source_stale_venus` | `venus_*` | > 180 s (< 90 s) | 60 s | warning |
| `source_stale_mqtt_devices` | `tasmota_*`, `shelly` | > 300 s (< 120 s) | 60 s | warning |
| `source_stale_energy_manager` | `open_meteo`, `lg_thinq` | > 1800 s (< 900 s) | — | warning |

Maximums relevés sur 24 h le 14/12/2026 : BMS 2 s ; ET112, ATS, irradiance 6 s ; `venus_*` et
`tasmota_*` 60 s ; `shelly` 30 s ; sources d'energy-manager 600 s.

Différences attendues entre une règle native et son équivalent `pq_` :

| Point | Règle native | Règle PromQL |
|-------|--------------|--------------|
| Données | Chaque snapshot BMS (≈ 1 s) | Points redb (30 s, 60 s pour la température) |
| Délai de déclenchement | Durée minimale | Durée minimale + jusqu'à 30 s d'écriture + jusqu'à 15 s d'évaluation |
| `high_current` | Une instance par BMS (même courant SmartShunt) ; repli sur le courant du BMS sans SmartShunt | Une seule instance (`-venus_shunt_current_a`) ; pas de repli |
| Valeur journalisée à l'effacement | 0 | Dernière valeur lue |

Limite des règles de fraîcheur : une source qui ne revient jamais après un redémarrage du service
n'exporte plus d'âge ; sa série disparaît au bout de 5 minutes et l'alerte s'efface.

### 14.6 API des règles

`GET /api/v1/alerts/rules` : état courant.

```json
{
  "rules_file": "/etc/daly-bms/alert-rules.toml",
  "enabled": true,
  "notify": false,
  "telegram": true,
  "interval_secs": 15,
  "loaded_at_ms": 1765700000000,
  "load_error": null,
  "last_eval_ms": 1765700015000,
  "last_eval_duration_ms": 4,
  "version": { "id": 3, "saved_at_ms": 1765700000000, "origin": "editeur",
               "note": "seuil SOC bas à 22 %", "rules": 14 },
  "promql": [
    {
      "id": "pq_soc_low", "description": "SOC bas", "expr": "bms_soc",
      "above": null, "below": 20.0, "clear": 25.0, "for_secs": 300,
      "severity": "warning", "cooldown_secs": 900,
      "error": null,
      "instances": [
        { "labels": { "bms_id": "0x03" }, "phase": "pending", "since_ms": 1765699900000,
          "value": 19.4, "last_notified_ms": null }
      ]
    }
  ],
  "native": [
    {
      "id": "soc_low", "description": "SOC bas", "severity": "warning",
      "condition": { "cmp": "below", "threshold": 20.0, "clear": 25.0, "unit": "%",
                     "source": "SOC du BMS", "expr": "bms_soc" },
      "for_secs": 300, "cooldown_secs": 900,
      "firing": []
    }
  ],
  "routing": { "default_receivers": ["telegram"] }
}
```

`instances` liste les instances en attente (`pending`), déclenchées (`firing`) ou effacées dont le
cooldown court encore (`inactive`).

`telegram` indique si le jeton et le chat Telegram sont renseignés ; aucune de ces valeurs n'est
exposée. Pour une règle native, `condition` décrit la condition pour l'affichage (§12.1) :
`expr` est l'expression PromQL qui lit la même donnée, pas une règle évaluée ; `firing` liste
les BMS où la règle est déclenchée.

`version` : version des règles PromQL en vigueur (§14.7) ; `null` si l'évaluation PromQL est
désactivée. `routing` : section `[routing]` de cette version (§14.8), clés par défaut omises ;
`{"default_receivers": ["telegram"]}` sans section.

`POST /api/v1/alerts/rules/reload` : importe le fichier du Pi5 comme nouvelle version (s'il
diffère de la version en vigueur) et l'applique. Aucun contenu n'est accepté dans la requête :
seul le fichier sur disque fait foi.

| Réponse | Cas |
|---------|-----|
| `200 {"ok": true, "rules": 14, "version": {…}, "errors": []}` | Fichier valide, règles remplacées ; instances des règles retirées oubliées. `version` : la nouvelle version, ou la version en vigueur si le contenu est identique |
| `422 {"ok": false, "rules": 0, "version": null, "errors": [...]}` | Fichier absent ou invalide ; règles en vigueur conservées |
| `503` | AlertEngine désactivé |

### 14.7 Versions des règles et éditeur

Chaque jeu de règles PromQL appliqué est une **version** enregistrée dans la base des alertes
(table `alert_rule_versions` de `alerts.db_path`) : texte TOML complet (section `[routing]`
comprise, §14.8), date, origine, note, nombre de règles. La dernière version est celle en vigueur, et celle chargée au démarrage.

| Origine | Créée par |
|---------|-----------|
| `fichier` | Import du fichier : premier démarrage sans version, ou « Relire le fichier » (note : chemin du fichier) |
| `editeur` | « Enregistrer et appliquer » sur la page Alertes (note saisie, 200 caractères au plus) |
| `restauration` | « Restaurer » d'une version antérieure, recopiée comme nouvelle version (note : `version n°X`) |

- Un contenu identique à la version en vigueur ne crée pas de version : la réponse renvoie la
  version en vigueur.
- Les 200 dernières versions sont conservées ; les plus anciennes sont supprimées.
- Appliquer une version remplace les règles immédiatement ; les instances des règles retirées
  sont oubliées (mémoire et `alert_state`).
- Le texte enregistré par l'éditeur est produit par le serveur (TOML normalisé, sans les
  commentaires du fichier d'origine).

API (sans authentification : réseau local uniquement) :

| Requête | Effet |
|---------|-------|
| `POST /api/v1/alerts/rules` | Corps : `{"interval_secs": 15, "notify": false, "rules": [...], "routing": {…}, "note": "…"}`, règles au format de `promql` ci-dessus (sans `error` ni `instances`), `routing` au format de la section `[routing]` (§14.8 ; absent : routage par défaut) ; champ inconnu refusé. Valide, enregistre une version et l'applique → même réponse que `reload` ; règles invalides → 422 et rien n'est enregistré |
| `POST /api/v1/alerts/rules/validate` | Même corps. N'enregistre rien. `200 {"ok": true, "errors": [], "toml": "…"}` (texte qui serait enregistré) ou `{"ok": false, "errors": [...], "toml": ""}` |
| `POST /api/v1/alerts/rules/simulate` | `{"rule": {…}, "jours": 7}` (ou `debut`, `fin` en ms ; 14 jours au plus ; `pas_secs`, défaut l'intervalle du moteur, relevé pour rester sous 10 000 pas). Règle validée comme à l'enregistrement, évaluée sur la période (`eval_range`), puis la machine d'état du moteur avance pas à pas : `declenchements`, `effacements`, `notifications` (`dues`, `retenues_par_cooldown`, `parties_avec_le_mode_actuel`, `max_par_jour`), `par_jour`, `episodes` (début, fin, durée, valeurs), `en_cours_a_la_fin`, `avertissements`. N'enregistre et n'envoie rien ; 429 si une simulation est en cours |
| `GET /api/v1/alerts/besoins` | Pré-liste des besoins d'alerte : règles proposées (`rule`, toujours `observation = true`) d'après les métriques présentes dans la base et les règles PromQL en place ; une règle en service qui lit la métrique principale retire le besoin, une règle en observation le marque `en_observation`. Champs : `id`, `famille`, `titre`, `raison`, `etat` (`possible`, `a_preciser`, `en_observation`), `detail`, `rule`, `couvert_par` |
| `POST /api/v1/alerts/rules/drafts` | `{"rule": {…}, "demande": "…", "explication": "…"}` : brouillon de l'IA (santuario-mcp), ajouté ou remplacé avec `observation = true` et `brouillon = {auteur: "ia", demande, explication, cree_ms}` → nouvelle version (note « brouillon IA : <id> »), même réponse que `reload`. 422 si l'identifiant est celui d'une règle qui n'est pas un brouillon en observation, ou s'il y a déjà 20 brouillons |
| `GET /api/v1/alerts/rules/versions?limit=50` | `{"versions": [{id, saved_at_ms, origin, note, rules}, …]}`, de la plus récente à la plus ancienne (`limit` de 1 à 200) |
| `GET /api/v1/alerts/rules/versions/{id}` | `{"version": {…}, "toml": "…"}` ; 404 si la version n'existe pas |
| `POST /api/v1/alerts/rules/versions/{id}/restore` | Recopie la version comme nouvelle version et l'applique → même réponse que `reload` ; version absente → 422 |

En édition, « + Depuis les pré-listes… » (liste des règles) ouvre deux pré-listes : **Besoin
proposé** (route ci-dessus : ATS au neutre, défaut ou bascule de l'ATS, MultiPlus à l'arrêt,
alarme, code d'erreur ou déconnexion de l'Inverter RS, pack hors ligne ou qui bloque la charge
ou la décharge, batterie froide, température, mémoire, services et port série du Pi5,
consommation élevée) et **Reprendre une règle en place** (copie). La règle ajoutée part en
observation ; rien n'est appliqué avant « Enregistrer et appliquer ».

Les erreurs de validation ont la forme `règle « id » : message`, `routage : message`,
`route « nom » : message` (`route n°N : message` si le nom est invalide) ou
`inhibition n°N : message` ; la page Alertes les rattache à la règle, à la route ou au nœud
concernés. Avec `rules_file = ""`, l'enregistrement et la restauration sont
refusés (422).

### 14.8 Routage des notifications

Une **notification due** est un déclenchement hors délai entre notifications (cooldown) ou un
effacement, d'une règle native ou d'une règle PromQL avec `notify = true`. Le routage décide où
elle part. Le journal SQLite et la série `alerts_firing` n'en dépendent pas.

| Étape | Effet |
|-------|-------|
| 1. Silence (§14.9) | Une notification dont les étiquettes satisfont tous les filtres d'un silence actif n'est pas envoyée |
| 2. Inhibition | Un déclenchement qui satisfait `target` n'est pas envoyé tant qu'une autre alerte déclenchée satisfait `source`, avec les mêmes valeurs pour les étiquettes `equal`. Un effacement n'est jamais inhibé |
| 3. Routes | Parcourues dans l'ordre : la première dont les filtres sont satisfaits prend la notification, les suivantes aussi tant que la route a `continue = true`. Aucune route : récepteurs par défaut (`default_receivers`) |
| 4. Groupement | `group_wait_secs > 0` : les notifications de la route qui ont les mêmes valeurs pour `group_by` partent ensemble, en un message, à la fin de l'attente |
| 5. Rappel | `repeat_secs > 0` : une alerte toujours déclenchée est renvoyée à cet intervalle |

- Un déclenchement retenu par un silence ou une inhibition part dès que plus rien ne le retient,
  si l'alerte est toujours déclenchée. S'il s'efface avant, rien n'est envoyé : ni le
  déclenchement, ni l'effacement.
- Un effacement retenu par un silence n'est pas envoyé plus tard.
- Déclenchée puis effacée pendant l'attente d'un groupe : rien n'est envoyé.
- Une règle PromQL en observation (`notify = false`) n'est pas routée ; ses alertes déclenchées
  peuvent servir de `source` à une inhibition.
- Groupes en attente, rappels et décisions sont tenus en mémoire : après un redémarrage, les
  rappels repartent de ce moment.

**Étiquettes** d'une alerte : `rule`, `severity` (`critical`, `warning`), `origin` (`bms`,
`promql`), puis celles de l'instance : `bms_id` (`0x01`…) pour une règle native, étiquettes de la
série pour une règle PromQL (`source`, `bms_id`…).

**Filtres** : `étiquette="valeur"`, opérateurs `=`, `!=`, `=~` et `!~` (expression régulière sur
toute la valeur). Une étiquette absente vaut la chaîne vide. Dans la valeur, `\"` et `\\` sont des
échappements.

**Configuration** : section `[routing]` du document des règles. Elle est versionnée, validée et
restaurée avec les règles (§14.7) et se modifie dans la vue « routage » de la page Alertes (§10).
Sans section, toute notification due part immédiatement sur Telegram (§7.2).

```toml
[routing]
default_receivers = ["telegram"]       # notifications qu'aucune route ne prend ([] : aucun envoi)

[[routing.route]]
name = "critique"                      # [a-z][a-z0-9_]*, 40 caractères au plus ; « defaut » réservé
matchers = ['severity="critical"']     # vide : toutes les notifications
receivers = ["telegram"]               # [] : rien ne part
repeat_secs = 14400                    # rappel toutes les 4 h (0 : aucun)
continue = true                        # les routes suivantes voient aussi la notification

[[routing.route]]
name = "avertissements"
matchers = ['severity="warning"']
receivers = ["telegram"]
group_wait_secs = 30                   # un message pour les notifications des 30 s
group_by = ["rule"]                    # un message par règle (vide : un seul groupe)
continue = true

[[routing.route]]
name = "tout_mqtt"
receivers = ["mqtt"]
send_resolved = true                   # défaut ; false : effacements non envoyés

[[routing.inhibit]]
source = ['rule="soc_critical"']       # alerte déclenchée qui inhibe
target = ['rule="soc_low"']            # alertes inhibées
equal = ["bms_id"]                     # même BMS seulement
```

| Limite | Valeur |
|--------|--------|
| Routes, inhibitions | 50 chacune |
| Filtres par liste | 20, 256 caractères chacun |
| `group_by`, `equal` | 10 étiquettes, `[A-Za-z_][A-Za-z0-9_]*` |
| `group_wait_secs` | 0 à 3600 |
| `repeat_secs` | 0, ou 300 à 604800 (7 jours) |
| Récepteurs | `telegram`, `mqtt`, chacun une fois |
| Inhibition | `source` et `target` : au moins un filtre chacune |

| Récepteur | Envoi |
|-----------|-------|
| `telegram` | Jeton et chat de `[alerts]` (§7.1) ; un message par notification, ou un message par groupe (§7.2) |
| `mqtt` | Connexion du pont MQTT (`[mqtt] enabled = true`), une publication par notification, QoS 1, non retenue, sur `<base>/alerts/<règle>`. `<base>` est le préfixe des topics du pont sans son dernier segment (`santuario`). Pont désactivé : rien n'est publié, un avertissement est journalisé |

Charge utile MQTT :

```json
{
  "status": "firing",
  "rule": "cell_imbalance",
  "description": "Déséquilibre cellules",
  "severity": "warning",
  "origin": "bms",
  "labels": { "bms_id": "0x02" },
  "value": 72.0,
  "since_ms": 1765785408000,
  "ts_ms": 1765785410000,
  "route": "tout_mqtt"
}
```

`status` : `firing` (déclenchement, ou déclenchement envoyé à la fin d'un silence ou d'une
inhibition), `resolved`, `reminder`. `value` vaut `null` si la valeur n'est pas finie.

Chaque décision est journalisée par le service (`Routage : …`, avec la règle et l'instance), et
les 200 dernières sont lisibles dans la vue « routage » et dans `GET /api/v1/alerts/routing`.

### 14.9 Silences

Un silence retient les notifications dont les étiquettes satisfont tous ses filtres, de sa
création à sa fin. Il s'applique immédiatement et ne fait pas partie des versions des règles
(table `alert_silences`, §6.1 quater).

- Au moins un filtre, dont un qui exige une valeur : `bms_id!="0x02"` seul est refusé, un silence
  ne peut pas tout faire taire.
- Durée de 60 s à 30 jours ; commentaire de 200 caractères au plus.
- « Lever » termine le silence tout de suite : les déclenchements qu'il retenait partent si leur
  alerte est toujours déclenchée.
- La vue « routage » liste les silences en cours et ceux terminés depuis 7 jours.

### 14.10 API du routage et des silences

Sans authentification, réseau local uniquement.

| Requête | Effet |
|---------|-------|
| `GET /api/v1/alerts/routing` | Routage en vigueur (`config`, `version`), récepteurs disponibles (`telegram`, `mqtt`, `mqtt_topic`), `promql_routed`, `silences_active`, alertes déclenchées et leur chemin (`firing`), groupes en attente (`groups`), 200 dernières décisions (`decisions`, la plus récente d'abord) |
| `POST /api/v1/alerts/routing/preview` | Corps : `{"labels": {"rule": "cell_ovp", "severity": "critical", "origin": "bms", "bms_id": "0x01"}, "routing": {…}}` (`routing` absent : routage en vigueur). N'envoie rien. `{"ok": true, "errors": [], "silenced_by": null, "inhibited_by": null, "routes": [...]}` ; brouillon invalide → `{"ok": false, "errors": [...]}` |
| `GET /api/v1/alerts/silences` | `{"silences": [{id, matchers, created_ms, starts_ms, ends_ms, comment, active, matches}, …]}` : en cours, à venir et terminés depuis 7 jours (100 au plus) ; `matches` : alertes déclenchées couvertes |
| `POST /api/v1/alerts/silences` | Corps : `{"matchers": ["bms_id=\"0x02\""], "duration_secs": 7200, "comment": "maintenance"}`. Crée un silence qui commence maintenant → `{"ok": true, "errors": [], "silence": {…}}` ; invalide → 422 `{"ok": false, "errors": [...], "silence": null}` |
| `POST /api/v1/alerts/silences/{id}/expire` | Lève le silence → `{"ok": true, "changed": true}` (`false` : déjà terminé) ; inconnu → 404 |

Créer ou lever un silence publie la mise en sommeil ou le réveil des alarmes qu'il couvre
([§14.11](#1411-cycle-de-vie-isa-182)).

Une alerte de `firing` : `rule`, `description`, `severity`, `origin`, `labels` (instance),
`since_ms`, `value`, `routable` (`false` : PromQL en observation), `silenced_by` (n° du silence),
`inhibited_by` (n° de l'inhibition, à partir de 1), `held` (déclenchement retenu en attente
d'envoi), `routes` (routes effectives : `name`, `receivers`, `group_by`, `group_wait_secs`,
`repeat_secs`, `send_resolved`). Une décision : `at_ms`, `rule`, `instance`, `kind` (`fired`,
`resolved`, `reminder`, `released`), `outcome` (texte), `routes`.

### 14.11 Cycle de vie ISA-18.2

Les états de la norme (`docs/contrats-socle.md` § 5.2), calculés à la demande
(`bridges/alerts_isa.rs`, sous-module d'`alerts`) à partir des alertes déclenchées, du
journal et des silences :

| État | Condition |
|---|---|
| `active_non_acquittee` | déclenchée, dernier déclenchement non acquitté |
| `active_acquittee` | déclenchée, dernier déclenchement acquitté |
| `revenue_non_acquittee` | effacée, dernier déclenchement non acquitté (tout le journal) |
| `en_sommeil` | un silence actif couvre ses étiquettes (`rule`, `severity`, `origin`, instance) |

Une alarme normale (effacée et acquittée) n'est pas listée. « Masquée par » : une autre
alarme déclenchée qui l'inhibe (inhibitions du routage, §14.8). L'état « hors service » de la
norme n'est pas repris : une maintenance est un silence avec un motif.

**Mise en sommeil** : un silence limité à l'alarme (`rule="…"` et chaque étiquette de
l'instance), durée de 60 s à 30 jours, motif obligatoire. **Acquittement** : tous les
déclenchements non acquittés de l'alarme (l'acquittement d'une ligne du Journal reste
possible).

Sans authentification, réseau local uniquement.

| Requête | Effet |
|---------|-------|
| `GET /api/v1/alerts/etat` | `{ts_ms, resume, alarmes}` ; `resume` : `active_non_acquittee`, `active_acquittee`, `revenue_non_acquittee`, `en_sommeil`, `masquees`, `a_traiter`, `critiques_a_traiter`, `silences_actifs` ; une alarme : `regle`, `description`, `severite`, `origine`, `instance` (clé JSON des étiquettes), `etiquettes` (lisibles), `etat`, `active`, `acquittee`, `non_acquittes`, `depuis_ms`, `valeur`, `sommeil` (`{silence, jusqu_ms, motif}`), `masquee_par`. `?resume=true` : compteurs seulement (pastille de la barre) |
| `POST /api/v1/alerts/etat/acquitter` | Corps : `{"regle": "cell_ovp", "instance": "{\"bms_id\":\"0x01\"}"}` ou `{"revenues": true}` (alarmes revenues, pas les actives) → `{"ok": true, "acquittes": n}` (déclenchements acquittés) ; règle absente → 422 |
| `POST /api/v1/alerts/etat/sommeil` | Corps : `{"regle", "instance", "duree_s", "motif"}` → `{"ok": true, "errors": [], "silence": {…}}` ; motif vide, instance illisible ou durée hors bornes → 422 |
| `GET /api/v1/alerts/indicateurs?jours=7` | Période de 1 à 90 jours : `total`, `critiques`, `avertissements`, `moyenne_par_jour`, `par_jour` (`jour` local, `total`, `critiques`, `avertissements`, jours sans alarme compris), `pointe_10min` (`debut_ms`, `nombre`), `periodes_avalanche`, `permanentes`, `battantes` (`rafales`, `declenchements`), `top10` (`nombre`, `part_pct`), `acquittement` (`acquittes`, `non_acquittes`, `delai_median_min`), `seuils` |

**Événements du socle.** daly-bms-server publie sur `santuario/socle/evenements/daly-bms-server`
(QoS 1, non retenus, contrat `socle.evenement/1`) :

- `alarme_declenchee` et `alarme_resolue` à chaque ligne du journal, avec l'état qui suit
  (en sommeil si un silence la couvre ; après une résolution, `normale` si le dernier
  déclenchement est acquitté, sinon `revenue_non_acquittee`) ;
- `alarme_acquittee` (acquittement depuis l'onglet En cours ou l'API `etat/acquitter`),
  `alarme_en_sommeil` (mise en sommeil, maintenance, tout silence créé par l'API : fin et
  motif) et `alarme_reveil` (silence levé ou terminé), avec l'auteur (page, adresse,
  navigateur) dans `donnees.par`.

Le collecteur les enregistre. Le réveil d'un silence qui se termine de lui-même est publié par
la tâche du routage, s'il a été créé depuis le dernier démarrage.

---

## Voir aussi

- [./app-daly-bms-server.md](./app-daly-bms-server.md) — Architecture interne globale de
  `daly-bms-server` : AppState, ring buffer, bridges, API REST/WS complète.
- [./grafana-dashboards.md](./grafana-dashboards.md) — Dashboards Grafana avancés 17→20 incluant
  les alertes multi-critères PromQL (dashboard `20-alertes-avancees.json`).
- [./metriques-promql-reference.md](./metriques-promql-reference.md) — Catalogue des métriques et
  interface PromQL ; les métriques BMS (SOC, tension, courant, delta) sont les sources des règles
  d'alerte.
- [./diagnostic-depannage.md](./diagnostic-depannage.md) — Dépannage transverse : problèmes
  courants du service `daly-bms`.

---

## Sources consolidées

Ce document fusionne et **remplace** l'ancien fichier suivant :
`docs/Intégration-AlertEngine.md`
