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
| Passerelle `ble-gateway` | **En service sur le Pi5** (`ble-gateway.service`, activé au démarrage, utilisateur système `ble-gateway`) : écoute passive sur `hci0` et `hci1`, relais sur `ble/relay/+/bthome`, publication sous `santuario/ble/`. 24 tests ; installation au § 3.2 |
| Dongle USB du Pi5 | TP-Link UB500 en `hci1` : reçoit les trois portes alimentées, à condition des réglages du § 3.1 |
| BlueZ du Pi5 | `bluetoothd` en mode expérimental et écoute du moniteur de publicités à 100 % (`/etc/bluetooth/main.conf`, sauvegardes `main.conf.bak-20261215` et `.bak-20261215b`) |
| Relais ESPHome | `xiao-ble-proxy-1`, `-2` et `-4` **flashés avec `ble-mqtt.yaml`** : publient les trames BTHome vers le Pi5 (MQTT) en plus de l'API native vers HA. `xiao-ble-proxy-3` **débranché**, pas flashé (voir § 4) |
| Home Assistant | Inchangé : reçoit toujours les portes par l'API native des relais |

## 2. Appareils et radios

| Élément | Détail |
|---------|--------|
| Portes XIAO | 13 déclarées dans HA (intégration `bthome`), dont 3 en nRF52840 (F97B, 5F51, 1CF3). Toutes ne sont pas alimentées : le 15/12, seules E818 (unité 01, branchée sur un port USB du PC), A6F1 et 499C émettent |
| Trames | BTHome v2 en clair (aucune clé), publicité classique non connectable, en-tête 0x44 (déclenchée). Trame A à chaque mouvement ou changement d'angle, au retour au repos et en heartbeat toutes les heures : activité, mouvement, tamper, vibration, bouton, tangage, roulis, lacet. Trame B toutes les 15 min : batterie, température, tension, batterie faible (+ nom « XIAO-DOOR »). Trame C juste après chaque trame A de mouvement, d'angle ou de heartbeat : accélération et gyroscope (magnitudes), accélération signée par axe. Rafale de 700 ms par trame. Source : firmware `xiao_door_sensor` (dépôt séparé). Les 13 portes exposent les mêmes mesures dans HA. Le lacet reste saturé à ±3276,7° sur les trois portes alimentées, dans HA aussi : le firmware cumule l'intégration du gyroscope et la borne à l'int16 (`clamp_i16`) ; point du projet XIAO, valeur inutilisable en l'état |
| `hci0` | Radio interne du Pi5 : Cypress, Bluetooth 5.0 sur UART, LE 1M seulement. N'a reçu aucune trame des portes en 65 min d'écoute brute (15/12) ; reçoit les appareils du voisinage |
| `hci1` | Dongle TP-Link UB500 (Realtek RTL8761BU, Bluetooth 5.1, USB, branché le 15/12 à 13:34 UTC) : LE 1M, 2M et Coded. Arrivé bloqué par rfkill ; débloqué, état enregistré par systemd (`/var/lib/systemd/rfkill/platform-xhci-hcd.1-usb-0:1:1.0:bluetooth` = 0, valable sur ce port USB ; non vérifié par un redémarrage réel). Le script de préparation de la passerelle le débloque aussi |
| Appareils Victron | 9 adresses émettent la lecture instantanée Victron (données constructeur 0x02E1), dont un qui change de contenu environ 300 fois par minute : sonde utile pour mesurer une réception. Lecture directe des Victron en BLE : piste pour plus tard |
| Relais ESPHome | `xiao-ble-proxy-1` à `-4` (192.168.1.31 à .34), configuration dans `C:\ncs\projects\xiao_esp32s3_ble_proxy`. L'API native n'envoie les publicités BLE qu'à un seul abonné, le plus récent prenant la place (`bluetooth_proxy.cpp`, `subscribe_api_connection`) : le Pi5 ne peut pas les lire par cette voie tant que HA est branché, d'où l'envoi MQTT ci-dessous. Leur heure vient de HA (`time: platform: homeassistant`) : autre source à prévoir avant le retrait de HA |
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
| Sorties | Sous `santuario/ble/<mac sans « : », minuscules>/` : `frame` (chaque nouvelle trame, non conservé), `state` (dernier état, toutes trames confondues, conservé), `status` (`online`, ou `offline` après 40 min sans trame ; conservé). `santuario/ble/gateway/status` : `online`/`offline` (testament MQTT). Préfixe non transmis au Cerbo |
| Surveillance | Écoute passive : si aucun adaptateur n'a reçu de trame BTHome depuis 30 min, le service s'arrête et systemd le redémarre (`Restart=on-failure`). Un adaptateur seul peut n'entendre aucune porte (`hci0`). Écoute active : chaque adaptateur doit recevoir une publicité toutes les 5 min |
| Appareils | `/etc/ble-gateway/devices.json` sur le Pi5 (adresses du site, hors dépôt ; modèle : [devices.example.json](../contrib/ble-gateway/devices.example.json)) : nom, zone et profil des 13 portes, repris de HA |
| Unité | [ble-gateway.service](../contrib/ble-gateway/ble-gateway.service) : utilisateur système `ble-gateway` ([ble-gateway.sysusers](../contrib/ble-gateway/ble-gateway.sysusers)), système de fichiers en lecture seule, réseau limité à localhost, mémoire 96 Mo au plus (non appliqué tant que le noyau a `cgroup_disable=memory`). Pas de `DynamicUser` : le Pi5 n'a pas le module NSS `systemd` (`passwd: files`), `dbus-daemon` ne résout pas un UID dynamique et coupe la connexion au bus (« Transport endpoint is not connected »). Avant la passerelle, [ble-adapters-setup.sh](../contrib/ble-gateway/ble-adapters-setup.sh) en root : déblocage rfkill, retrait du PHY LE Coded ; `btmgmt` y reçoit un tube vide en entrée, car il reste bloqué quand son entrée est `/dev/null` (cas sous systemd). Redémarre avec `bluetooth.service` (`PartOf`) |
| Tests | `python3 -m unittest -v test_ble_gateway`, depuis le dossier du code (24 tests : trames A, B et C du firmware, profil, refus, motifs du moniteur selon la règle de BlueZ, doublons, appareils non déclarés, état cumulé, hors ligne et retour, surveillance active et passive, messages des relais) |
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
`mosquitto_sub -v -t 'santuario/ble/#'`. Aucun service de production ne s'abonne à
`santuario/ble/` ni à `ble/relay/`, et le pont mosquitto vers le Cerbo ne les transmet pas.

