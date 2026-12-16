# matter-gateway

Passerelle Matter du Pi5, sans Home Assistant. Contrôleur
[matter-rust](https://github.com/phunapps/matter-rust) (crate `matter-controller` 0.19) avec sa
propre fabric : chaque appareil est ajouté comme administrateur supplémentaire, les autres
administrateurs (HA, Apple) restent en place. Les états sont publiés sur le Mosquitto du Pi5 et
affichés par `daly-bms-server` sur `/dashboard/matter`.

## Fonctionnement

- Un abonnement par appareil : tous les attributs (joker, comme le serveur Matter de HA) et les
  événements du cluster Switch (boutons, urgents). Réabonnement automatique par la bibliothèque ;
  si l'abonnement échoue, nouvel essai après 10 s, puis attente doublée jusqu'à 5 min.
- Type de l'appareil tiré de ses types Matter (Descriptor) : lampe, prise, bouton, présence,
  climat (température, humidité, pression), contact, serrure, luminosité, autre.
- État réduit en unités SI (W, V, A, kWh, °C, %, hPa, lux) et diagnostic Thread (rôle, voisins,
  qualité des liens). Le RLOC16 d'un routeur antérieur à Matter 1.4 est déduit de ses enfants.
- OTBR interrogés en lecture seule (`GET /node` toutes les 30 s). Le jeu de données Thread
  (`/node/dataset/*`, qui contient la clé du réseau) n'est jamais lu.

## Sujets MQTT (préfixe `santuario/matter`)

| Sujet | Retenu | Contenu |
|-------|--------|---------|
| `gateway/status` | oui | `online` / `offline` (testament MQTT) |
| `gateway/stats` | oui | version, démarrage, nombre d'appareils, commandes autorisées |
| `node/<id>/state` | oui | `label`, `kind`, `info`, `available`, `link`, `values`, `thread`, `last_events`, `control` ; vide = appareil retiré |
| `node/<id>/event` | non | appui de bouton : `endpoint`, `event`, `position`, `presses` |
| `otbr/<nom>/state` | oui | `online`, `role`, `partition_id`, `leader_router_id`, `num_routers`, `rloc16`, `error` |

Couleur d'une lampe dans `values` : `color_modes` (`hs`, `xy`, `ct` d'après `ColorCapabilities`),
`color_mode` (mode actif), `color_x`/`color_y`, `hue_deg`/`saturation_pct`, `color_temp_k`. Les
commandes de couleur s'appliquent aussi lampe éteinte (`ExecuteIfOff`).

`<id>` est l'identifiant du nœud dans la fabric du Pi5 (pas celui de HA). Tout est republié à
chaque reconnexion au broker.

## API locale (`127.0.0.1:8091`)

Appelée par `daly-bms-server` (`[matter] gateway_url`), jamais exposée sur le réseau. Le code
d'appairage passe par elle, jamais par MQTT, et n'est ni enregistré ni journalisé.

| Requête | Effet |
|---------|-------|
| `GET /api/health`, `GET /api/nodes`, `GET /api/otbr` | état courant |
| `POST /api/commission` `{"code", "label"}` | mise en service par IP (180 s au plus, une à la fois) |
| `POST /api/nodes/<id>/command` `{"action": "on" \| "off" \| "toggle" \| "brightness" \| "color_temp", "value"}` | commande, seulement si `[control]` l'autorise ; `brightness` en %, `color_temp` en K |
| `POST /api/nodes/<id>/command` `{"action": "color", "hue", "saturation"}` | couleur (teinte 0–360°, saturation 0–100 %) : `MoveToHueAndSaturation` si la lampe a ce mode, sinon `MoveToColor` en CIE xy (conversion de HA, `color_hs_to_xy`) |
| `POST /api/nodes/<id>/label` `{"label"}` | nom côté Pi5 |
| `POST /api/nodes/<id>/resubscribe` | relance l'abonnement |
| `POST /api/nodes/<id>/remove` `{"confirm": true, "force"}` | retire la fabric Pi5 de l'appareil (`RemoveFabric` sur notre index ; HA et Apple non touchés), puis oublie le nœud ; `force` : oublier même si l'appareil ne répond pas |

