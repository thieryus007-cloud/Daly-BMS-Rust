# Daly-BMS — Rust Edition

Supervision et automatisation d'une maison **100 % hors réseau** : énergie, chauffage, eau chaude, lumières, présence, musique, caméras, météo.
Au départ, un système de stockage d'énergie (ESS) domestique :
BMS Daly, compteurs ET112, irradiance PRALRAN, ATS CHINT, intégration **Venus OS** (Victron).
Stack **100 % Rust** — remplacement total de l'ancienne stack Python/FastAPI **et** des flows Node-RED.

> Dashboard **SSR Rust** (Askama + ECharts, sans npm) · Broker **MQTT natif systemd** ·
> TSDB **redb** embarquée (shim PromQL compatible Grafana) · Déploiement = **binaires statiques**, sans Docker.
> Cibles : Raspberry Pi 5 / CM5 (aarch64) + GX Victron Cerbo GX MK3 sous Venus OS (aarch64 Cortex-A53). Windows et Linux x86_64 supportés pour le dev.

---

## 🖼️ Aperçu — page `/visualization`

![Visualisation système : réseaux AC-1/AC-2, ATS, MultiPlus et Inverter RS, 3 packs BMS Daly, SmartShunt, 6 MPPT SmartSolar sous DVCC, chauffe-eau LG, flux énergétique](./docs/images/visualisation-systeme.png)

*Vue temps réel du site 100 % off-grid (07/12/2026) : groupes AC-1 (MultiPlus, sortie ATS) et AC-2 (Inverter RS) avec leurs prises Tongou, 3 packs Daly (1 300 Ah), SmartShunt, 6 MPPT SmartSolar pilotés par le DVCC (`State 252`), chauffe-eau LG en TURBO sur production bridée, et diagramme des flux.*

---

## ✨ En bref

- **Workspace multi-crates** : `rs485-bus`, `daly-bms-core`, `daly-bms-server`, `energy-manager`, `metrics-store`, `dbus-mqtt-venus`.
- **daly-bms-server** (Pi5, :8080) : polling RS485 (BMS Daly + ET112 + PRALRAN + ATS), API REST/WebSocket, dashboard SSR, AlertEngine, metrics-store redb.
- **energy-manager** (Pi5, :8081) : automatisation énergie (solaire, DEYE, chauffe-eau LG, charge, météo) ; règles de décision en Rust pur (`logic/*/rules.rs`).
- **dbus-mqtt-venus** (GX Cerbo GX MK3) : bridge MQTT → D-Bus Venus OS en zbus pur Rust (~5–8 Mo RAM).
- **home-rules** (Pi5, :8092) : automatismes de la maison, en graphes (GoRules) et en programmes (Logic-Mesh), éditeur dans le navigateur.
- **santuario-maison** (Pi5, :8100, HTTPS :8443) : tableaux de bord de la maison (énergie, pièces, confort, météo, lumières, sécurité, musique,
  alarmes, système), pour ordinateur, écran mural et téléphone ; application installable et notifications.
- **matter-gateway** et **ble-gateway** : appareils Matter (Thread) et Bluetooth, sans Home Assistant.
- **santuario-planificateur** : prévision solaire et de consommation, plan énergie sur 48 h.
- **santuario-collecteur**, **santuario-mcp**, **santuario-musique** : journal des décisions, accès en lecture pour un assistant, musique de la maison.
- **Hors de la maison** : Tailscale, une seule adresse, un seul port.
- **Observabilité** : redb (tiering raw 30 j / hourly 365 j / daily 5 ans) + 20 dashboards Grafana.

---

## 📚 Documentation

**Point d'entrée : [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md)** — vue d'ensemble du système
et **index complet** de la documentation.

### Applications (binaires)

- [docs/app-daly-bms-server.md](./docs/app-daly-bms-server.md) — serveur principal : RS485, protocole Daly, API REST/WS, dashboard SSR.
- [docs/app-energy-manager.md](./docs/app-energy-manager.md) — automatisation énergie : modules `logic/`, règles `.grl`, clients HTTP.
- [docs/app-dbus-mqtt-venus.md](./docs/app-dbus-mqtt-venus.md) — bridge MQTT → D-Bus Venus OS, déploiement sur le GX (aarch64 Cortex-A53).

### La maison

