# CLAUDE.md — Référence Projet Daly-BMS-Rust

> Chargé automatiquement à chaque session. Garder concis.
> Index complet de la doc → **docs/ARCHITECTURE.md** (lire sur demande).
> 
> **ATTENTION**
> Toujours faire un PLAN et decomposer les taches pour ne pas avoir "API Error: Stream idle timeout - partial response received"

---

## 0. COMMANDES RAPIDES

### Pi5 (`~/Daly-BMS-Rust`, user: pi5compute)

| Quand | Commande |
|-------|----------|
| **Déploiement Pi5 (script unique)** | `sudo bash scripts/deploy-pi5.sh` (sync + build + config + unités systemd + binaires ciblés + Grafana/mosquitto + validation). Aperçu : `--dry-run`. Pousser la config repo : `--apply-config`. |
| Récupérer le code | `make sync` |
| Appliquer Config.toml | `sudo cp Config.toml /etc/daly-bms/config.toml && sudo systemctl restart daly-bms` |
| Logs BMS | `journalctl -u daly-bms -f` |
| Compiler Pi5 | `make build-arm` |
| Déployer binaire Pi5 | `sudo systemctl stop daly-bms && sudo cp target/aarch64-unknown-linux-gnu/release/daly-bms-server /usr/local/bin/ && sudo systemctl start daly-bms` |
| Broker MQTT (status/logs) | `systemctl status mosquitto-broker` / `journalctl -u mosquitto-broker -f` |
| Taille base redb | `du -sh /mnt/nvme/daly-bms/metrics.redb` |
| Compacter la base redb (réduit le fichier, garde l'historique ; service arrêté pdt l'op) | `sudo bash scripts/compact-redb.sh 7` (abaisse raw_retention_days à 7 + tiering + compaction physique) |
| **Sauvegarder la base redb** (service EN marche : il suspend ses écritures pendant la copie, puis `verifier-base` la relit ; jamais un simple `cp`) | `sudo /usr/local/bin/backup-redb.sh` (auto quotidien via `daly-bms-backup.timer`). Lister : `ls -lh /mnt/nvme/daly-bms/backups/`. Restauration : service arrêté → `cp backups/metrics.redb.<TS> /mnt/nvme/daly-bms/metrics.redb` + `chown dalybms:dalybms` (détails en tête de `scripts/backup-redb.sh`). Copie quotidienne vers un PC : `scripts/sauvegarde-pc/README.md`. |
| État du timer de sauvegarde | `systemctl status daly-bms-backup.timer` / `journalctl -u daly-bms-backup.service -n 20` |
| **Sauvegardes à l'écran** (réglages et programmes, historique, image du système ; nombre de copies gardées) | `http://192.168.1.141:8100/systeme`, carte « Sauvegardes ». Détail et restauration : `docs/deploiement-exploitation.md` § 11.7. Les réglages à la main : `sudo systemctl start santuario-config-backup` |
| **Sauvegarder la carte SD complète** (image bootable, protège de la panne microSD) | `sudo /usr/local/bin/backup-sdcard-pi5.sh` (auto hebdo dimanche 03h via `pi5-sdcard-backup.timer`, ~7 min, `/dev/mmcblk0` 29 Go → ~8 Go compressé zstd ; puis copie relue sur Data500, dossier `Secours-Pi5`). Lister : `ls -lh /mnt/nvme/daly-bms/backups/sdcard/`. Restauration (procédure complète en tête de `scripts/backup-sdcard-pi5.sh`) : flasher l'image sur une carte de remplacement **depuis une autre machine**, jamais sur la carte qui boot le Pi5. |
| **Mise à l'heure des horloges des BMS** (heure du Pi5, packs 1 à 3, par l'API `POST /api/v1/bms/N/can/clock`) | Auto chaque nuit à 02:30 via `bms-clock-sync.timer` (`scripts/bms-clock-sync.sh`). Lancer à la main : `sudo systemctl start bms-clock-sync.service`. Journal : `journalctl -t bms-clock-sync` (et `journalctl -u daly-bms \| grep ÉCRITURE`). |
| **Stockage du Pi5** (carte SD 29 Go = système + dépôt ; le reste sur le NVMe) | Sur `/mnt/nvme/pi5-home/`, par liens depuis `~` : `Daly-BMS-Rust/target`, `venus-a53-target`, `.rustup`, `.cargo`, `.npm`, `ot-br-posix` (le lien `target` est exclu de git par `.git/info/exclude`). Journal systemd : `/mnt/nvme/journal` monté en bind sur `/var/log/journal` (fstab `nofail`). Occupation : `df -h / /mnt/nvme` (carte SD à 28 % le 05/12/2026). Détails : `docs/deploiement-exploitation.md` §5.6 et §8.2. |
| Nettoyer disque (build) | `rm -rf target/aarch64-unknown-linux-gnu/release-symbols target/armv7-unknown-linux-gnueabihf target/debug target/release ~/.cargo/registry/cache ~/.cargo/registry/src /tmp/jeprof /tmp/jeprof.*.heap && sudo apt-get clean` (sur le NVMe depuis le 05/12/2026 ; garde `target/aarch64-…/release` = cache prod ; `release-symbols`/jeprof = artefacts de diagnostic régénérables). Reset total : `cargo clean` |
| Nb séries en base | `curl -s http://localhost:8080/api/v1/redb/series \| jq '.data \| length'` |
| Healthcheck backend | `curl -s http://localhost:8080/-/healthy` |
| Valider Config.toml avant déploiement | `DALY_CONFIG=Config.toml daly-bms-server --check-config` et `ENERGY_CONFIG=Config.toml energy-manager --check-config` (dry-run : parse + bornes + typos — audit 2026-06 §12) |
| Aperçu de la page Visualisation **sans compiler ni déployer** (PC Windows ; données réelles du Pi5, écritures bloquées) | `python scripts/viz-preview.py build` puis capture / mesure des cartes avec Edge headless ; `--open bms1` ouvre d'office la fiche détail d'une box, `--zoom ats-main` simule un double-clic (zoom sur la box) — commandes : `docs/TRANSITION-refonte-visualisation.md` §1.7 |
| Diag pic réseau (capture immédiate) | `sudo bash scripts/netdiag.sh` |
| Profiler une fuite RSS (heap jemalloc, auto-restauré) | `sudo bash scripts/jemalloc-leak-profile.sh 2h` → rapport `/tmp/jeprof/leak-report-*.txt` (cf. docs/diagnostic-depannage.md §18) |
| Diag pic réseau (veille auto-capture) | `sudo bash scripts/netdiag.sh --watch` → rapport `/tmp/netdiag-*.txt` |
| Logs energy-manager | `journalctl -u energy-manager -f` |
| Taille du journal systemd | `journalctl --disk-usage` |
| Plafonner le journal (déjà fait par deploy-pi5.sh) | drop-in `contrib/journald/daly-bms.conf` → `/etc/systemd/journal.conf.d/` (SystemMaxUse=200M) ; purge immédiate : `sudo journalctl --vacuum-size=200M` |
| Compiler energy-manager | `make build-energy-arm` |
| Déployer energy-manager | `sudo systemctl stop energy-manager && sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/ && sudo systemctl start energy-manager` |
| Appliquer Config energy-manager | `sudo cp Config.toml /etc/daly-bms/config.toml && sudo systemctl restart energy-manager` |

### ⚠️ État Git — ce qui est poussé vs ce qui reste local (session 2026-07-12)

**✅ Poussé sur GitHub** (`origin/main`, commits `3dff342`, `05fd63d`, `809b702`) :
`CLAUDE.md`, `docs/PLAN-INFRASTRUCTURE-MATTER-THREAD.md`, `docs/Infrastructure-Thread.md`,
`scripts/setup-otbr-pi5.sh`. **Rien d'autre de cette session n'est dans Git.** Tout le
reste ci-dessous est un artefact local (build, secret, ou credential) — **volontairement**
non commité — avec sa commande de reconstruction exacte.