## Mise en service

Par le réseau IP : l'appareil doit déjà être sur Thread ou en Wi-Fi.

- Appareil géré par HA : HA ouvre une fenêtre de 5 min (« Partager l'appareil », ou la commande
  WebSocket `matter/open_commissioning_window`) et donne un code ; le coller dans l'onglet
  « Mise en service » de la page. HA garde l'appareil.
- Appareil Wi-Fi ou Ethernet en mode appairage : le code de son étiquette.
- Appareil Thread neuf : il faut la mise en service Bluetooth (fonction `ble` de matter-rust),
  pas encore activée ici.

La fabric du Pi5 porte l'identifiant fabricant 0xFFF1 (identifiant de test officiel de la CSA :
utiliser celui d'un autre fabricant serait une usurpation) et le libellé `Pi5`, visibles dans
les autres applications.

## Commandes

Désactivées par défaut (`[control] enabled = false`). Règle : jamais deux pilotes pour un même
appareil. Avant d'ajouter un nœud à `allow`, retirer son pilotage côté HA (automatisations,
scènes, tableaux de bord). La page affiche « Lecture seule » sur les autres cartes.

## Installation sur le Pi5 (avec l'accord de l'utilisateur)

```bash
# Compilation (copie de travail sur le NVMe, jamais pendant un build de production)
nice -n 19 cargo build --release -j 2
sudo install -m 0755 target/release/matter-gateway /usr/local/bin/matter-gateway
# Utilisateur, configuration, racines d'attestation de production (connectedhomeip)
sudo install -m 0644 matter-gateway.sysusers /etc/sysusers.d/matter-gateway.conf
sudo systemd-sysusers /etc/sysusers.d/matter-gateway.conf
sudo install -d -m 0750 -g matter-gateway /etc/matter-gateway
sudo install -m 0640 -g matter-gateway config.example.toml /etc/matter-gateway/config.toml
sudo cp -r <connectedhomeip>/credentials/production/paa-root-certs /etc/matter-gateway/
sudo cp -r <connectedhomeip>/credentials/production/cd-certs /etc/matter-gateway/
# Appareils aux identifiants de test (VID 0xFFF1, ex. Thingy:53 avec l'exemple Nordic) :
# racines de développement publiques, lues seulement au démarrage du service
D=<connectedhomeip>/credentials/development
sudo cp $D/paa-root-certs/Chip-Test-PAA-FFF1-Cert.der $D/paa-root-certs/Chip-Test-PAA-NoVID-Cert.der /etc/matter-gateway/paa-root-certs/
sudo cp $D/cd-certs/Chip-Test-CD-Cert.der /etc/matter-gateway/cd-certs/
sudo chmod -R g+rX /etc/matter-gateway && sudo chgrp -R matter-gateway /etc/matter-gateway
# Service
sudo install -m 0644 matter-gateway.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now matter-gateway
journalctl -u matter-gateway -f
```

Reprendre l'état d'une passerelle de test (fabric déjà créée, appareils déjà mis en service) :
arrêter d'abord le processus de test (jamais deux contrôleurs sur la même fabric), puis copier
`controller.bin` et `labels.json` dans `/var/lib/matter-gateway/` (0700, fichiers 0600,
propriétaire `matter-gateway`) avant le premier démarrage du service. Sans état, le service
crée une nouvelle fabric et les appareils déjà mis en service ne sont plus joignables.

Sur le Pi5, la comptabilité mémoire des cgroups est désactivée (`cgroup_disable=memory`) :
`MemoryHigh` et `MemoryMax` de l'unité n'y ont pas d'effet (mémoire mesurée : environ 7 Mo).

Les versions des dépendances du binaire déployé sont figées par `Cargo.lock`.

`/var/lib/matter-gateway/controller.bin` contient les clés de la fabric du Pi5, en clair :
le garder en 0600, en faire une sauvegarde chiffrée hors dépôt. Le perdre oblige à remettre en
service tous les appareils ; le divulguer donne le contrôle des appareils.

## Tests

```bash
cargo test --release -j 2      # logique pure : types, unités, commandes, OTBR, configuration
```

Page : `scripts/matter-page-bench` (Chrome sans écran, API simulée).