- [docs/PLAN-dashboards-maison.md](./docs/PLAN-dashboards-maison.md) — tableaux de bord : écrans, état d'avancement, retour arrière.
- [docs/dashboards/](./docs/dashboards) — architecture, données, écrans un par un, caméras et portier.
- [docs/TRANSITION-home-rules.md](./docs/TRANSITION-home-rules.md) — automatismes (GoRules et Logic-Mesh).
- [docs/TRANSITION-matter-pi5.md](./docs/TRANSITION-matter-pi5.md) — Matter et Thread sur le Pi5, sans Home Assistant.
- [docs/PLAN-socle-supervision.md](./docs/PLAN-socle-supervision.md) — socle commun, planificateur, collecteur, accès pour un assistant.
- [docs/PLAN-musique.md](./docs/PLAN-musique.md) — musique de la maison.

### Domaines transverses

- [docs/deploiement-exploitation.md](./docs/deploiement-exploitation.md) — build, déploiement Pi5 + GX, systemd, logs, restauration.
- [docs/metriques-redb-architecture.md](./docs/metriques-redb-architecture.md) — moteur TSDB redb + historique de migration.
- [docs/metriques-promql-reference.md](./docs/metriques-promql-reference.md) — catalogue des métriques + référence PromQL.
- [docs/grafana-dashboards.md](./docs/grafana-dashboards.md) — Grafana : datasource, provisioning, 20 dashboards.
- [docs/mqtt-mosquitto.md](./docs/mqtt-mosquitto.md) — architecture MQTT, topics, bridge, anti-boucle.
- [docs/alertes.md](./docs/alertes.md) — AlertEngine natif (règles, hysteresis, notifications).
- [docs/integration-materiel.md](./docs/integration-materiel.md) — inventaire RS485/D-Bus, ajout d'un BMS, ATS, ET112.
- [docs/diagnostic-depannage.md](./docs/diagnostic-depannage.md) — dépannage, netdiag, debug onduleur/SmartShunt.

> [`CLAUDE.md`](./CLAUDE.md) (racine) reste la **mémoire projet** : commandes rapides, inventaire de production, règles de travail.

---

## 🚀 Démarrage rapide

```bash
# Configuration (le service lit /etc/daly-bms/config.toml, PAS le Config.toml du dépôt)
sudo mkdir -p /etc/daly-bms
sudo cp Config.toml /etc/daly-bms/config.toml
sudo nano /etc/daly-bms/config.toml      # port série + adresses BMS

# Développement local
make run-debug

# Production Pi5 (aarch64)
make build-arm
make install                              # binaire + service systemd daly-bms
journalctl -u daly-bms -f
```

Détails (toutes les cibles Makefile, workflow Pi5 + GX, services systemd) :
**[docs/deploiement-exploitation.md](./docs/deploiement-exploitation.md)**.

---

## 🖥️ Interfaces

| Accès | URL |
|-------|-----|
| **Maison** (tableaux de bord) | `http://<pi5>:8100`, ou `https://<pi5>:8443` (téléphone, hors de la maison) |
| Automatismes, appareils, musique | `http://<pi5>:8092`, `http://<pi5>:8092/musique/` |
| Dashboard SSR (synthèse BMS) | `http://<pi5>:8080/dashboard` |
| API REST / WebSocket | `http://<pi5>:8080/api/v1/…` · `ws://<pi5>:8080/ws/…` |
| API PromQL (compat Grafana) | `http://<pi5>:8080/api/v1/query`, `/query_range`, `/labels` |
| Healthcheck | `http://<pi5>:8080/-/healthy` |
| Grafana | `http://<pi5>:3000` |

---

## 🔧 Matériel

Raspberry Pi Compute Module 5 (4 Go RAM) dans un boîtier Waveshare IPCBOX-CM5-A (RS485 intégrés, NVMe) ; Victron Cerbo GX MK3 sous Venus OS pour le bridge D-Bus.
Inventaire complet du bus RS485 et des services Victron : [docs/integration-materiel.md](./docs/integration-materiel.md)
et [docs/ARCHITECTURE.md §7](./docs/ARCHITECTURE.md#7-inventaire-matériel-résumé).

---

*Référence protocole : Daly UART/485 Communications Protocol V1.21.
Runtime : tokio-serial · Axum · rumqttc · zbus · redb.*
