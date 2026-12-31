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
  L'échéance de réponse (30 s) vaut pour chaque morceau du rapport d'amorçage, comme dans chip
  (matter-controller corrigé) : un appareil endormi ne reçoit chaque accusé qu'à son réveil
  suivant, et un amorçage en plusieurs morceaux dépassait une échéance unique.
  File de 1024 rapports par abonnement (matter-controller corrigé, au lieu de 256 : un rapport
  complet de Thingy:53 compte 436 attributs). Si elle déborde malgré tout, la passerelle relit
  tout le nœud, au plus une fois toutes les 5 min.
- Type de l'appareil tiré de ses types Matter (Descriptor) : lampe, prise, bouton, présence,
  climat (température, humidité, pression), contact, serrure, luminosité, autre.
- État réduit en unités SI (W, V, A, kWh, °C, %, hPa, lux) et diagnostic Thread (rôle, voisins,
  qualité des liens). Le RLOC16 d'un routeur antérieur à Matter 1.4 est déduit de ses enfants.
- OTBR interrogés en lecture seule (`GET /node` toutes les 30 s). Le jeu de données Thread
  actif (`GET /node/dataset/active`, qui contient la clé du réseau) n'est lu que pendant une
  mise en service Bluetooth, pour être remis à l'appareil : gardé en mémoire, jamais journalisé,
  publié ni écrit (seuls le nom du réseau et le canal apparaissent dans le journal).

## Sujets MQTT (préfixe `santuario/matter`)

| Sujet | Retenu | Contenu |
|-------|--------|---------|
| `gateway/status` | oui | `online` / `offline` (testament MQTT) |
| `gateway/stats` | oui | version, démarrage, nombre d'appareils, commandes autorisées (`control_allow`, dont `control_auto`), Bluetooth (`ble`), mise en service en cours ou dernière (`commissioning`, voir « Étapes affichées ») |
| `node/<id>/state` | oui | `label`, `kind`, `info`, `available`, `link`, `values`, `thread`, `last_events`, `control`, `actions` (`on_off`, `brightness`, `color_temp`, `color`, `identify`) ; vide = appareil retiré |
| `node/<id>/event` | non | appui de bouton : `endpoint`, `event`, `position`, `presses` ; jamais les événements livrés à l'abonnement (mémoire de l'appareil, appuis faits pendant une coupure) |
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
| `POST /api/commission` `{"code", "label"}` | mise en service, une à la fois : Bluetooth puis Thread si l'appareil s'annonce en Bluetooth, sinon par IP (voir plus bas). Réponse sous 190 s ; au-delà `{"pending": true}` et le résultat arrive dans `gateway/stats` |
| `POST /api/nodes/<id>/command` `{"action": "on" \| "off" \| "toggle" \| "brightness" \| "color_temp", "value"}` | commande, seulement si `[control]` l'autorise ; `brightness` en %, `color_temp` en K |
| `POST /api/nodes/<id>/command` `{"action": "color", "hue", "saturation"}` | couleur (teinte 0–360°, saturation 0–100 %) : `MoveToHueAndSaturation` si la lampe a ce mode, sinon `MoveToColor` en CIE xy (conversion de HA, `color_hs_to_xy`) |
| `POST /api/nodes/<id>/command` `{"action": "identify"}` | l'appareil se signale 15 s (`Identify`) ; seule commande des capteurs |
| `POST /api/nodes/<id>/control` `{"allowed": true \| false}` | autorise ou retire les commandes, sans redémarrage |
| `GET /api/nodes/<id>/commands` | commandes que l'appareil déclare accepter (`AcceptedCommandList`) et actions proposées |
| `POST /api/nodes/<id>/label` `{"label"}` | nom côté Pi5 |
| `POST /api/nodes/<id>/resubscribe` | relance l'abonnement |
| `POST /api/nodes/<id>/ping` | ping IPv6 (4 échos, 12 s au plus) de l'adresse que l'appareil annonce (`GeneralDiagnostics.NetworkInterfaces`) et que le Pi5 route (préfixe Thread des OTBR, réseau local) ; `/usr/bin/ping` sans privilège, jamais vers une adresse fournie par l'appelant ; 4 pings simultanés au plus ; réponse : `address`, `sent`, `received`, `rtt_ms {min, avg, max}`, `sleepy`, `addresses` |
| `POST /api/nodes/<id>/remove` `{"confirm": true, "force"}` | retire la fabric Pi5 de l'appareil (`RemoveFabric` sur notre index ; HA et Apple non touchés), puis oublie le nœud ; `force` : oublier même si l'appareil ne répond pas |