**❌ Resté en local sur le Mac Mini** (aucune trace dans Git — normal, ce sont des
installations d'outils, pas du code projet) :

| Élément | Recréer avec |
|---|---|
| nRF Connect for Desktop.app | `brew install --cask nrf-connect` |
| VS Code + extension nRF Connect | `brew install --cask visual-studio-code && code --install-extension nordic-semiconductor.nrf-connect-extension-pack` |
| `~/bin/nrfutil` | `curl -fsSL -o ~/bin/nrfutil https://files.nordicsemi.com/artifactory/swtools/external/nrfutil/executables/universal-apple-darwin/nrfutil-universal-apple-darwin-1.4.0-5515776 && chmod +x ~/bin/nrfutil` — **ne pas** utiliser le cask Homebrew `nrfutil` (cassé par Gatekeeper, cf. plus bas) |
| SDK NCS v3.2.1 (`/opt/nordic/ncs/v3.2.1`, ~11 Go) | `~/bin/nrfutil sdk-manager install v3.2.1` |
| `~/nrf-seeed-boards` (clone Seeed + correctif dtsi appliqué) | `git clone https://github.com/Seeed-Studio/platform-seeedboards.git ~/nrf-seeed-boards` puis appliquer le correctif décrit ci-dessous (§ nRF Connect SDK) |
| `~/.ssh/id_pi5_claude` (clé privée, accès Pi5) | `ssh-keygen -t ed25519 -f ~/.ssh/id_pi5_claude -N ""` + `ssh-copy-id` + entrée `Host pi5` dans `~/.ssh/config` |
| `~/.ssh/id_github_claude` (clé privée, push GitHub) | `ssh-keygen -t ed25519 -f ~/.ssh/id_github_claude -N ""` + ajouter la **clé publique** en Deploy Key (write access) sur github.com/thieryus007-cloud/Daly-BMS-Rust/settings/keys + entrée `Host github.com` dans `~/.ssh/config` |

**❌ Resté en local sur le Pi5** (idem — builds et secrets, jamais dans Git) :

| Élément | Recréer avec |
|---|---|
| `~/ot-br-posix` (source + build OTBR) et sa config (`wlan0`, port 8083, services désactivés) | `sudo bash scripts/setup-otbr-pi5.sh` — **ce script, lui, est dans Git** : c'est la voie de restauration officielle |
| `bridge/aqara-fp2-mqtt/.venv` (venv Python) | `cd bridge/aqara-fp2-mqtt && python3 -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt` |
| `bridge/aqara-fp2-mqtt/config.toml` + `/etc/daly-bms/fp2-bridge.toml` (secret, gitignored règle #12) | `cp config.example.toml config.toml` (éditer `device_id` via `discover` une fois les FP2 posés) puis `sudo cp config.toml /etc/daly-bms/fp2-bridge.toml` |
| `/etc/systemd/system/aqara-fp2-mqtt.service` (copie déployée — la **source** `contrib/aqara-fp2-mqtt.service` est dans Git) | `sudo cp contrib/aqara-fp2-mqtt.service /etc/systemd/system/ && sudo systemctl daemon-reload` |

### OTBR / Thread (Pi5) — préparé, en attente du XIAO RCP

> Installé 2026-07-12 sans le matériel radio (XIAO nRF54LM20A pas encore livré). Services
> **volontairement désactivés** (`disabled` + `inactive`) pour ne pas crash-looper sur un
> chemin RCP inexistant (`/dev/ttyACM0`) — cf. incident boucle de redémarrage §8. Ne pas
> activer avant d'avoir flashé et branché le XIAO#1 (Phase 2 de `docs/PLAN-INFRASTRUCTURE-MATTER-THREAD.md`).
>
> **Effet de bord découvert au premier reboot post-install (2026-07-12)** : le bootstrap
> `ot-br-posix` installe **`bind9`** (`named`, requis pour le DNS64 du border router — cf.
> `script/bootstrap` ligne 108). `named` se met à écouter le port 53 au boot et entre en
> conflit avec `dnsmasq` (déjà présent avant, mais **config vide/inutilisée** —
> `/etc/dnsmasq.d/` ne contenait qu'un README). `dnsmasq` a été **désactivé** (`systemctl
> disable dnsmasq`) : aucun impact fonctionnel constaté (résolution DNS vérifiée OK via
> `named`, `daly-bms`/`energy-manager`/Grafana/mosquitto tous actifs après reboot).

| Quand | Commande |
|-------|----------|
| **Installer/restaurer depuis GitHub** (script idempotent) | `sudo bash scripts/setup-otbr-pi5.sh` (clone + compile + configure port 8083 + laisse désactivé) |
| Statut OTBR | `ssh pi5compute@192.168.1.141 "systemctl status otbr-agent otbr-web --no-pager"` |
| Activer après branchement du XIAO RCP | `sudo systemctl enable --now otbr-agent otbr-web` (vérifier d'abord `/dev/ttyACM0` ou `/dev/ttyOTBR`, et `/etc/default/otbr-agent`) |
| Interface web OTBR | `http://192.168.1.141:8083` (port choisi pour éviter 8080=daly-bms / 8081=energy-manager / 80=nginx) |
| Backbone Thread | `wlan0` (**pas** `eth0` — `eth0` est DOWN/NO-CARRIER sur ce Pi5, cf. §2) |
| Code source | `~/ot-br-posix` (cloné et compilé sur le Pi5 par le script ci-dessus — **hors dépôt git**, comme `target/` : reconstruit depuis GitHub upstream `openthread/ot-br-posix`, jamais vendored dans ce repo) |

### nRF Connect SDK (Mac Mini) — toolchain préparée

> `nrfutil` via le cask Homebrew est **cassé par Gatekeeper** (le binaire se fait
> supprimer après install, cask marqué déprécié). Contournement : téléchargement direct
> depuis `files.nordicsemi.com` (pas de flag quarantine appliqué par `curl`, contrairement
> aux téléchargements Homebrew/Safari) → `~/bin/nrfutil`.

| Quand | Commande |
|-------|----------|
| SDK installé | NCS v3.2.1 dans `/opt/nordic/ncs/v3.2.1` (~11 Go), toolchain dans `/opt/nordic/ncs/toolchains/` |
| Lancer une commande dans l'environnement toolchain | `~/bin/nrfutil sdk-manager toolchain launch --ncs-version v3.2.1 --chdir /opt/nordic/ncs/v3.2.1 -- <commande west>` |
| **⚠️ Board `xiao_nrf54lm20a` absent de NCS officiel** | nécessite le repo tiers `Seeed-Studio/platform-seeedboards` en `-DBOARD_ROOT=.../zephyr`. Son devicetree référence `nordic/nrf54lm20a_cpuapp.dtsi` (n'existe pas en v3.2.1) au lieu de `nordic/nrf54lm20a_enga_cpuapp.dtsi` (nom réel) — à corriger dans le clone local. Après correction : la résolution DTS passe, mais le `defconfig` Seeed déclenche des **warnings Kconfig traités en erreur** (ex. `NULL_POINTER_EXCEPTION_DETECTION_NONE`, `NRFX_GRTC`) non résolus — investigation à poursuivre avec le XIAO physique en main (Phase 1/2 de `docs/PLAN-INFRASTRUCTURE-MATTER-THREAD.md`). Le SoC nRF54LM20A lui-même **est** supporté nativement (board officiel `nrf54lm20dk` présent). |

### Perses (Pi5, port 8090)

> ⚠️ Perses a été remplacé par Grafana (`:3000`). La page custom `/dashboard/history`
> et les API `/api/v1/dashboards/*` + `/api/v1/history/energy` ont été retirées
> (2026-06, axe « churn mémoire » — Grafana est l'unique outil d'historique).

### GX Cerbo GX MK3 (`root@192.168.1.120`, aarch64 Cortex-A53, portal `d81d13b31a8b`)

| Quand | Commande |
|-------|----------|
| État service Venus | `svstat /service/dbus-mqtt-venus` |
| Redémarrer Venus | `svc -t /service/dbus-mqtt-venus` |
| Logs Venus (pas de journal svlogd) | `svc -d /service/dbus-mqtt-venus && /data/daly-bms/dbus-mqtt-venus --config /data/daly-bms/config.toml` (Ctrl+C) puis `svc -u /service/dbus-mqtt-venus` |
| Lister services Victron | `dbus -y \| grep victronenergy` |

### Build + déploiement Venus (depuis Pi5)
```bash
make install-venus   # build Cortex-A53 (target/venus-a53) + nanoPi/install-venus.sh 192.168.1.120
```
> Le binaire du GX est compilé en `-C target-cpu=cortex-a53`, **jamais** `native` (Pi5 = A76 → SIGILL sur le A53 du GX).
> Détails, instances VRM et procédure de remplacement du GX : `nanoPi/README.md`.

### Grafana (Pi5, port 3000)

| Quand | Commande |
|-------|----------|
| Installer Grafana | `sudo bash scripts/setup-grafana.sh --nvme` |
| Déployer dashboards | Inclus dans `bash scripts/deploy-pi5.sh` |
| Redémarrer Grafana | `sudo systemctl restart grafana-server` |
| Logs Grafana | `journalctl -u grafana-server -f` |
| Healthcheck | `curl -s http://localhost:3000/api/health` |
| Supprimer dossier vide | Via UI Grafana : Dashboards → dossier → Delete |

### Workflow complet
```
1. Claude Code → git add + commit + push
2. Pi5 → make sync

## ⇒ VOIE UNIQUE Pi5 : sudo bash scripts/deploy-pi5.sh
##   sync → build → config (PRÉSERVÉE par défaut) → unités systemd (daemon-reload)
##   → mosquitto/Grafana → déploiement CIBLÉ (ne redémarre QUE ce qui a changé :
##   binaire OU unité OU config) → validation. Flags : --dry-run (aperçu, aucune
##   écriture), --apply-config (pousser Config.toml du repo, avec backup),
##   --no-sync / --no-build / --no-validate.
##   GX (dbus-mqtt-venus) reste séparé : make install-venus

# Détail manuel (si besoin de cibler une seule étape) :
3a. Config seule        : sudo cp Config.toml /etc/daly-bms/config.toml && sudo systemctl restart daly-bms
3b. Code Rust/HTML      : make build-arm → stop → cp binaire → start
3c. Venus code          : make install-venus
3d. Config GX           : scp nanoPi/config-nanopi.toml root@192.168.1.120:/data/daly-bms/config.toml && ssh root@192.168.1.120 "svc -t /service/dbus-mqtt-venus"
3e. energy-manager code : make build-energy-arm → sudo systemctl stop energy-manager → sudo cp target/aarch64-unknown-linux-gnu/release/energy-manager /usr/local/bin/ → sudo systemctl start energy-manager
3f. Config seule (energy): sudo cp Config.toml /etc/daly-bms/config.toml && sudo systemctl restart energy-manager
3g. Grafana dashboards  : bash scripts/deploy-pi5.sh (ou manuellement : sudo cp contrib/grafana/dashboards/*.json /var/lib/grafana/dashboards/ && sudo systemctl restart grafana-server)
```

> **Script de déploiement unique** : `scripts/deploy-pi5.sh` (l'ancien duo
> `deploy.sh`/`deploy-pi5.sh` a été fusionné — `deploy.sh` oubliait les unités
> systemd, d'où des limites mémoire non appliquées). Il combine déploiement
> ciblé (ne redémarre que ce qui a changé), `--dry-run`, et **préserve**
> `Config.toml` par défaut (`--apply-config` pour pousser le repo avec backup).

---

## 1. ARCHITECTURE

```
Pi5 (192.168.1.141, pi5compute)
  mosquitto-broker (systemd, :1883 + :9001 WS)
    └── bridge unique pi5-nanopi → GX 192.168.1.120:1883
  daly-bms-server (systemd, :8080)
    ├── RS485 CH0 /dev/ttyAMA2 → 3 ET112 + ATS + PRALRAN
    ├── RS485 CH1 /dev/ttyAMA3 (Modbus 0x80 + DIP) → 3 BMS via la chaîne des cartes DL-WNT
    ├── REST API + WebSocket :8080
    ├── PromQL compat (/api/v1/query, /api/v1/query_range) ← Grafana datasource
    ├── MQTT subscribe/publish → 127.0.0.1:1883 (broker local)
    └── metrics-store (redb à /mnt/nvme/daly-bms/metrics.redb)
  energy-manager (systemd, :8081)
    ├── MQTT subscribe/publish → 127.0.0.1:1883 (broker local)
    ├── Logique solaire, DEYE, chauffe-eau, charge, météo
    ├── WebSocket live events :8081/live
    └── publication MQTT → consommée par daly-bms-server (writes metrics-store)
  grafana-server (systemd, :3000)
    ├── Datasource : "Daly Metrics (redb)" → http://127.0.0.1:8080 (UID: daly-metrics)
    ├── 23 dashboards provisionés dans /var/lib/grafana/dashboards/
    └── Données NVMe optionnel (/mnt/nvme/grafana)

GX Cerbo GX MK3 (192.168.1.120, root — aarch64 Cortex-A53, Venus OS v3.85, portal d81d13b31a8b)
  dbus-mqtt-venus (runit /service/dbus-mqtt-venus)
    └── MQTT subscribe → D-Bus Victron (com.victronenergy.*)
```

---

## 2. RÉSEAU & SSH

| Machine | IP | User | Lien |
|---------|----|------|------|
| Pi5 | 192.168.1.141 | pi5compute | WiFi `StarTh` (Starlink) — IP **fixe** via profil NetworkManager |
| GX Cerbo GX MK3 | 192.168.1.120 | root | **Ethernet** `eth0` (IP fixe) — WiFi `StarTh` 192.168.1.122 aussi actif |

SSH Pi5 config (`~/.ssh/config`): clé `~/.ssh/id_nanopi` → `Host nanopi` + `Host 192.168.1.120` (les deux entrées nécessaires).

**Accès Claude Code (Mac Mini → Pi5)** : clé dédiée `~/.ssh/id_pi5_claude` (sans passphrase, hors trousseau macOS) déclarée dans `~/.ssh/config` du Mac Mini (`Host pi5` / `192.168.1.141`, `IdentitiesOnly yes`). Ne pas utiliser la clé personnelle `id_ed25519` pour l'automatisation : elle est liée au trousseau macOS → une commande non-interactive reste bloquée indéfiniment sur le prompt d'autorisation GUI (jamais validable en headless).

**Tous les appareils sont en WiFi sur la box Starlink (SSID `StarTh`, WPA2, passerelle `192.168.1.1`), sauf le GX (Ethernet `eth0`).** Le Pi5 n'a **aucun service réseau dépendant du WiFi pour booter** : `daly-bms` lit le RS485 (USB) même sans réseau → un Pi5 « vivant mais injoignable » est presque toujours un problème WiFi, pas un crash.

**IP fixe Pi5 (NetworkManager)** : l'adresse `192.168.1.141` est figée dans le profil WiFi `StarTh` (`ipv4.method manual`), pas via bail DHCP. MAC WiFi du Pi5 : `88:a2:9e:37:ed:bc` (pour réservation DHCP côté Starlink). Le profil vit dans `/etc/NetworkManager/system-connections/StarTh.nmconnection`.

**Accès de secours si le WiFi tombe** : brancher un **câble Ethernet** entre le Pi5 (port RJ45 intégré) et la box/un switch → `eth0` en **IP fixe `192.168.1.142`** (profil `Wired connection 1`, métrique 200 ; le WiFi `.141` reste la route préférée) → `ssh pi5compute@192.168.1.142`. Procédure complète de récupération/fiabilisation WiFi → **docs/diagnostic-depannage.md §10**. Si ni `.141` ni `.142` ne répondent (mode d'urgence au démarrage) : le « Pi5 » est un **CM5 sur carte IO (eMMC, pas de microSD)** → démarrage USB `rpiboot` + console série du gadget, **§10.8**.

---

## 3. GIT

- **Repo** : `thieryus007-cloud/Daly-BMS-Rust`
- **Branche active** : voir `git branch` — toujours vérifier avant push
- **Pi5** : `make sync` uniquement — jamais de commit local
- **Push** : `git push -u origin <branch>`
- **Essais automatiques** : GitHub lance tous les essais à chaque envoi. Envoyer sur la branche de travail, attendre « Tout est vert »,
  puis le même commit sur `main` (`docs/essais-automatiques.md`)
- **Convention** : `feat(scope):` `fix(scope):` `chore(scope):` `docs(scope):` `refactor(scope):`
- **Règle** : 2 branches max (`main` + 1 branche Claude active)
- **⚠️ Piège `make sync`** : `make sync` fetch/reset sur la branche **actuellement checkout sur
  le Pi5** (`BRANCH ?= $(shell git rev-parse --abbrev-ref HEAD)` dans le Makefile), **pas**
  forcément `main`. Si le Pi5 est resté sur une ancienne branche Claude déjà mergée (via PR),
  `make sync` continue de « réussir » silencieusement mais **ne rapatrie jamais les nouveaux
  commits poussés sur `main`** (vécu le 2026-07-12 : Pi5 resté sur
  `claude/homey-mqtt-device-setup-3ljz66`, fusionnée depuis longtemps, pendant que 6 commits
  s'accumulaient sur `main` sans jamais atteindre le Pi5). **Vérifier après tout push notable** :
  `ssh pi5compute@192.168.1.141 "cd ~/Daly-BMS-Rust && git branch --show-current"` → doit valoir
  `main` (ou la branche de travail en cours). Si ce n'est pas le cas :
  `git fetch origin main && git checkout main && git reset --hard origin/main`.

---

## 4. STRUCTURE PROJET (fichiers clés)

```
Config.toml                              ← config Pi5 production (daly-bms + energy-manager)
nanoPi/config-nanopi.toml               ← config GX production (dbus-mqtt-venus)
crates/daly-bms-server/src/             ← serveur principal RS485/API
crates/energy-manager/src/              ← gestionnaire énergie (remplace Node-RED)
  config.rs                             ← chargement [energy_manager] depuis Config.toml
  types.rs                              ← types partagés (EnergyState, MqttIncoming, ...)
  bus.rs                                ← AppBus (broadcast MQTT)
  main.rs                               ← démarrage séquentiel de tous les modules
  monitoring.rs                         ← métriques système + tokio (TODO : republier dans metrics-store)
  logic/                                ← modules logiques métier (charge_current,
                                          deye_command, inverter, irradiance, meteo,
                                          platform, smartshunt, solar_power,
                                          switch_ats, tasmota, victron_keepalive,
                                          water_heater)
  mqtt/                                 ← client MQTT rumqttc + topics
  http_clients/                         ← Open-Meteo + LG ThinQ
  live_ws/                              ← WebSocket live events
  persist/                              ← restauration baselines au démarrage
  logic/<module>/rules.rs               ← logique de décision **Rust pur** (fonctions
                                          pures + tests). Remplace l'ancien moteur
                                          `rust-rule-engine`/`.grl` (retiré 2026-06 :
                                          no-loop renvoyait des résultats faux ; cf.
                                          docs/app-energy-manager.md §4)
crates/dbus-mqtt-venus/src/             ← bridge MQTT→D-Bus du GX
contrib/daly-bms.service                ← unité systemd daly-bms-server
contrib/energy-manager.service          ← unité systemd energy-manager
contrib/journald/daly-bms.conf          ← drop-in journald (plafond journal : SystemMaxUse=200M)
                                          déployé par deploy-pi5.sh → /etc/systemd/journal.conf.d/
contrib/grafana/                        ← provisioning Grafana complet
  dashboards/01-bms.json … 23-inverter-rs.json ← 23 dashboards JSON
    (17→20 = dashboards évolués PromQL avancé : flotte/SLO, rendement PV,
     bilan énergie J/J-1, alertes multi-critères — cf. docs/metriques-promql-reference.md §9 ;
     21 = mémoire process RSS/jemalloc — diagnostic fuite, cf. docs/diagnostic-depannage.md §17 ;
     22 = climatiseurs Toshiba, séries toshiba_ac_* labellisées par zone — cf. docs/toshiba-suzumi-rs-plan.md §0.4 ;
     23 = Inverter RS (réseau AC-2), séries venus_inverter_rs_*)
  provisioning/datasources/daly-metrics.yaml        ← datasource PromQL → :8080
  provisioning/dashboards/daly-bms.yaml             ← provider → /var/lib/grafana/dashboards
scripts/setup-grafana.sh                ← installation Grafana (première fois)
scripts/deploy-pi5.sh                   ← SCRIPT DE DÉPLOIEMENT UNIQUE Pi5 : sync + build + config
                                          + unités systemd + mosquitto/Grafana + déploiement CIBLÉ
                                          (ne redémarre que ce qui a changé) + validation.
                                          Flags : --dry-run, --apply-config, --no-sync/--no-build/--no-validate.
                                          ⚠ PRÉSERVE Config.toml par défaut (--apply-config pour pousser le repo + backup).
                                          ⚠ NE déploie PAS le GX → `make install-venus` séparément.
```

**IMPORTANT** : Le service lit `/etc/daly-bms/config.toml`, PAS `~/Daly-BMS-Rust/Config.toml`.
Après toute modif → `sudo cp Config.toml /etc/daly-bms/config.toml`.

**IMPORTANT** : Les templates Askama (`templates/*.html`) sont compilés dans le binaire.
Tout changement HTML → `make build-arm` + redéploiement binaire obligatoire.

---

## 5. INVENTAIRE RS485 & D-BUS PRODUCTION

BMS lus par la **chaîne RS485 des cartes parallèles DL-WNT** (depuis le 03/12/2026) : Pi5
(boîtier IPCBOX-CM5-A, CH1 = `/dev/ttyAMA3` ; overlays dans `/boot/firmware/config.txt`)
→ WNT-1 → WNT-2 → WNT-3, sans CAN entre les cartes. Modbus RTU 9600 8N1, carte DIP N à
l'adresse 0x80 + N (`crates/daly-bms-server/src/bms_wnt.rs`, `[bms_can] rs485_port`,
`interface = ""`). Paramètres, écritures et commandes de la page « Paramétrages BMS » par
cette chaîne, `write_enabled = true` en permanence. Suivi :
`docs/TRANSITION-architecture-rs485-wnt.md`. La lecture par le bus CAN (`interface = "can0"`,
`docs/protocole-can-dl-wnt.md`) reste dans le code ; le port CAN du HAT n'est pas utilisé
(décision du 04/12/2026, `can0` en écoute seule). Les 3 BMS ont le board number 1 : ne
jamais le changer.

| Pack | Appareil | Type D-Bus | Topic MQTT | Instance |
|------|----------|-----------|------------|----------|
| 1 | BMS-360Ah | `battery.mqtt_1` | `bms/1/venus` | 151 |
| 2 | BMS-320Ah | `battery.mqtt_2` | `bms/2/venus` | 152 |
| 3 | BMS-620Ah | `battery.mqtt_3` | `bms/3/venus` | 153 |

Bus RS485 (boîtier, CH0 = `/dev/ttyAMA2`, `[serial] port` ; retour arrière : adaptateur FTDI
`/dev/serial/by-id/…BG03CWA2`, resté branché en USB) :

| Addr | Appareil | Type D-Bus | Topic MQTT | Instance |
|------|----------|-----------|------------|----------|
| 0x05 | PRALRAN irradiance | `meteo` | `irradiance/raw` | 40 |
| 0x06 | ATS CHINT NXZB | `switch.mqtt_1` | `switch/1/venus` | 60 |
| 0x07 | ET112-Micro-Onduleurs (SN 119253X) | `pvinverter.mqtt_7` | `pvinverter/7/venus` | 32 |
| 0x08 | ET112-Maison (SN 119215X) | `acload.mqtt_8` | `grid/8/venus` | 30 |
| 0x09 | ET112-AC2 — réseau AC-2 (SN 061077X) | `acload.mqtt_9` | `grid/9/venus` | 31 |

Services D-Bus actifs nominaux :

```
com.victronenergy.battery.mqtt_1          BMS-360Ah (inst. 151)
com.victronenergy.battery.mqtt_2          BMS-320Ah (inst. 152)
com.victronenergy.battery.mqtt_3          BMS-620Ah (inst. 153)
com.victronenergy.pvinverter.mqtt_7       ET112-Micro-Onduleurs (inst. 32)
com.victronenergy.acload.mqtt_8           ET112-Maison / Consommation AC (inst. 30)
com.victronenergy.acload.mqtt_9           ET112-AC2 — réseau AC-2 (inst. 31)
com.victronenergy.temperature.mqtt_1      Capteur ext. (type 4, inst. 20)
com.victronenergy.switch.mqtt_1           ATS CHINT (inst. 60)
com.victronenergy.switch.mqtt_2           Climatisation / tongou_3BC764 — AC-1 (inst. 61)
com.victronenergy.switch.mqtt_3           Tongou 0A3FA0 — AC-2 (inst. 62)
com.victronenergy.switch.mqtt_4           General / tongou_0A3C14 — AC-1 (inst. 63)
com.victronenergy.switch.mqtt_5           AC-4 / tongou_0A4040 — AC-1 (inst. 64)
com.victronenergy.switch.mqtt_6           Tongou 3ACC34 — AC-2 (inst. 65)
com.victronenergy.switch.mqtt_7           LG (chauffe-eau) / tongou_B459B8 — AC-1 (inst. 66)
com.victronenergy.switch.mqtt_8           DEYE / tongou_0616E4 — AC-2 (inst. 67)
com.victronenergy.switch.mqtt_9           Tongou 0615D8 — AC-2 (inst. 68)
com.victronenergy.switch.mqtt_10          Tongou 0616D0 — AC-2 (inst. 69)
com.victronenergy.switch.mqtt_11          Tongou 061630 — AC-2 (inst. 70)
com.victronenergy.meteo                   Irradiance PRALRAN + TodaysYield (inst. 40)
```

Services Victron natifs du GX (Cerbo GX MK3) : `vebus.ttyS4` (MultiPlus-II, inst. **276**),
`solarcharger.*` 273 (250/100 Sud) + 288 (150/70 Toiture) + 289–292 (150/35 Toit montagne,
T.Nord, T.Sud, T.milieu ; le 289 n'a plus de chaîne PV, transférée sur le 273), `battery.ttyS2` 274 (SmartShunt 300A, moniteur batterie système),
`inverter.socketcan_vecan0_vi0_uc795405` 0 (Inverter RS 48/6000 230, S/N 0795405 HQ2634DFG72,
VE.Can — réseau AC-2), `switch.HQ2518CFAPP` 50 (GX IO extender 150), `acload.shelly_EC62608840A4_0/1` 50/51
(Shelly Pro 2PM des DEYE : canal 0 = « DEYE-2 », canal 1 = « DEYE-1 »).
Tableau complet : `nanoPi/README.md`.

> **Switches Tongou** : **tous du MÊME modèle** — disjoncteurs/switchs intelligents
> **flashés Tasmota** qui **mesurent TOUT** (tension, courant, **puissance W**, **énergie
> kWh**, + protections). Visibles dans l'application de la maison,
> **Énergie › Usages** (`:8100/energie/usages`, API `GET /api/v1/tasmota`) ; télémétrie `tele/<id>/SENSOR`
> parsée par `energy-manager` `logic/tasmota` (`power`/`today`). → Pour mesurer la conso
> d'un appareil (ex. clim Toshiba multi‑split sur l'unité extérieure), poser un Tongou
> sur son alim suffit — pas de capteur additionnel. Cf. `docs/integration-toshiba-shorai-esphome.md` §7.

Diagnostic rapide (GX) :
```bash
ssh root@192.168.1.120 "dbus -y | grep victronenergy"
```

---

## 6. TOPICS MQTT (préfixe `santuario/`)

| Topic | Service D-Bus |
|-------|---------------|
| `bms/{n}/venus` | `battery.mqtt_{n}` |
| `heat/{n}/venus` | `temperature.mqtt_{n}` |
| `heatpump/{n}/venus` | `heatpump.mqtt_{n}` |
| `switch/{n}/venus` | `switch.mqtt_{n}` |
| `grid/{n}/venus` | `grid.mqtt_{n}` |
| `pvinverter/{n}/venus` | `pvinverter.mqtt_{n}` |
| `meteo/venus` | `meteo` (singleton) |

Topics internes `santuario/em/*` (energy-manager → daly-bms-server, pas de D-Bus) :
`em/metrics` (système EM), `em/water_heater` (LG ThinQ), `em/solar` (télémétrie
solaire 1 Hz — remplace l'ancien POST HTTP `/api/v1/solar/mppt-yield`, conservé
en fallback ; cf. docs/diagnostic-depannage.md §17). Venus agrégé par energy-manager :
`inverter/venus` (MultiPlus) et `inverter_rs/venus` (Inverter RS, AC-2).

Clims Toshiba (locaux, non bridgés) : `toshiba/<node>/{state,availability,firmware,net,uart,command,ota…}`
(firmware ESP32) et `toshiba_rules/{config,status}` (règles d'hiver + budget 900 W,
energy-manager `logic/toshiba_ac/schedule.rs`, config retenue éditée depuis
/dashboard/toshiba) — cf. docs/toshiba-mise-en-service-shorai.md §8.

### Topics SCALAIRES (nombre nu, retain=true) — dashboards externes

Pour les tableaux de bord type **Dashboard Studio** qui lient « 1 topic = 1 valeur
numérique » **sans extraction JSON** (le champ VALUE est une formule numérique, pas
un JSON path). Publiés **en plus** des payloads `.../venus` (JSON), qui restent
inchangés. Restent **locaux** au broker Pi5 (pas dans le bridge vers le GX).

| Source | Topic scalaire | Code |
|--------|----------------|------|
| BMS `{n}` | `bms/{n}/soc` `voltage` `current` `power` `temperature` | `bridges/mqtt.rs::publish_snapshot` |
| ET112 `{addr}` (7/8/9) | `et112/{addr}/power` `voltage` `current` `apparent_power` `frequency` `energy_import` `energy_export` | `bridges/mqtt.rs::publish_et112_scalars` |
| Tongou `{tasmota_id}` | `tasmota/{id}/power` `state`(0/1) `voltage` `current` `energy_today` | `bridges/mqtt.rs::publish_tasmota_scalars` |
| ATS CHINT | `ats/source`(0/1/2) `ats/mode`(auto=1) | `bridges/mqtt.rs::publish_ats_scalars` |
| Irradiance | `irradiance/raw` (déjà scalaire) | `bridges/mqtt.rs::publish_irradiance` |
| Chauffe-eau | `em/water_heater/temp` `target` `mode`(0/1/2) | `energy-manager water_heater/mod.rs::publish_to_venus` |
| Solaire (agrégats EM) | `em/solar/total_w` `pv_w` `pvinv_w` `yield_kwh` `house_w` | `energy-manager solar_power/mod.rs::writer_task` |

> Victron (`N/{portal}/…`) n'est **pas** sous `santuario/` → hors abonnement
> `santuario/#` d'un dashboard. Le SOC/tension/… batterie sont dispo via les
> topics `bms/{n}/…` ci-dessus ; le reste Victron via l'app Victron officielle.

---

## 7. API ENDPOINTS (extraits — voir `crates/daly-bms-server/src/api/mod.rs`)

```
# Système
GET  /api/v1/system/status            GET  /api/v1/system/totals
GET  /api/v1/system/logs              GET  /api/v1/config
GET  /api/v1/discover                 GET  /api/v1/irradiance/status
POST /api/v1/solar/mppt-yield

# Venus (lecture cache D-Bus / MQTT)
GET  /api/v1/venus/mppt               GET  /api/v1/venus/smartshunt
GET  /api/v1/venus/inverter           GET  /api/v1/venus/temperatures
GET  /api/v1/venus/heatpumps          GET  /api/v1/venus/inverter-rs

# Monitor (RS485 health, logs)
GET  /api/v1/monitor/status           GET  /api/v1/monitor/rs485-health
GET  /api/v1/monitor/logs             GET  /api/v1/monitor/logs/content

# BMS — lecture
GET  /api/v1/bms/:id/status           GET  /api/v1/bms/:id/cells
GET  /api/v1/bms/:id/temperatures     GET  /api/v1/bms/:id/alarms
GET  /api/v1/bms/:id/mos              GET  /api/v1/bms/:id/history
GET  /api/v1/bms/:id/history/summary  GET  /api/v1/bms/:id/export/csv
GET  /api/v1/bms/compare              GET  /api/v1/bms/:id/settings

# BMS — écriture protocole Daly sur le bus RS485 partagé (409 quand [bms_can] est actif ; api_key non vérifiée)
POST /api/v1/bms/:id/mos              POST /api/v1/bms/:id/soc
POST /api/v1/bms/:id/soc/full         POST /api/v1/bms/:id/soc/empty
POST /api/v1/bms/:id/reset
POST /api/v1/bms/:id/settings/cell-voltage-alarms
POST /api/v1/bms/:id/settings/pack-voltage-alarms
POST /api/v1/bms/:id/settings/current-alarms
POST /api/v1/bms/:id/settings/delta-alarms
POST /api/v1/bms/:id/settings/balancing

# BMS — page « Paramétrages BMS », par la chaîne RS485 des cartes (Modbus) ou le CAN
# (docs/app-daly-bms-server.md §12.1 ; ?refresh=true relit, sinon mémoire de 10 min)
GET  /api/v1/bms/can/catalog          GET  /api/v1/bms/:id/can/live
GET  /api/v1/bms/:id/can/screen/:screen
POST /api/v1/bms/:id/can/write        POST /api/v1/bms/:id/can/command
POST /api/v1/bms/:id/can/clock        (écritures : [bms_can] write_enabled)

# ATS CHINT
GET  /api/v1/ats/status
POST /api/v1/ats/remote_on            POST /api/v1/ats/remote_off
POST /api/v1/ats/force_source1        POST /api/v1/ats/force_source2
POST /api/v1/ats/force_double         POST /api/v1/ats/send_raw
GET  /api/v1/ats/debug_on             GET  /api/v1/ats/debug_off

# ET112
GET  /api/v1/et112                    GET  /api/v1/et112/:addr/status
GET  /api/v1/et112/:addr/history

# Charts / History
GET  /api/v1/chart/history            GET  /api/v1/chart/edge-history

# Tasmota / Shelly
GET  /api/v1/tasmota                  GET  /api/v1/tasmota/:id/status
GET  /api/v1/tasmota/:id/history      POST /api/v1/tasmota/:id/control
GET  /api/v1/shelly                   GET  /api/v1/shelly/:id/status
POST /api/v1/shelly/:id/channel/:ch/control

# PromQL (compat Grafana)
GET  /api/v1/query                    GET  /api/v1/query_range
GET  /api/v1/labels

# Alertes
GET  /api/v1/alerts/list              GET  /api/v1/alerts/stats
POST /api/v1/alerts/:id/acknowledge

# Health + WebSocket
GET  /health
WS   /ws/bms/stream                   WS   /ws/bms/:id/stream
WS   /ws/venus/stream                 WS   /ws/console
```

Dashboard SSR (Askama) : `/dashboard/bms/:id`, `/dashboard/ats`, `/dashboard/monitor`,
`/dashboard/console`, `/dashboard/visualization`,
`/dashboard/alerts`, `/dashboard/logs`, `/dashboard/settings`. Batteries, compteurs et prises :
application de la maison (:8100) ; `/`, `/dashboard`, `/dashboard/et112…` et `/dashboard/tasmota…`
y mènent (redirection 307).

---

## 8. PROBLÈMES COURANTS

| Symptôme | Solution |
|----------|----------|
| `make sync` → "Permission denied" | `sudo chown -R pi5compute:pi5compute ~/Daly-BMS-Rust/ && git reset --hard origin/<branch>` |
| `deploy-pi5.sh` → `rustup: not found` | PATH root ≠ PATH user sous `sudo`. Corrigé : le script build via `as_user` (sous `$SUDO_USER`). Sinon : builder **sans sudo** (`make build-arm && make build-energy-arm`) puis `sudo bash scripts/deploy-pi5.sh --no-build`. Dashboards seuls : `sudo bash scripts/fix-grafana.sh`. |
| **Pi5 injoignable après reboot** (mais RS485 clignote → OS up) | **WiFi non remonté.** Souvent le profil WiFi NetworkManager a disparu (reset config). Accès de secours : **câble Ethernet** Pi5→box → `ssh pi5compute@<ip_eth0>`. Recréer le profil + IP fixe : voir docs/diagnostic-depannage.md §10. Diag rapide : `nmcli connection show` (profil `StarTh` présent ?), `nmcli device wifi list` (SSID vu ?), `ip -br a` (`wlan0` a-t-il une IP ?). |
| **Site web + RS485 KO après reboot, mais SSH OK** (service en `activating (start)`, PID qui change toutes les ~5 min) | redb fait une **récupération** après arrêt non gracieux (reboot brutal) ; sur grosse base elle dépassait l'ancien `TimeoutStartSec=300` → systemd tuait/relançait en **boucle infinie** → port 8080 jamais ouvert **et** RS485 jamais démarré (le code bloque à l'ouverture redb, bien avant `/dev/ttyUSB0`). **Corrigé 2026-07-09, 2 volets** : **(1)** `TimeoutStartSec=infinity` (`contrib/daly-bms.service`) → systemd attend la fin de la recovery, la taille du fichier n'est plus un facteur de panne. **(2)** L'**ouverture redb se fait en tâche de fond** (`main.rs`, `state.set_metrics_store()`) → le site HTTP + RS485 sont dispo **immédiatement** après le boot ; la persistance des métriques + les lectures Grafana reprennent dès la fin de la recovery (pendant l'intervalle, backend `None` → écritures ignorées, lectures « backend not ready »). Diag : `systemctl status daly-bms` (désormais `active` vite ; log `metrics-store : ouverture en tâche de fond…` puis `metrics-store ouvert … backend disponible` avec `elapsed_s`). Remise en route immédiate sans attendre la recovery : `sudo systemctl stop daly-bms && sudo mv /mnt/nvme/daly-bms/metrics.redb /mnt/nvme/daly-bms/metrics.redb.bloat.<ts> && sudo systemctl start daly-bms` (repart base vide ; historique conservé dans le fichier renommé → récupérable hors-ligne via `--compact-db`). **Ne protège PAS d'une corruption avérée** (quarantaine → base vide) : d'où les sauvegardes quotidiennes `daly-bms-backup.timer` (#3). |
| Service BMS ne démarre pas | `journalctl -u daly-bms -n 50` |
| Config ignorée | Copier vers `/etc/daly-bms/config.toml` |
| `scp: dest open Failure` | `ssh root@192.168.1.120 "svc -d /service/dbus-mqtt-venus"` puis redéployer |
| Venus symlink disparu (màj firmware) | `ssh root@192.168.1.120 "[ -e /service/dbus-mqtt-venus ] \|\| ln -s /data/etc/sv/dbus-mqtt-venus /service/dbus-mqtt-venus"` (pas `ln -sf` : sur un lien existant il crée un lien récursif dans le dossier du service) |
| Journal systemd qui grossit (`journalctl --disk-usage`) | **Comportement normal** (journald grossit jusqu'au plafond puis rotationne). Plafond explicite borné à 200M via `contrib/journald/daly-bms.conf` (déployé par `deploy-pi5.sh`). Bruit réduit à la source : `info!→debug!` sur les boucles irradiance (30 s) et water_heater (5 min) — 2026-06. Détail → docs/diagnostic-depannage.md §11. Purge manuelle : `sudo journalctl --vacuum-size=200M`. |
| Disque racine Pi5 se remplit (`df -h /` > 45 %) | Builds Rust cumulés dans `target/` (aarch64 + armv7 + natif debug/release). Les binaires prod sont dans `/usr/local/bin` → `target/` est jetable. Voir « Nettoyer disque (build) » §0. Ne **jamais** supprimer `~/.cargo/bin`, `/usr/local/bin/*`, ni `/mnt/nvme/.../metrics.redb`. |
| `dbus-mqtt-venus` crash-loop sur le GX (`svstat` uptime=0, tous les services D-Bus absents) | Binaire mal compilé → **SIGILL** (exit 132). Cause : `target-cpu=native` (Pi5 Cortex-A76 ≠ GX Cortex-A53). `make build-venus-arm` / `make install-venus` compilent en `cortex-a53` dans `target/venus-a53`. Diag : lancer le binaire à la main sur le GX. |
| `install-venus.sh: Permission denied` (`make install-venus`) | Bit +x manquant → `chmod +x nanoPi/install-venus.sh` ou déployer via `RELEASE_DIR=target/venus-a53/aarch64-unknown-linux-gnu/release bash nanoPi/install-venus.sh 192.168.1.120`. |
| Compteur grid/acload affiche L2/L3 fantômes à 0 W dans VRM | ET112 monophasé : `grid_service` n'expose que les phases présentes via `/Ac/NumberOfPhases` (dérivé du payload). Si L2/L3 persistent → rafraîchir VRM (cache console). |
| ET112 "en attente de données" | Mauvaise adresse Modbus → `sudo systemctl stop daly-bms && mbpoll -m rtu -a 1:15 -b 9600 -t 3:float -r 1 -c 1 /dev/ttyUSB0` |
| Dashboard Grafana ET112 vide alors que les données existent | **Format du label `address`** : le backend écrit `address="0x07/0x08/0x09"` (hex, `redb_writes.rs::write_et112`). Les requêtes PromQL doivent utiliser `address="0x07"`, **jamais** `address="7"` (décimal → 0 série). Vérif : `curl -s 'localhost:8080/api/v1/query?query=et112_power_w' \| jq '.data.result[].metric'`. |
| Widget météo "Température: -" | Limitation Venus OS — inévitable, non fixable |
| `mbpoll` sans réponse | daly-bms monopolise le port — `sudo systemctl stop daly-bms` d'abord |
| `/dev/ttyUSB0` devient `ttyUSB1` après débranchement USB | Chemin udev stable : `ls -l /dev/serial/by-id/` → `[serial] port = "/dev/serial/by-id/usb-…"` (suit le périphérique à la ré-énumération, `reopen()` inchangé). Cf. docs/integration-materiel.md §2.1 |
| RSS de daly-bms-server qui croît (suspicion fuite) | **Avant tout : ce N'EST probablement PAS une fuite.** Le RSS se stabilise seul à un palier fixé par `raw_retention_days` (état interne redb ∝ taille du fichier) — mesures §21. 7/30 j → ~100 Mo, 60 j → ~96 Mo. Pour baisser le palier : réduire `raw_retention_days` + `scripts/compact-redb.sh`. Dashboard « 21 - Mémoire daly-bms » pour confirmer la stabilisation. Cf. docs/diagnostic-depannage.md §21 (qui infirme §18/§20) |
| Une source ne se rafraîchit plus (valeurs figées, aucune erreur) | Requêter `source_last_update_age_seconds{source=...}` (bms_0x01, et112_0x07, venus_mppt, irradiance, ats…) et `em_source_last_update_age_seconds` (open_meteo, lg_thinq). Âge > 5× l'intervalle de polling = source morte (audit 2026-06 §18) |
| metrics-store ne s'ouvre plus après coupure brutale | Quarantaine auto au boot : base corrompue renommée `metrics.redb.corrupt.<ts>` + base vide recréée (audit §15). L'ancien fichier reste sur le NVMe pour autopsie |
| Dashboard affiche cumul brut | Vérifier `pvinv_baseline` retained MQTT (`santuario/persist/pvinv_baseline`) |
| Juste après un déploiement : MPPT « — », production 0 W, Flux « Pas de production » | **Normal pendant ~1 min.** Redémarrer daly-bms relance aussi energy-manager (`PartOf=daly-bms.service` dans `contrib/energy-manager.service`) ; les valeurs reviennent seules (`curl -s localhost:8080/api/v1/venus/mppt`). |
| energy-manager ne démarre pas | `journalctl -u energy-manager -n 50` — souvent TOML manquant ou `.env` absent |
| `missing field energy_manager` | `sudo cp Config.toml /etc/daly-bms/config.toml` — section `[energy_manager]` absente |
| energy-manager ne reçoit pas MQTT | Vérifier `portal_id` dans Config.toml et que Mosquitto est accessible sur `mqtt.host` |
| Micro-coupures AC Out au passage 51,5 Hz (auto-coupure DEYE) | Le Shelly doit couper les DEYE **avant** leur auto-trip 51,5 Hz. **Décision = Fréquence AC + état MPPT UNIQUEMENT** (ni réseau, ni SmartShunt). Fréquence lue sur le réseau des DEYE (AC-2) = **Inverter RS** `N/{pid}/inverter/{inverter_rs_instance}/Ac/Out/L1/F` (`[energy_manager.deye] freq_source = "inverter_rs"`, défaut ; `"vebus"` = MultiPlus AC-1). Seuil de fréquence **unique** (pas de zone morte) : `[energy_manager.deye] freq_high_hz=51.0` (coupe ≥51,0 / restaure <51,0) + `freq_hard_hz=51.3` (coupure immédiate). Coupe aussi dès qu'un MPPT passe en 4/5/6 (`mppt_full_states`, `mppt_cut_enabled=true`). **Décision STATELESS en Rust pur** (`logic/deye_command/rules.rs::decide`, plus d'état `Lockout` latchable — 2026-06) : le Rust pré-calcule les flags (`DeyeController::flags()`), `decide()` les mappe vers `desired_on`, ré-évalué **chaque seconde** ; le relais SUIT en continu `OFF si (freq≥51,0 OU mppt_full), ON sinon` → **ne peut jamais rester coincé**. Anti-rebattement = 2 débounces : `cut_delay_secs=3` (coupe douce) + `reenable_delay_secs=45` (restauration) ; coupure immédiate à `freq_hard_hz=51.3`. Canaux : `[energy_manager.victron] shelly_deye_channels=[0,1]` (un par DEYE — **les deux**). Détail → docs/app-energy-manager.md §4.3. |
| LG ThinQ ne répond pas | Vérifier `LG_BEARER_TOKEN` et `LG_API_KEY` dans `/etc/daly-bms/.env` |
| Grafana dossier vide "No items" | Dashboards au mauvais format (export vs provisioning) — `__inputs`/`__requires` doivent être absents, datasource UID = `daly-metrics` |
| Grafana ne démarre pas | `journalctl -u grafana-server -n 50` — souvent YAML provisioning invalide |
| Grafana "datasource not found" | Vérifier `/etc/grafana/provisioning/datasources/daly-metrics.yaml` présent, supprimer `victoriametrics.yaml` si résiduel |
| Grafana ancien dossier "PV Solaire" vide | Supprimer manuellement via UI Grafana (Dashboards → PV Solaire → Delete) |

---

## 9. RÈGLES DE TRAVAIL

1. Lire ce fichier avant toute action.
2. `git branch` avant tout push — vérifier la branche.
3. Ne jamais déployer `daly-bms-server` sur le GX (uniquement `dbus-mqtt-venus`).
4. `sudo cp Config.toml /etc/daly-bms/config.toml` après toute modif config.
5. Arrêter `dbus-mqtt-venus` avant copie du binaire.
6. GX Cerbo GX MK3 = **aarch64 Cortex-A53**, Pi5 = **aarch64 Cortex-A76** — même cible Rust mais CPU différents : **jamais** `target-cpu=native` pour `dbus-mqtt-venus` (SIGILL sur le A53). Le Makefile le compile en `-C target-cpu=cortex-a53` dans `target/venus-a53` (`make install-venus`). `make install-venus-v7` (armv7) est volontairement bloqué.
7. SSH vers le GX : `ssh root@192.168.1.120` (pas l'alias `nanopi`).
7b. **Portal ID du GX `d81d13b31a8b`** codé à 2 endroits : `Config.toml` (`[energy_manager.victron] portal_id`) et `contrib/mosquitto/mosquitto.conf` (topics `N/` `R/` `W/` du bridge). `vebus_instance` (276) dépend du port VE.Bus du GX. Remplacement de GX : `nanoPi/README.md` § Remplacement.
8. Templates Askama → `make build-arm` + redéploiement après tout changement HTML.
9. **CLAUDE.md = mémoire projet** : toute info découverte → ajouter ici + commit.
10. Nom exact D-Bus onduleur Victron direct : `cgwacs_ttyUSB0_mb2` (pas `rs485`).
11. Broker MQTT = Mosquitto natif systemd (`mosquitto-broker.service`). Plus de Docker — config dans `contrib/mosquitto/mosquitto.conf`, déployée vers `/etc/mosquitto/mosquitto.conf`. Toujours valider avec `sudo /usr/local/bin/verify-no-loop.sh` après modif des topics bridge.
12. Secrets : ne jamais committer `.env`.
13. **Source de vérité métrique** : les valeurs mesurées par Victron (D-Bus/MQTT) et lues sur RS485 sont **prioritaires sur tout calcul dérivé**. Ne jamais remplacer une mesure firmware par un V×I recalculé, ni écraser un champ direct par un agrégat système. Les sommes (`solar_total = mppt+pvinv`) sont OK car ce sont des agrégats explicites, pas des recalculs d'une valeur déjà disponible.
14. **Dashboards Grafana** : les 21 JSON dans `contrib/grafana/dashboards/` doivent être au format **provisioning** (pas export). Ne jamais inclure `__inputs`/`__requires`. Le datasource UID doit être `daly-metrics` (pas `${datasource}`). `scripts/deploy-pi5.sh` déploie automatiquement.
15. **CI** : `.github/workflows/ci.yml` (build natif + tests + `clippy -D warnings` + cross-build aarch64/armv7) garde le code vert. Toolchain épinglée dans `rust-toolchain.toml` (1.94.1). Le cross-build armv7 n'utilise **jamais** `target-cpu=native` (cf. SIGILL §8). Garder clippy propre ; pour faire taire un lint, `#[allow(...)]` ciblé.
16. **Supervision (fail-fast)** : les boucles de service longue durée passent par `spawn_critical` (helper dans chaque binaire ; `supervise.rs` pour energy-manager). Si une boucle retourne (ou panique, via `panic=abort`), le process s'arrête → redémarrage par systemd (`Restart=on-failure`) / runit. **Ne jamais** `spawn_critical` une tâche transitoire (one-shot, timer, traitement par-snapshot) : elle se termine normalement et provoquerait un exit. Conséquence : plus de bridge/poll mort silencieux pendant que le service paraît « up ».
17. **Réouverture port série** : `SharedBus::reopen()` rouvre `/dev/ttyUSB0` après déconnexion USB / ré-énumération. `poll_loop` la déclenche sur `DalyError::Serial` **et** `DalyError::Io` (backoff + reopen). Bus partagé → ET112/ATS/PRALRAN repartent aussi. Plus besoin de redémarrer le service à la main après un débranchement USB.

---

## 10. GUIDES COMPLÉMENTAIRES (lire sur demande)

> 📐 **Point d'entrée : [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)** — vue d'ensemble + index complet.

| Besoin | Document |
|--------|----------|
| **Vue d'ensemble système + index de toute la doc** | `docs/ARCHITECTURE.md` |
| Serveur principal (RS485, protocole Daly, API REST/WS, dashboard SSR) | `docs/app-daly-bms-server.md` |
| energy-manager (modules `logic/`, décisions Rust pur `rules.rs`, modifier/ajouter/retirer) | `docs/app-energy-manager.md` |
| Bridge Venus OS + ajouter un device D-Bus + déploiement GX (aarch64 Cortex-A53) | `docs/app-dbus-mqtt-venus.md` |
| Déployer (Pi5 + GX), procédures détaillées, restauration git | `docs/deploiement-exploitation.md` |
| Architecture redb (schéma, tiering) + historique migration VM→redb | `docs/metriques-redb-architecture.md` |
| Catalogue des métriques + requêtes & conformité PromQL | `docs/metriques-promql-reference.md` |
| Grafana — 23 dashboards (liste, datasource, provisioning) | `docs/grafana-dashboards.md` |
| MQTT / Mosquitto (topics, bridge, anti-boucle, migration Docker→natif) | `docs/mqtt-mosquitto.md` |
| Alertes (AlertEngine natif, règles, hysteresis, notifications) | `docs/alertes.md` |
| **AlertEngine v2 — règles PromQL** (en production en **observation** depuis le 14/12/2026, étape A3). **Reprise de session → lire ce doc en entier.** | `docs/TRANSITION-alertengine-v2.md` |
| Ajouter un appareil / BMS Daly, ATS CHINT, ET112, PRALRAN | `docs/integration-materiel.md` |
| **Clim Toshiba SHORAI EDGE — VOIE RETENUE = firmware RUST natif ESP32** (protocole SUZUMI CN22 vérifié vs pedobry + o0Zz ; PAS ESPHome). **Reprise de session → §0 du doc.** Crate détaché `firmware/toshiba-suzumi-rs/` (couche protocole pure faite + testée host ; ESP32 en attente matériel). Test : `cargo test --manifest-path firmware/toshiba-suzumi-rs/Cargo.toml` | `docs/toshiba-suzumi-rs-plan.md` |
| Clim Toshiba / FP2 — **référence opérationnelle des ponts & crates** (contrat MQTT, carte des composants A–E, pipeline présence, HomeKit **D** vs Matter **E**, commandes/tests). Allège le plan. | `docs/toshiba-bridges.md` |
| Clim Toshiba — **référence câblage/MQTT** (BOM, brochage CN22, topics `santuario/toshiba`, module EM `logic/toshiba_ac`, conso Tongou) — ⚠️ voie ESPHome **non retenue**, YAML §4 obsolète | `docs/integration-toshiba-shorai-esphome.md` |
| **Infrastructure Matter/Thread (OTBR Pi5 + XIAO nRF54LM20A)** — plan validé 2026-07-12. Outillage Mac/Pi5 **préparé** (voir §0bis ci-dessous) ; matériel (XIAO, SMHUB) en attente de livraison. | `docs/PLAN-INFRASTRUCTURE-MATTER-THREAD.md` |
| Pilotage Toshiba par XIAO en **Matter-over-Thread direct** (2ᵉ projet, **parallèle** au firmware ESP32+MQTT ci-dessus — pas un brouillon obsolète) | `docs/Infrastructure-Thread.md` |
| Dépannage, netdiag réseau, debug onduleur/SmartShunt, memory-leak | `docs/diagnostic-depannage.md` |
| **Audit robustesse 2026-06** — 18 axes (§3-§18 implémentés ; §1-§2 sécurité en attente d'action utilisateur) | `docs/audit-robustesse-2026-06.md` |
| **Incident 2026-07-09** — boucle de crash au reboot (récupération redb > TimeoutStartSec) : diagnostic, cause racine, 3 correctifs, récupération historique, prévention (UPS) | `docs/incident-2026-07-09-reboot-redb.md` |