## 4. Relais ESPHome vers MQTT

`C:\ncs\projects\xiao_esp32s3_ble_proxy\ble-mqtt.yaml`, inclus par chaque `proxy-N.yaml`
(`packages`, à côté de `common.yaml`) : client MQTT anonyme vers le Pi5 (192.168.1.141:1883),
sans découverte HA (`discovery: false`, `discover_ip: false`) ni journal sur MQTT, sans
redémarrage si le broker est injoignable (`reboot_timeout: 0s`, au lieu de 15 min par défaut),
et un `on_ble_advertise` qui ne publie que les trames BTHome sur `ble/relay/<relais>/bthome`.
Statut conservé sur `ble/relay/<relais>/status` (`online` / `offline`). L'API native et
`bluetooth_proxy` restent : HA et le Pi5 reçoivent en parallèle pendant la transition.
ESPHome 2026.8.0 ; RAM 40,0 %, flash 70,8 % (1 299 223 octets, +117 Ko : client MQTT et filtre
BTHome). Compilation et téléversement : `python -m esphome compile proxy-N.yaml`, puis
`python -m esphome upload proxy-N.yaml --device <IP>`, sous PowerShell uniquement, après
contrôle de l'adresse MAC de l'IP visée.

Chaîne vérifiée de bout en bout : trames d'une porte publiées par la passerelle avec
`"via": "relay:xiao-ble-proxy-1"`, et la même trame reçue au même instant par HA par l'API
native.

Les adresses MAC des relais (contrôle avant téléversement) sont dans les notes locales du
projet des relais, pas dans ce dépôt public.

| Relais | IP | Zone dans HA | Firmware (compilation) |
|--------|----|--------------|------------------------|
| `xiao-ble-proxy-1` | 192.168.1.31 | Quatrième | 2026.8.0 (2026-12-15 20:17:05), avec MQTT |
| `xiao-ble-proxy-2` | 192.168.1.32 | Cuisine | 2026.8.0 (2026-12-15 20:25:31), avec MQTT |
| `xiao-ble-proxy-3` | 192.168.1.33 | Chambre | 2026.8.0 (2026-09-01), **sans MQTT** — **débranché** depuis le 15/12 (utilisateur) : injoignable, alors que HA affiche toujours son intégration « chargée ». `proxy-3.yaml` inclut déjà `ble-mqtt.yaml` : à téléverser quand il sera rebranché |
| `xiao-ble-proxy-4` | 192.168.1.34 | non renseignée | 2026.8.0 (2026-12-15 20:31:24), avec MQTT |

## 5. Suite

1. `xiao-ble-proxy-3` : téléverser `proxy-3.yaml` quand il sera rebranché (accord de l'utilisateur).
2. Remplacer ce que HA fournit encore : heure des relais (`time: platform: homeassistant`), affichage des portes.
3. Avant de retirer HA : `api: reboot_timeout: 0s` dans `common.yaml`. Sinon, sans client API, chaque relais redémarre toutes les 15 min (défaut ESPHome).
4. Ensuite : Matter avec matter-rust.