## Mise en service

Un seul geste : saisir le code (QR `MT:…` ou code manuel de 11 chiffres, tirets et espaces
acceptés) dans l'onglet « Mise en service » de la page. La passerelle choisit la méthode.

1. Si `[ble] enabled`, elle cherche l'appareil du code parmi les annonces Bluetooth de mise en
   service (`scan_s`, 15 s ; discriminateur complet pour un QR, ses 4 bits de poids fort pour un
   code manuel).
2. Trouvé (appareil Thread neuf ou réinitialisé, à portée du dongle) : elle lit le jeu de données
   Thread actif sur un OTBR (ceux en ligne d'abord), vérifie qu'il contient canal, PAN ID,
   Extended PAN ID, nom, clé, préfixe mesh-local et horodatage, et, s'il y a déjà des appareils
   Thread, que son Extended PAN ID est celui de leur réseau (attribut
   `ThreadNetworkDiagnostics.ExtendedPanId`) ; puis mise en service Bluetooth (PASE, attestation,
   certificat, réseau Thread, session CASE en IP), 1 à 2 min. Ses commandes
   sont autorisées d'office (voir « Autorisation des commandes »).
   Échec de la seule session CASE (réseau déjà remis à l'appareil) : nouvel essai automatique,
   une fois, dès que l'appareil s'annonce à nouveau en Bluetooth (60 s au plus). Sa cause est
   journalisée par la trace de débogage du module `matter_commissioning::driver::commission`,
   toujours active ; les autres modules de ce crate restent hors du journal (ils tracent le
   contenu des messages, dont le jeu de données Thread).
3. Pas d'annonce Bluetooth : mise en service par le réseau IP, l'appareil doit déjà être sur
   Thread ou en Wi-Fi.
   - Appareil géré par HA : HA ouvre une fenêtre de 5 min (« Partager l'appareil », ou la
     commande WebSocket `matter/open_commissioning_window`) et donne un code. HA garde l'appareil.
   - Appareil Wi-Fi ou Ethernet en mode appairage : le code de son étiquette.

Un appareil neuf n'émet son annonce Bluetooth qu'un temps après sa mise sous tension (souvent
15 min) : le débrancher puis le rebrancher près du Pi5 la relance. L'avancement (étape, puis
résultat) est publié dans `gateway/stats` et affiché par la page ; une requête HTTP abandonnée
n'interrompt pas la mise en service, et un appareil qui aboutit après le délai est rattrapé.

### Autorisation des commandes

Avec `[control] enabled = true`, un appareil est commandable s'il est listé dans `allow`, mis en
service par le Pi5 (`auto_allow_ble`, `auto_allow_ip`, vrais par défaut) ou autorisé depuis la
page. La page peut retirer l'autorisation et la rendre, avec effet immédiat : `auto_allow.json`
garde les appareils autorisés hors de `allow`, `control_off.json` ceux de `allow` dont
l'autorisation est retirée. Un appareil partagé par une autre application reste commandable par
elle aussi.

### Étapes affichées

`commissioning` donne `running`, `attempt` (2 pour le second essai automatique), `step`,
`message`, `steps`, `note`, `advice`, puis `ok` et soit `node_id`, `method`, `control`, soit
`technical` (message de la bibliothèque, sans le code). Chaque étape a `id`, `label`, `state`
(`pending`, `running`, `done`, `failed`), `detail`, `from` et `to` (secondes Unix).

| Étape | Finie quand | Bluetooth | Par IP |
|-------|-------------|:-:|:-:|
| `search` | l'annonce de l'appareil est vue | ✓ | ✓ |
| `dataset` | un OTBR a donné les réglages Thread | ✓ | |
| `link` | l'appareil a accepté le code (session PASE) | ✓ | ✓ |
| `identity` | son certificat de fabricant est vérifié | ✓ | ✓ |
| `access` | le certificat de la fabric Pi5 est installé | ✓ | ✓ |
| `network` | il a rejoint Thread (`ConnectNetworkResponse`) | ✓ | |
| `announce` | son adresse est trouvée par mDNS (60 s au plus) | ✓ | ✓ |
| `finish` | la session CASE est ouverte et la mise en service close | ✓ | ✓ |

`advice` : quoi faire, le plus utile d'abord, selon l'étape et l'erreur (`src/steps.rs`). La
remise à zéro d'usine vient en premier quand l'appareil a rejoint Thread sans jamais
s'annoncer ; un appareil partagé par une autre application n'y est pas invité, elle l'en
retirerait. Par IP, la recherche et l'ouverture de session se suivent dans la bibliothèque :
`search` et `link` se terminent ensemble.

La bibliothèque ne donne que le résultat final : le correctif
`patches/matter-commissioning-0.11.0-progress.patch` lui fait signaler chaque étape
(`set_progress_hook`), sans changer le déroulement.

Adaptateur Bluetooth : `[ble] adapter` (nom BlueZ, `hci1` = dongle USB du Pi5). matter-ble 0.3.4
prend sinon le premier adaptateur listé par BlueZ, dans un ordre non garanti : d'où le correctif
`patches/matter-ble-0.3.4-adapter.patch` (fonction `set_adapter_name`). La recherche est un
balayage actif de quelques secondes sur cet adaptateur ; `ble-gateway`, en écoute passive sur
les deux adaptateurs, continue de recevoir.

La fabric du Pi5 porte l'identifiant fabricant 0xFFF1 (identifiant de test officiel de la CSA :
utiliser celui d'un autre fabricant serait une usurpation) et le libellé `Pi5`, visibles dans
les autres applications.

## Commandes

Désactivées par défaut (`[control] enabled = false`). Règle : un seul automatisme à la fois par
appareil ; avant d'en faire piloter un par le Pi5, retirer son automatisme côté HA. Appareils
commandables : « Autorisation des commandes » plus haut. La page propose « Autoriser les
commandes » sur ceux qui ne le sont pas.

## Installation sur le Pi5 (avec l'accord de l'utilisateur)

```bash
# Compilation (copie de travail sur le NVMe, jamais pendant un build de production).
# Paquet libdbus-1-dev (Bluetooth) ; vendor/ d'abord : matter-ble, matter-controller et
# matter-commissioning téléchargés sur crates.io (empreinte vérifiée) puis corrigés (patches/).
sudo apt install libdbus-1-dev
./prepare-vendor.sh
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

`nodes.json` (même dossier, écrit par le service) retient pour chaque nœud le dernier numéro
d'événement reçu et son profil (types, produit, endormi). L'abonnement ne demande que les
événements suivants (`Node::subscribe_filtered`, matter-controller corrigé) : l'appareil ne
renvoie pas ceux déjà reçus. Ceux qu'il livre dans son rapport d'amorçage (les 3 s qui
suivent chaque abonnement établi) datent d'avant l'abonnement — mémoire de l'appareil, appuis
faits pendant une coupure — : leur numéro est retenu, mais ils ne sont pas publiés comme des
appuis. Le profil sert à classer
les appareils endormis tant qu'ils ne se sont pas réabonnés. Supprimer le fichier ne fait
rien perdre d'autre.

Sur le Pi5, la comptabilité mémoire des cgroups est désactivée (`cgroup_disable=memory`) :
`MemoryHigh` et `MemoryMax` de l'unité n'y ont pas d'effet (mémoire mesurée : environ 7 Mo).

Les versions des dépendances du binaire déployé sont figées par `Cargo.lock`.

`/var/lib/matter-gateway/controller.bin` contient les clés de la fabric du Pi5, en clair :
le garder en 0600, en faire une sauvegarde chiffrée hors dépôt. Le perdre oblige à remettre en
service tous les appareils ; le divulguer donne le contrôle des appareils.

## Tests

```bash
cargo test --release -j 2      # logique pure : types, unités, commandes, OTBR, jeu de données,
                               # code d'appairage, configuration, autorisations d'office
```

Page : `scripts/matter-page-bench` (Chrome sans écran, API simulée).
