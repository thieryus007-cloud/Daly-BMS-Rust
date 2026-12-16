# Transition — BLE sur le Pi5, sans Home Assistant

Objectif de l'utilisateur (décision du 15/12/2026) : pouvoir retirer Home Assistant. Le BLE
d'abord : les portes XIAO (BTHome) sont reçues par le Pi5 lui-même et par les relais BLE
ESPHome, décodées sur le Pi5 et publiées sur MQTT. Matter ensuite, avec
[matter-rust](https://github.com/phunapps/matter-rust) sur le Pi5, une fois le BLE en place.

Règles : tests uniquement sur le Pi5 ; ne jamais casser les services de production ; aucun
secret dans le dépôt ; flash des relais ESPHome = accord explicite de l'utilisateur, commandes
ESPHome sous PowerShell uniquement.

---

## 1. État

| Élément | État |
|---------|------|
| Passerelle `ble-gateway` | **En service sur le Pi5** (`ble-gateway.service`, activé au démarrage, utilisateur système `ble-gateway`) : écoute passive sur `hci0` et `hci1`, relais sur `ble/relay/+/bthome`, publication sous `santuario/ble/`, bilan toutes les 60 s sur `santuario/ble/gateway/stats`. 25 tests ; installation au § 3.2 |
| Dongle USB du Pi5 | TP-Link UB500 en `hci1` : reçoit les trois portes alimentées, à condition des réglages du § 3.1 |
| BlueZ du Pi5 | `bluetoothd` en mode expérimental et écoute du moniteur de publicités à 100 % (`/etc/bluetooth/main.conf`, sauvegardes `main.conf.bak-20261215` et `.bak-20261215b`) |
| Relais ESPHome | `xiao-ble-proxy-1`, `-2` et `-4` **flashés avec `ble-mqtt.yaml`** : publient les trames BTHome vers le Pi5 (MQTT) en plus de l'API native vers HA, ainsi que leurs mesures de gestion ; heure prise sur le Pi5, plus de redémarrage sans client API. `xiao-ble-proxy-3` **débranché**, pas flashé (voir § 4) |
| Page « Relais BLE » (`/dashboard/ble` de daly-bms-server) | **En service** depuis le 16/12 (08:16), avec le diagnostic des relais depuis 11:07 ; `main` @ `c04871e`, déployée avec l'accord de l'utilisateur ; retour arrière : § 4.1 |
| NeoMind | Type `Porte_XIAO_BLE` et les 13 portes déclarées enregistrés (`ble_<id>`), lus directement sur `santuario/ble/<id>/frame` (§ 4.2) |
| Home Assistant | Inchangé : reçoit toujours les portes par l'API native des relais |
| Heure du réseau local | chrony sur le Pi5, serveur pour 192.168.1.0/24 (§ 6) |

## 2. Appareils et radios

| Élément | Détail |
|---------|--------|
| Portes XIAO | 13 déclarées dans HA (intégration `bthome`), dont 3 en nRF52840 (F97B, 5F51, 1CF3). Toutes ne sont pas alimentées : le 15/12, seules E818 (unité 01, branchée sur un port USB du PC), A6F1 et 499C émettent |
| Trames | BTHome v2 en clair (aucune clé), publicité classique non connectable, en-tête 0x44 (déclenchée). Trame A à chaque mouvement ou changement d'angle, au retour au repos et en heartbeat toutes les heures : activité, mouvement, tamper, vibration, bouton, tangage, roulis, lacet. Trame B toutes les 15 min : batterie, température, tension, batterie faible (+ nom « XIAO-DOOR »). Trame C juste après chaque trame A de mouvement, d'angle ou de heartbeat : accélération et gyroscope (magnitudes), accélération signée par axe. Rafale de 700 ms par trame. Source : firmware `xiao_door_sensor` (dépôt séparé). Les 13 portes exposent les mêmes mesures dans HA. Le lacet reste saturé à ±3276,7° sur les trois portes alimentées, dans HA aussi : le firmware cumule l'intégration du gyroscope et la borne à l'int16 (`clamp_i16`) ; point du projet XIAO, valeur inutilisable en l'état |
| `hci0` | Radio interne du Pi5 : Cypress, Bluetooth 5.0 sur UART, LE 1M seulement. N'a reçu aucune trame des portes en 65 min d'écoute brute (15/12) ; reçoit les appareils du voisinage |
| `hci1` | Dongle TP-Link UB500 (Realtek RTL8761BU, Bluetooth 5.1, USB, branché le 15/12 à 13:34 UTC) : LE 1M, 2M et Coded. Arrivé bloqué par rfkill ; débloqué, état enregistré par systemd (`/var/lib/systemd/rfkill/platform-xhci-hcd.1-usb-0:1:1.0:bluetooth` = 0, valable sur ce port USB ; non vérifié par un redémarrage réel). Le script de préparation de la passerelle le débloque aussi |
| Appareils Victron | 9 adresses émettent la lecture instantanée Victron (données constructeur 0x02E1), dont un qui change de contenu environ 300 fois par minute : sonde utile pour mesurer une réception. Lecture directe des Victron en BLE : piste pour plus tard |
| Relais ESPHome | `xiao-ble-proxy-1` à `-4` (192.168.1.31 à .34), configuration dans `C:\ncs\projects\xiao_esp32s3_ble_proxy`. L'API native n'envoie les publicités BLE qu'à un seul abonné, le plus récent prenant la place (`bluetooth_proxy.cpp`, `subscribe_api_connection`) : le Pi5 ne peut pas les lire par cette voie tant que HA est branché, d'où l'envoi MQTT ci-dessous. Heure prise sur le Pi5 (§ 6) |
| Usage dans HA | Aucune automatisation, aucun script, aucun tableau de bord enregistré n'utilise les portes (recherche du 15/12) : HA ne fait que les afficher |

## 3. Passerelle `ble-gateway`

Code : [contrib/ble-gateway/](../contrib/ble-gateway/). Python, paquets Debian `python3-bleak`
(installé le 15/12 avec `python3-dbus-fast`, sans mise à jour d'autres paquets) et
`python3-paho-mqtt`.

| Élément | Détail |
|---------|--------|
| Entrées | Les adaptateurs `hci0` et `hci1` par BlueZ (D-Bus), en écoute passive par moniteur de publicités (`BLE_SCAN_MODE=passive`, voir § 3.1) : rien n'est émis ; les relais ESPHome sur `ble/relay/<relais>/bthome` (JSON `mac`, `rssi`, `data` en hexadécimal) |
| Décodage | [bthome.py](../contrib/ble-gateway/bthome.py) : BTHome v2 complet, table des objets reprise de la bibliothèque de référence `bthome-ble` 3.27.1 ; trames chiffrées refusées. Noms répétés numérotés comme dans HA (`rotation_1`…, `acceleration_1`…) ; profil `xiao_door` : `activity`, `pitch`, `roll`, `yaw`, `accel_magnitude`, `accel_x/y/z` |
| Doublons | Une trame entendue plusieurs fois (rafale de 700 ms) ou par plusieurs récepteurs (même appareil, même numéro de paquet, mêmes octets, moins de 30 s) n'est publiée qu'une fois |
| Appareils non déclarés | Ignorés (comptés et signalés une fois dans le journal) : des appareils BTHome du voisinage pourraient émettre plusieurs trames par seconde. `BLE_PUBLISH_UNKNOWN=1` les publie ; sans liste d'appareils, tout est publié |
| Sorties | Sous `santuario/ble/<mac sans « : », minuscules>/` : `frame` (chaque nouvelle trame, non conservé), `state` (dernier état, toutes trames confondues, conservé), `status` (`online`, ou `offline` après 40 min sans trame ; conservé). `santuario/ble/gateway/status` : `online`/`offline` (testament MQTT). `santuario/ble/gateway/stats` (conservé, toutes les 60 s) : compteurs depuis le démarrage, appareils en ligne, dernière publicité reçue par récepteur (`hci1`, `relay:<relais>`, secondes Unix). Préfixe non transmis au Cerbo |
| Surveillance | Écoute passive : si aucun adaptateur n'a reçu de trame BTHome depuis 30 min, le service s'arrête et systemd le redémarre (`Restart=on-failure`). Un adaptateur seul peut n'entendre aucune porte (`hci0`). Écoute active : chaque adaptateur doit recevoir une publicité toutes les 5 min |
| Appareils | `/etc/ble-gateway/devices.json` sur le Pi5 (adresses du site, hors dépôt ; modèle : [devices.example.json](../contrib/ble-gateway/devices.example.json)) : nom, zone et profil des 13 portes, repris de HA |
| Unité | [ble-gateway.service](../contrib/ble-gateway/ble-gateway.service) : utilisateur système `ble-gateway` ([ble-gateway.sysusers](../contrib/ble-gateway/ble-gateway.sysusers)), système de fichiers en lecture seule, réseau limité à localhost, mémoire 96 Mo au plus (non appliqué tant que le noyau a `cgroup_disable=memory`). Pas de `DynamicUser` : le Pi5 n'a pas le module NSS `systemd` (`passwd: files`), `dbus-daemon` ne résout pas un UID dynamique et coupe la connexion au bus (« Transport endpoint is not connected »). Avant la passerelle, [ble-adapters-setup.sh](../contrib/ble-gateway/ble-adapters-setup.sh) en root : déblocage rfkill, retrait du PHY LE Coded ; `btmgmt` y reçoit un tube vide en entrée, car il reste bloqué quand son entrée est `/dev/null` (cas sous systemd). Redémarre avec `bluetooth.service` (`PartOf`) |
| Tests | `python3 -m unittest -v test_ble_gateway`, depuis le dossier du code (25 tests : trames A, B et C du firmware, profil, refus, motifs du moniteur selon la règle de BlueZ, doublons, appareils non déclarés, état cumulé, hors ligne et retour, surveillance active et passive, messages des relais, bilan) |
| Diagnostic | [btsnoop_bthome.py](../contrib/ble-gateway/btsnoop_bthome.py) : décode les trames BTHome d'une capture `btmon -w` (rapports classiques et étendus) |

### 3.1 Réception par les adaptateurs du Pi5

Réglages nécessaires, tous en place sur le Pi5 :

| Réglage | Raison (vérifiée) |
|---------|-------------------|
| Écoute passive par moniteur de publicités BlueZ, au lieu de la recherche (« discovery ») | En recherche active, le noyau demande au contrôleur de filtrer les doublons (`hci_active_scan_sync`), sauf si un moniteur est enregistré ou si le contrôleur est marqué « filtrage strict » (cas de `hci0`). Le filtre du Realtek de `hci1` est indexé sur l'adresse seule : une fois un appareil rapporté, ses publicités suivantes sont supprimées jusqu'à la relance du balayage (toutes les 10,24 s), même si les données changent. Mesure sur 2 min avec la sonde Victron : 294 contenus distincts par minute sans filtre, 0,5 avec. Avec un moniteur, le noyau désactive le filtre |
| `Experimental = true` dans `/etc/bluetooth/main.conf` (`[General]`) | L'interface des moniteurs (`AdvertisementMonitorManager1`) n'existe qu'en mode expérimental. Filtrage par motifs fait dans `bluetoothd` (aucun déchargement dans le contrôleur) |
| Motifs sur l'octet d'information BTHome v2 (0x40, 0x41, 0x44, 0x45) | BlueZ compare un motif « service data » aux données qui suivent l'UUID, sans vérifier l'UUID (`src/shared/ad.c`, `match_service`, BlueZ 5.82) ; un motif `d2 fc` ne reconnaît donc jamais rien. La passerelle vérifie l'UUID 0xFCD2 elle-même |
| `ScanIntervalAdvMonitor=0x0012`, `ScanWindowAdvMonitor=0x0012` (`[LE]`, pas de 0,625 ms) | Par défaut, le noyau n'écoute que 30 ms sur 60 en écoute par moniteur. Les portes arrivent faibles (−82 à −102 dBm sur `hci1`) et ne répètent chaque trame que 5 à 7 fois (rafale de 700 ms, intervalle 100 à 150 ms) |
| PHY LE Coded retiré du balayage de `hci1` (`btmgmt phy`, par le script de préparation) | Le noyau ajoute le Coded dès que l'adaptateur le propose, avec une fenêtre trois fois plus longue que le 1M (`hci_le_set_ext_scan_param_sync`) ; les portes émettent en 1M. `bluetoothd` remet le Coded à chaque redémarrage. Si des appareils en Coded arrivent un jour (publicité étendue longue portée), revoir ce réglage |

Mesures sur `hci1` (15/12, portes E818, A6F1 et 499C ; trames émises comptées par les numéros de paquet) :

| Configuration | Trames reçues |
|---------------|---------------|
| Capture brute `hcitool lescan --passive --duplicates` (classique, sans filtre), 60 min | 16 sur 18 |
| Recherche BlueZ active, 1M + Coded, 25 min | 4 sur 7 |
| Recherche BlueZ active, 1M, 60 min | 19 sur 32 (le contrôleur n'a rapporté que ces 19) |
| Écoute passive par moniteur, 1M, cycle par défaut (30 ms sur 60), 11 min | 3 sur 3 |
| Écoute passive par moniteur, 1M, 100 %, `hci0` + `hci1`, 60 min (configuration retenue) | 25 sur 32 : 499C 12 sur 13, E818 9 sur 13, A6F1 4 sur 6 ; rafales de mouvement complètes ; trames B 7 sur 12. Tout vient de `hci1` |

Sur cette dernière heure :

- Rien ne se perd dans le Pi5 : le contrôleur a rapporté exactement les 25 trames publiées, et `hci1`
  a écouté sans interruption (aucun trou de plus de 0,3 s dans son flux de rapports, aucune commande
  HCI hormis le démarrage et l'arrêt). Aux instants des trames manquées, il recevait les autres
  appareils comme d'habitude.
- Une trame reçue l'est avec 3 à 5 publicités sur 5 à 7 ; une trame manquée ne l'est pas du tout.
- Les relais (vus par HA) ont reçu toutes les trames B manquées par le Pi5, et le Pi5 en a reçu que
  les relais avaient manquées : ensemble, 12 trames B sur 12. D'où la fusion des deux sources dans
  la passerelle (§ 3, doublons par numéro de paquet).

Outils de mesure : [btsnoop_bthome.py](../contrib/ble-gateway/btsnoop_bthome.py) sur une capture
`btmon -w` prise pendant que la passerelle tourne ; pour un essai rapide d'un réglage de balayage,
compter les contenus distincts par minute d'un appareil Victron (environ 300 sans perte).

### 3.2 Installation sur le Pi5

Prérequis : réglages de `main.conf` du § 3.1, paquets du § 3. Depuis `contrib/ble-gateway/` :

```sh
sudo install -d -m 755 /opt/ble-gateway /etc/ble-gateway /etc/sysusers.d
sudo install -m 644 ble_gateway.py bthome.py btsnoop_bthome.py ble-adapters-setup.sh /opt/ble-gateway/
sudo install -m 644 ble-gateway.sysusers /etc/sysusers.d/ble-gateway.conf
sudo systemd-sysusers /etc/sysusers.d/ble-gateway.conf
sudo install -m 644 devices.json /etc/ble-gateway/devices.json   # liste réelle, hors dépôt
sudo install -m 644 ble-gateway.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now ble-gateway
```

Contrôles : `journalctl -u ble-gateway` (« écoute BLE démarrée sur hci0 / hci1 ») ;
`mosquitto_sub -v -t 'santuario/ble/#'`. Lecteurs de `santuario/ble/` et `ble/relay/`, en
lecture seule : NeoMind (états des portes, § 4.2) et, une fois déployée, la page « Relais BLE »
de daly-bms-server (§ 4.1), qui publie seulement la commande de redémarrage d'un relais. Le
pont mosquitto vers le Cerbo ne transmet aucun de ces topics. Mise à jour du code : mêmes
commandes `install` pour les fichiers `.py`, puis `sudo systemctl restart ble-gateway`
(copie de l'avant-dernière version : `/opt/ble-gateway/ble_gateway.py.bak-20261215-avant-stats`).

## 4. Relais ESPHome vers MQTT

`C:\ncs\projects\xiao_esp32s3_ble_proxy\ble-mqtt.yaml`, inclus par chaque `proxy-N.yaml`
(`packages`, à côté de `common.yaml`) : client MQTT anonyme vers le Pi5 (192.168.1.141:1883),
sans découverte HA (`discovery: false`, `discover_ip: false`) ni journal sur MQTT, sans
redémarrage si le broker est injoignable (`reboot_timeout: 0s`, au lieu de 15 min par défaut),
et un `on_ble_advertise` qui ne publie que les trames BTHome sur `ble/relay/<relais>/bthome`.
Statut conservé sur `ble/relay/<relais>/status` (`online` / `offline`). L'API native et
`bluetooth_proxy` restent : HA et le Pi5 reçoivent en parallèle pendant la transition.

Sans Home Assistant (`common.yaml`) : heure prise sur le Pi5 (`time: platform: sntp`,
serveur 192.168.1.141, § 6) au lieu de HA, et `api: reboot_timeout: 0s` (sinon le relais
redémarre toutes les 15 min sans client de l'API native).

Mesures de gestion, publiées sous `ble/relay/<relais>/` (conservées ; une valeur texte par
topic, toutes les 60 s) : `uptime` (secondes depuis le démarrage), `wifi_rssi` (dBm),
`version` (version ESPHome, empreinte de configuration et date de compilation), `ip`,
`adverts` (publicités BLE reçues depuis le démarrage, toutes sortes), `bthome_count` (trames
BTHome relayées). Commande : `PRESS` sur `ble/relay/<relais>/restart` redémarre le relais
(bouton `restart` d'ESPHome) ; jamais en message conservé, sinon le relais redémarrerait à
chaque reconnexion.

Diagnostic (composant ESPHome `debug`, dans `ble-mqtt.yaml` ; seulement sur les relais
téléversés depuis le 16/12, voir le tableau) : `reset_reason` (raison du dernier démarrage,
publiée au démarrage : « Reboot request from <composant> » pour un redémarrage demandé par un
composant d'ESPHome : `wifi` après 15 min sans Wi-Fi, `restart.button` pour la commande
`PRESS` (page du Pi5 ou bouton de HA), `esphome.ota` pour un téléversement ; sinon `exception/panic`,
`task watchdog`, `brownout`, `power-on event`… ; « software via esp_restart » si le firmware
précédent n'avait pas ce composant), `heap_free`, `heap_min_free` (minimum depuis le
démarrage), `heap_block` (plus grand bloc libre), en octets, et `loop_time` (plus longue
boucle principale de la dernière minute, ms). La page du Pi5 les affiche (§ 4.1) ;
HA les reçoit aussi (5 entités).

ESPHome 2026.8.0 ; avec `debug` : RAM 40,4 %, flash 72,0 % (1 321 851 octets). Compilation et
téléversement : `python -m esphome compile proxy-N.yaml`, puis
`python -m esphome upload proxy-N.yaml --device <IP>`, sous PowerShell uniquement, après
contrôle de l'adresse MAC de l'IP visée.

Chaîne vérifiée de bout en bout : trames d'une porte publiées par la passerelle avec
`"via": "relay:xiao-ble-proxy-1"`, et la même trame reçue au même instant par HA par l'API
native. Après le téléversement des builds actuels : mesures publiées par les trois relais,
durées de fonctionnement cohérentes avec l'heure du téléversement (pas de redémarrage ni de
retour arrière), chaque relais listé par `sudo chronyc clients` du Pi5, et `sw_version` des
trois appareils dans HA = date de compilation. HA reçoit aussi les mesures de gestion par
l'API native (7 entités par relais, dont le bouton « Redemarrer »).

Les adresses MAC des relais (contrôle avant téléversement) sont dans les notes locales du
projet des relais, pas dans ce dépôt public.

| Relais | IP | Zone dans HA | Firmware (compilation) |
|--------|----|--------------|------------------------|
| `xiao-ble-proxy-1` | 192.168.1.31 | Quatrième | 2026.8.0 (2026-12-15 21:03:37) : MQTT, mesures de gestion, heure du Pi5 |
| `xiao-ble-proxy-2` | 192.168.1.32 | Cuisine | 2026.8.0 (2026-12-15 21:07:34) : MQTT, mesures de gestion, heure du Pi5 |
| `xiao-ble-proxy-3` | 192.168.1.33 | Chambre | 2026.8.0 (2026-09-01), **sans MQTT** — **débranché** depuis le 15/12 (utilisateur) : injoignable, alors que HA affiche toujours son intégration « chargée ». `proxy-3.yaml` inclut déjà `ble-mqtt.yaml` : à téléverser quand il sera rebranché |
| `xiao-ble-proxy-4` | 192.168.1.34 | non renseignée | 2026.8.0 (2026-12-16 08:51:22, téléversé à 08:55) : MQTT, mesures de gestion, heure du Pi5, diagnostic `debug` |

### 4.1 Page « Relais BLE » du Pi5

Page `/dashboard/ble` de daly-bms-server (menu « Relais BLE », entre « Clims Toshiba » et
« ATS CHINT »), rafraîchie toutes les 10 s :

- passerelle : statut, appareils en ligne, trames publiées, doublons, trames invalides,
  appareils non déclarés, dernière trame par récepteur (bilan `santuario/ble/gateway/stats`) ;
- une carte par relais : statut, IP, signal Wi-Fi, durée de fonctionnement, firmware,
  publicités reçues, trames relayées, bouton « Redémarrer » (confirmation demandée, actif
  seulement si le relais est en ligne) ; bloc « Diagnostic » : dernier redémarrage (en rouge
  pour un plantage, en orange pour le redémarrage après 15 min sans Wi-Fi), mémoire libre,
  minimum depuis le démarrage, plus grand bloc libre, boucle la plus longue ; « non publiées
  par ce relais » pour un firmware sans composant `debug` ;
- tableau des portes : statut, dernière trame, récepteur, RSSI, batterie, tension,
  température, tangage et roulis, mouvement, et toutes les valeurs reçues.

API : `GET /api/v1/ble` ; `POST /api/v1/ble/relay/{name}/restart` avec `{"confirm": true}`
(publie `PRESS`, QoS 1, non conservé, sur `ble/relay/<relais>/restart` ; refusé si le relais
est inconnu ou hors ligne). Code : `crates/daly-bms-server/src/ble.rs` (registre, abonnements :
les mesures des relais, `santuario/ble/+/state`, `+/status` et `gateway/stats`, pas les
trames brutes), `src/api/ble.rs`, `templates/ble.html`. Un message conservé remis à
l'abonnement ne reçoit pas d'heure de réception : la page n'affiche que les dates connues
(`last_seen` de la passerelle pour les portes).

Déploiement : procédure de `TRANSITION-alertengine-v2.md` § 5.2 (sauvegarde du binaire,
`--check-config`, `deploy-pi5.sh`), après accord de l'utilisateur. En service depuis le 16/12 à 08:16 ; version actuelle déployée à
11:07 (`main` @ `c04871e`, diagnostic des relais) : seul `daly-bms` redéployé, `energy-manager` redémarré avec lui
(`PartOf=daly-bms.service`, même binaire), `test-api.sh` 22/22. Contrôles faits après
démarrage : `GET /api/v1/ble` (passerelle, 3 relais, portes), page et lien du menu présents
sur les autres pages, refus sans confirmation (400) et pour un relais absent (409), sans
publication ; diagnostic de proxy-4 présent dans `GET /api/v1/ble`, vide pour les relais 1 et 2.
Le bouton « Redémarrer » n'a pas été essayé sur un relais en service.

Retour arrière : `sudo install -m 755 /usr/local/bin/daly-bms-server.bak-20261216-avant-diag
/usr/local/bin/daly-bms-server && sudo systemctl restart daly-bms` (page sans le diagnostic) ;
`…bak-20261216-avant-ble` : binaire sans la page. Un binaire antérieur ignore les topics qu'il
ne connaît pas ; rien d'autre à défaire.

Compilation sur le Pi5 hors `deploy-pi5.sh` : un `bash -c` lancé par `nohup setsid` ne charge
pas `~/.cargo/env` (« rustup: not found ») ; le préfixer par `. $HOME/.cargo/env;`.

### 4.2 NeoMind

Type `Porte_XIAO_BLE` (20 mesures, libellés et unités) et un appareil `ble_<id>` par porte
déclarée dans `/etc/ble-gateway/devices.json` (13), créés par
[neomind_devices_setup.py](../contrib/neomind-bridge/neomind_devices_setup.py) :

```sh
# identifiants administrateur NeoMind en JSON sur l'entrée standard, jamais en argument
python3 -I neomind_devices_setup.py --ble-devices /etc/ble-gateway/devices.json
```

NeoMind lit directement `santuario/ble/<id>/frame` par son connecteur Mosquitto, en lecture
seule (aucune commande) : une trame réelle par message, déjà réduite à une porte (pas besoin
de `neomind-bridge`). Chaque mesure n'est enregistrée que lorsque la porte l'envoie. Hors
ligne après 40 min sans trame, comme la passerelle (trame batterie toutes les 15 min) ; après
un redémarrage de NeoMind, une porte réapparaît à sa trame suivante.

Pas le topic conservé `state` : le 15/12, à l'ajout des appareils, l'état conservé de 499C est
arrivé avant que NeoMind n'associe le topic à l'appareil ; NeoMind l'a traité comme un appareil
inconnu et a créé un brouillon nommé d'après le champ `mac` du message (rejeté depuis,
`POST /api/devices/drafts/<id>/reject` avec un corps `{}`). Changer le topic d'un appareil ne
désabonne pas l'ancien : redémarrer NeoMind ensuite (`sudo systemctl restart neomind`, qui
redémarre aussi `neomind-bridge`), fait le 15/12 à 21:17. Au redémarrage, NeoMind marque les
appareils existants pour que les champs d'identité d'un message ne les détournent plus vers la
découverte (« legacy 1:1 topic bind » dans son journal).

## 5. Suite

### 5.1 BLE

1. `xiao-ble-proxy-4` : redémarrages et pertes de Wi-Fi d'origine inconnue (§ 5.1.1).
2. `xiao-ble-proxy-3` : téléverser `proxy-3.yaml` quand il sera rebranché (accord de l'utilisateur).
3. Appareils BLE autres que les portes, reçus aujourd'hui par HA via les relais (brosse à dents
   Oral-B, iBeacon) : décider s'ils sont repris. La passerelle ne publie que le BTHome.

#### 5.1.1 `xiao-ble-proxy-4` : redémarrages et pertes de Wi-Fi

Le 16/12, firmware du 15/12 (21:11:49), après 10 h 51 min de fonctionnement sans coupure :

| Heure | Source | Fait |
|-------|--------|------|
| 08:07:28 | HA (API native) | Dernière durée de fonctionnement normale (39 064 s), signal Wi-Fi −58 dBm |
| ≈ 08:07:40 | MQTT | Redémarrage : reconnexion à 08:07:43 alors que le broker tenait encore l'ancienne session, durée publiée 3 s. Aucune commande de redémarrage : bouton HA jamais pressé, page du Pi5 pas encore en service, aucun message conservé sur `…/restart` |
| 08:09:29 | HA | Relais indisponible (API native) |
| 08:17:53 | HA (réseau UniFi) | Client Wi-Fi absent |
| 08:18–08:26 | Pi5 | Statut `offline`, aucun message MQTT, pas de réponse au ping, ARP `INCOMPLETE` |
| 08:27:04 | MQTT | Nouveau démarrage (durée 2 s), de nouveau en ligne ; relais 1 et 2 sans redémarrage |

Le second démarrage correspond au redémarrage d'ESPHome après 15 min sans Wi-Fi
(`wifi: reboot_timeout`, valeur par défaut, non réglée dans `common.yaml`), si le Wi-Fi a été
perdu vers 08:12 ; non prouvé sans le journal du relais. La cause du premier redémarrage est
inconnue : le relais ne publie pas la raison du redémarrage.

Historique UniFi dans HA (`sensor.xiao_ble_proxy_<n>_rx`, 10 jours) : en plus des coupures
communes aux trois relais, aux mêmes horodatages (06/12, 07/12, 14/12), proxy-4 seul a été
hors du Wi-Fi du 09/12 08:16 au 11/12 16:33 (56 h) et le 16/12.

Diagnostic en place sur proxy-4 depuis le 16/12 08:55 (§ 4, composant `debug`). À la prochaine
coupure, lire `ble/relay/xiao-ble-proxy-4/reset_reason` (conservé) ou l'entité HA « Raison du
redemarrage » : `Reboot request from wifi` confirme le redémarrage après 15 min sans Wi-Fi ;
`exception/panic`, `task watchdog` ou `brownout` désignent un plantage ; `heap_min_free`
montre si la mémoire s'est épuisée. Valeurs après le téléversement : `heap_free` ≈ 153 800,
`heap_min_free` 145 404, `heap_block` 106 496 octets, `loop_time` 26 ms (112 ms pendant le
démarrage). Ces mesures sont sur la page du Pi5 (§ 4.1) ; le 16/12 à 10:44, `heap_min_free`
était descendu à 114 416 octets.

`feat/ble-pi5` (avec `docs/neomind-passerelle-ble`) est fusionnée dans `main` : PR #678 jusqu'à
`04b4528`, puis fusion `3301b01` le 15/12.

### 5.2 Retrait de Home Assistant : ce que HA fait encore

Inventaire des intégrations et automatisations de HA (15/12). Réglé pour le BLE : réception des
portes, heure et redémarrage des relais (§ 4, § 6).

| Élément | Dans HA | À faire avant le retrait |
|---------|---------|--------------------------|
| Température de la chambre 2 vers la régulation Shorai-32 | Automatisation active : toutes les 5 min, température du capteur Matter (Thingy:53, Thread) publiée sur `santuario/toshiba_rules/room/Shorai-32` (conservé) | Bloquant : sans elle, `energy-manager` n'a plus la température de la pièce. Remplacer la source (contrôleur Matter sur le Pi5 avec matter-rust, ou capteur BTHome lu par la passerelle) |
| Matter et Thread | Intégrations `matter` et `thread` (capteur Matter ci-dessus) | matter-rust sur le Pi5 : [TRANSITION-matter-pi5.md](TRANSITION-matter-pi5.md) |
| Appareils ESPHome hors relais | Radars HLK-LD6001A et LD6001B, radar MR60BHA2, 4 caméras `xiao-cam`, par l'API native ; carte des radars (`radar_map_manager`, intégration ajoutée) | Envoi MQTT (comme les relais) ou autre lecture ; `api: reboot_timeout: 0s` sur chacun avant le retrait |
| Automatisations DEYE (`deye_surproduction.yaml`) | Actives, mais elles agissent sur les entités de l'intégration `solarman`, désactivée par l'utilisateur : sans effet | Rien à reprendre : la commande du DEYE est dans `energy-manager` (`deye_command`). À supprimer avec HA |
| Export quotidien des entités | Automatisation vers un script interne à HA | Sans objet sans HA |
| Doublons du Pi5 | Shelly, Tasmota, Victron (GX et VRM), MQTT : le Pi5 les lit déjà | Vérifier qu'aucun affichage utile n'existe que dans HA |
| Autres intégrations | Sonos, réseau UniFi, compteur gPlug, météo, application mobile (notifications), Node-RED, go2rtc, serveur MCP (accès de Claude à HA) | Décider, une par une, de leur remplacement ou de leur abandon |

## 6. Heure du réseau local

Le Pi5 sert l'heure au réseau local avec chrony (paquet Debian, qui remplace
`systemd-timesyncd`) : client du pool Debian comme avant, serveur pour 192.168.1.0/24,
et son horloge reste servie (strate 10) si Internet est coupé.
[chrony-lan.conf](../contrib/ble-gateway/chrony-lan.conf) va dans `/etc/chrony/conf.d/lan.conf`.
Après un démarrage de chrony, il faut quelques minutes avant que la strate passe de 10 à 3 :
le réglage Debian `maxupdateskew 100` interdit de corriger l'horloge tant que l'estimation
de fréquence est incertaine. Contrôles : `chronyc tracking` (référence et strate),
`sudo chronyc clients` (relais qui interrogent le Pi5). Retour arrière :
`sudo apt-get install systemd-timesyncd` (retire chrony).

Les relais prennent leur heure du Pi5 (`time: platform: sntp`, serveur 192.168.1.141) et ne
redémarrent plus sans client API (`api: reboot_timeout: 0s`).
