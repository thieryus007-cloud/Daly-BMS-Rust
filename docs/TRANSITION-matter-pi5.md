# Transition — Matter sur le Pi5, sans Home Assistant

Document de reprise pour une nouvelle conversation. Objectif de l'utilisateur : pouvoir retirer
Home Assistant (HA). Le BLE est fait ([TRANSITION-ble-pi5.md](TRANSITION-ble-pi5.md)) ; vient
maintenant Matter, avec [matter-rust](https://github.com/phunapps/matter-rust) sur le Pi5
(décision du 15/12/2026, [TRANSITION-alertengine-v2.md](TRANSITION-alertengine-v2.md) § 4.3).

État relevé le 16/12/2026. Étapes 1 et 2 faites le 16/12 (§ 3) : matter-rust compile et passe
ses tests sur le Pi5, et une ampoule a été mise en service par IP dans une fabric de test du Pi5,
lue en lecture seule, puis retirée. Aucun service Matter n'est installé ; aucune fabric du Pi5
ne reste sur un appareil.

## 0. Règles de travail (à relire avant toute action)

- Réponses en français. Tests uniquement sur le Pi5 (`pi5compute@192.168.1.141`, clé
  `~/.ssh/id_ed25519_pi5`). Ne jamais casser les services de production : `daly-bms`,
  `energy-manager`, `mosquitto-broker` (le broker s'appelle ainsi, pas `mosquitto`),
  `ble-gateway`, `neomind`, `remootio-mqtt-rs`, `mqtt-homekit-sensors`. Relever les PID avant
  et après chaque action.
- Dépôt public : aucun secret. Pour Matter, sont secrets : les codes d'appairage (QR `MT:…`,
  code manuel à 11 chiffres), le dataset et la clé du réseau Thread, le fichier d'état du
  contrôleur (clés de sa fabric). Ils restent sur le Pi5 (`/etc` ou `/var/lib`, droits 0600),
  jamais dans le dépôt, la doc, la mémoire ou un journal. Pas d'adresse MAC ni d'identifiant
  d'appareil réel dans le dépôt.
- Fusion, envoi sur GitHub et déploiement : chacun avec l'accord explicite de l'utilisateur.
  Jamais `deploy-pi5.sh --apply-config`, jamais un second `daly-bms-server`.
- Ne pas toucher aux appareils côté HA : pas de retrait des fabrics de HA ou d'Apple, pas de
  remise à zéro d'usine, pas de suppression dans HA. Pendant toute la transition, HA continue
  de fonctionner. Exception décidée par l'utilisateur pour l'essai du 16/12 : HA a retiré la
  fabric de test **du Pi5** (`matter/remove_matter_fabric`). Tout autre retrait de fabric :
  avec l'accord de l'utilisateur.
- Le réseau Thread n'est pas à modifier ici : routeurs de bordure ESP32-S3 + H2 (projet séparé,
  `C:\ncs\projects\OTBR-ESP32S3-H2`, règles de reflash propres). `otbr-agent` est installé sur
  le Pi5 depuis juillet mais arrêté et désactivé : le laisser ainsi (il formerait un second
  routeur de bordure, sans radio).
- Actionneurs (lampes, prises, serrure) : le Pi5 commence en lecture seule. Jamais deux
  pilotes pour un même appareil ; NeoMind ne pilote rien.
- Méthode de compilation et de test sur le Pi5 : TRANSITION-alertengine-v2.md § 5.1 (bundle
  git, copie séparée sur le NVMe, `nice -n 19`, `-j 2`). Modèle à suivre pour un service
  passerelle : `contrib/ble-gateway` (utilisateur système dédié, MQTT retenu, page du Pi5).

## 1. État au 16/12/2026

### 1.1 BLE : en place

Portes XIAO (BTHome) reçues sans HA par le Pi5 (dongle UB500) et par les relais ESPHome
1, 2 et 4 (MQTT), décodées par `ble-gateway`, affichées sur `/dashboard/ble` et dans NeoMind.
Restes sans effet sur Matter : relais 3 débranché par l'utilisateur, redémarrages de
`xiao-ble-proxy-4` en observation, Oral-B et iBeacon non repris (décision à prendre).

### 1.2 Contrôleur Matter actuel : HA

- HA OS (machine virtuelle), extension « Matter Server » 9.3.0 (python-matter-server),
  intégrations `matter` et `thread`. Pas d'extension routeur de bordure dans HA.
- 26 appareils Matter, tous sur Thread. Disponibilité dans HA le 16/12 vers 10:50 :

| Modèle | Nombre | Indisponibles dans HA |
|--------|--------|-----------------------|
| IKEA MYGGSPRAY (présence, luminosité, pile) | 10 | 0 |
| IKEA KAJPLATS E27 (ampoule) | 6 | 3 |
| IKEA GRILLPLATS (prise avec mesure d'énergie) | 4 | 3 |
| IKEA MYGGBETT (porte/fenêtre) | 1 | 0 |
| IKEA BILRESA (bouton double) | 1 | 0 |
| Nanoleaf Essentials A19/A60 (ampoule) | 1 | 1 |
| Nanoleaf Sense+ (interrupteur sans fil) | 1 | 1 |
| Serrure Sciener (TTLock, jardin) | 1 | 1 |
| Nordic « Matter Weather Station » (Thingy:53, entrée) | 1 | 0 |

  Une prise GRILLPLATS indisponible dans HA répond pourtant au ping IPv6 depuis le Pi5 :
  le nœud est vivant sur Thread, l'indisponibilité est côté Matter dans HA. Cause non
  recherchée ; même symptôme que celui du Thingy:53 le 18/09/2026 (constat n°5 de ses
  notes, cause alors dans le firmware de l'appareil).
- Fabrics (administrateurs) : la fabric de HA est sur tous les nœuds. Une ampoule KAJPLATS
  a aussi une fabric « Apple Keychain » (Maison d'Apple) ; le mDNS montre deux fabrics
  opérationnelles, environ 15 nœuds annoncés pour HA et 14 pour la seconde. Une prise
  GRILLPLATS n'a que HA, en index 2 (une première fabric a été retirée). La norme impose
  au moins 5 fabrics par appareil : il reste de la place pour une fabric du Pi5. Les trois
  ampoules KAJPLATS disponibles et la prise GRILLPLATS disponible ont toutes deux fabrics
  (Apple en index 1, HA en index 2). **Décision de l'utilisateur (16/12) : la Maison d'Apple
  reste administratrice** là où elle l'est.
- Appareils indisponibles dans HA : ils ne sont pas tous présents physiquement (réponse de
  l'utilisateur, 16/12) ; la liste des appareils réellement en place reste à établir.
- **Point bloquant pour le retrait de HA** : l'automatisation « Température chambre 2 vers
  règles Shorai-32 » publie la température du Thingy:53 (`sensor.entree_matter_accessory_temperature`)
  sur `santuario/toshiba_rules/room/Shorai-32`, conservé, à chaque changement et toutes les
  5 min. `energy-manager` accepte `15.3`, `"15.3"` ou `{"temperature": 15.3}`, de −20 à
  50 °C, et ignore une valeur de plus de 20 min (`ROOM_STALE_S`, la régulation garde alors
  son état). `daly-bms-server` l'enregistre aussi (`toshiba_room_temp_c`).

### 1.3 Réseau Thread « Santuario » vu du Pi5

- Routeurs de bordure annoncés en mDNS (`_meshcop._udp`) : `esp-ot-br-02`, `-03`, `-04`
  (192.168.1.13 à .15). `esp-ot-br-01` (192.168.1.12) n'est pas annoncé le 16/12 : à vérifier
  dans le projet OTBR. Leader d'après ce projet (septembre) : SMLight Nano MG24
  (192.168.1.11), non revérifié. D'après l'utilisateur, `esp-ot-br-01` est peut-être
  déconnecté (à voir dans le projet OTBR, pas ici).
- Le Pi5 (Wi-Fi `wlan0`, NetworkManager) a une route vers le préfixe Thread, apprise par les
  annonces de routeur, avec les trois routeurs de bordure comme passerelles
  (`ip -6 route | grep "proto ra"`). Ping IPv6 d'une ampoule et d'une prise : 0 % de perte,
  47 à 142 ms. `forwarding=1` sur toutes les interfaces : relevé, origine probable du script
  OTBR de juillet, ne pas changer sans raison.
- mDNS (avahi) fonctionne : `_matter._tcp` (nœuds en service) et `_matterc._udp` (en attente
  de mise en service). Un appareil Wi-Fi en 192.168.1.28 attend une mise en service, avec
  l'identifiant fabricant de test 0xFFF1 et le discriminateur 2142 : c'est un interrupteur
  Tasmota en service (utilisateur, 16/12), dont l'interface Matter de Tasmota est active mais
  jamais mise en service. Sans effet sur ce travail ; la désactiver dans Tasmota reste un choix
  de l'utilisateur.
  `avahi-browse` produit des octets non UTF-8 : filtrer avec `grep -a`.
- Pi5 : Debian 13, noyau 6.18, aarch64, rustc 1.94, 4 Go de RAM (3,2 Go disponibles).

### 1.4 matter-rust

Lu sur le dépôt le 16/12 :
- Bibliothèque côté contrôleur (pas une pile d'appareil), indépendante de rs-matter.
  Crate `matter-controller` 0.19.0 sur crates.io, Apache-2.0, Rust ≥ 1.89.
- Mise en service sur IP (appareil déjà sur le réseau) et par BLE vers Wi-Fi ou Thread (BLE
  sous Linux uniquement). Lecture, écriture, commandes, abonnements avec réabonnement
  automatique ; 113 clusters générés (OnOff, OccupancySensing, TemperatureMeasurement,
  RelativeHumidityMeasurement, IlluminanceMeasurement, PressureMeasurement, BooleanState,
  DoorLock…). Multi-administrateur et ACL annoncés.
- Pas de binaire ni de démon. La mise en service par IP est `MatterController::commission`
  (code `MT:…` ou code manuel) ; l'exemple qui la montre est `controller_quickstart`, **qui
  envoie ensuite Toggle** : ne pas le lancer sur un appareil réel (il n'y a pas d'exemple
  `commission_ip`). Autres exemples : `commission_ble_wifi`, `commission_ble_thread`,
  `dump_attributes`, `fabric_management` (écrit l'étiquette et l'ACL, puis les rétablit).
  État dans un fichier choisi par l'appelant (`FileStore`).
- L'attestation des produits certifiés demande les racines PAA **et** les racines de
  signature des CD de production (`AttestationTrust::from_dirs(paa, cd)`, connectedhomeip
  `credentials/production/{paa-root-certs,cd-certs}`, fichiers `.der`). Les appareils de test
  (VID 0xFFF1) demandent aussi les CD de production avec la PAA de test
  (`docs/tested-devices.md` du dépôt matter-rust) : probablement le cas du Thingy:53, à
  vérifier à l'étape 4. La racine « IKEA of Sweden Matter PAA G1 » (VID 0x117C) est dans
  `paa-root-certs`.
- Seconde fabric par fenêtre ECM : documentée par le projet (Tapo P110M en Wi-Fi, 06/06/2026)
  et **vérifiée ici sur Thread le 16/12** (§ 3, étape 2).
- `remove_fabric` refuse de retirer la fabric du contrôleur lui-même (`WouldRemoveSelf`, sans
  option pour forcer) : retirer la fabric du Pi5 se fait depuis un autre administrateur (HA :
  `matter/remove_matter_fabric`).
- Découverte : `mdns-sd` intégré (pas avahi), à côté d'avahi et du zeroconf de
  `mqtt-homekit-sensors` sur le port 5353 sans conflit. Il voit 39 nœuds opérationnels sur le
  réseau en 10 s, tous avec une adresse.
- Identifiant fabricant administrateur par défaut : 0xFFF1 (« Test Vendor » dans HA),
  modifiable (`MatterControllerBuilder::admin_vendor_id`).
- Maturité : 6 étoiles, code écrit avec l'aide d'une IA et relu par l'auteur, API en 0.x.

### 1.5 Plan de juillet

[PLAN-INFRASTRUCTURE-MATTER-THREAD.md](PLAN-INFRASTRUCTURE-MATTER-THREAD.md) (12/07/2026)
prévoyait Homey sur le Mac Mini comme contrôleur et un routeur de bordure sur le Pi5 avec un
XIAO en RCP. Le réseau réel est différent (§ 1.3) et **Homey est abandonné** (utilisateur,
16/12). Restent valables : exigences mDNS et IPv6 (§ 3.7), sauvegarde du dataset Thread
(§ 7.2), `otbr-agent` du Pi5 à laisser arrêté.

## 2. Architecture visée

1. Un service `matter-gateway` sur le Pi5 (Rust, crate `matter-controller`), avec sa propre
   fabric. Il est ajouté comme administrateur supplémentaire de chaque appareil : HA ouvre
   une fenêtre de mise en service (« Partager l'appareil »), le Pi5 met l'appareil en service
   par IP, sans BLE ni remise à zéro. HA continue de fonctionner.
2. Publication MQTT sur le modèle de `ble-gateway` : `santuario/matter/<id>/state` (JSON
   réduit, conservé), `santuario/matter/<id>/status`, `santuario/matter/gateway/stats`. Liste
   réelle des appareils hors dépôt (`/etc/matter-gateway/`), état de la fabric en
   `/var/lib/matter-gateway/` (0600, utilisateur système dédié, sauvegarde hors dépôt : le
   perdre oblige à remettre en service tous les appareils).
3. Température de la chambre 2 : le service publie `santuario/toshiba_rules/room/Shorai-32`
   (nombre, conservé, au moins toutes les 5 min). Bascule en une fois, avec l'accord de
   l'utilisateur : le service commence à publier et l'automatisation HA est désactivée au
   même moment, pour éviter deux sources sur le même topic.
4. Page `/dashboard/matter` dans `daly-bms-server` et appareils dans NeoMind par
   `neomind-bridge` (JSON réduit).
5. Solution de repli, seulement si l'essai de l'étape 2 montre un manque bloquant de
   matter-rust : python-matter-server (le serveur de l'extension HA) installé seul sur le
   Pi5, avec un pont WebSocket vers MQTT.

## 3. Étapes

Chaque étape : annoncer avant d'agir le résultat attendu, et ce que chaque issue prouverait.

1. **Compiler matter-rust sur le Pi5** — fait le 16/12.
   - Copie de test : `/mnt/nvme/pi5-home/matter-test`, clone de matter-rust @ `3fcaf92`
     (matter-controller 0.19.0), rustc 1.94. `cargo test --workspace -j 2` sous `nice -n 19` :
     **2 666 tests réussis, 0 échec**, 1 ignoré ; environ 10 min de compilation à froid,
     80 s de tests.
   - Le test ignoré (`self_publish_self_discover`, mDNS entre deux instances de la même
     machine) échoue sur le Pi5 comme en intégration continue : il passe par `lo`, qui n'a
     pas le drapeau MULTICAST sous Linux. Sans rapport avec la découverte réelle, vérifiée
     par l'exemple `pi5_mdns_check` (§ 1.4).
   - Racines d'attestation : `/mnt/nvme/pi5-home/chip-creds`, extraction partielle de
     connectedhomeip @ `71f0956` (`credentials/production/{paa-root-certs,cd-certs}` : 72 PAA,
     5 clés de signature des CD ; `credentials/development/{paa-root-certs,cd-certs}` pour le
     Thingy:53).
   - Exemples ajoutés **dans la copie de test seulement** (pas dans ce dépôt) :
     `crates/matter-controller/examples/pi5_ro_trial.rs` (mise en service avec le code lu sur
     l'entrée standard, puis lecture et abonnement, sans aucune commande ni écriture ;
     profils `light` et `plug`) et `pi5_mdns_check.rs` (requêtes mDNS seulement).
   - Ne pas lancer de compilation lourde en même temps qu'un `make build-arm` de production :
     les deux ensemble ont fait tomber la mémoire disponible à 1,5 Go le 16/12 (la nôtre a été
     arrêtée puis relancée après).
2. **Essai en lecture seule** — fait le 16/12, **réussi**.
   - Appareil choisi par l'utilisateur : une ampoule IKEA KAJPLATS disponible (Thread, nœud
     routeur, firmware 1.2.0, fabrics Apple et HA). Décisions prises avant l'essai : fenêtre
     ouverte par Claude via HA, fabric de test retirée par HA à la fin.
   - Fenêtre : commande WebSocket HA `matter/open_commissioning_window` (`device_id`), par le
     serveur MCP `homeassistant` (`ha_manage_radio`). Réponse : code QR, code manuel, code
     PIN, discriminateur, durée 300 s. Le code QR a été passé au programme par l'entrée
     standard (rien dans `ps`, aucun fichier ; vérifié par une recherche sur le Pi5 après
     l'essai).
   - Mise en service par IP avec `pi5_ro_trial` (fabric de test neuve, racines de production) :
     **5,3 s**, attestation IKEA acceptée, réseau non touché (`AlreadyOnNetwork`).
   - Valeurs lues par le Pi5 = valeurs de HA :

     | Attribut Matter (endpoint 1) | Pi5 | HA |
     |------------------------------|-----|----|
     | OnOff | `true` | `on` |
     | LevelControl.CurrentLevel | 66 | brightness 66 |
     | ColorControl.ColorTemperatureMireds | 454 | 2202 K |
     | ColorControl.ColorMode | 2 | `color_temp` |

   - Pendant l'essai, HA a gardé l'ampoule disponible (aucune transition dans son historique)
     et a vu 3 fabrics, la troisième « Test Vendor » (0xFFF1).
   - Reconnexion depuis le fichier d'état, sans nouvelle mise en service, puis abonnement de
     10 min (intervalle maximal accordé : 60 s) : 0 réabonnement, état final identique.
     L'ampoule n'a pas changé pendant les 10 min : la remontée d'un changement n'a pas été
     observée (à vérifier à l'étape 3).
   - Fin : `matter/remove_matter_fabric` (`device_id`, `fabric_index` de la fabric de test)
     par HA. HA revoit 2 fabrics (Apple, HA) et l'ampoule reste disponible ; le Pi5 ne trouve
     plus le nœud en mDNS. Fichier d'état de test effacé (`shred`).
   - Services de production : PID inchangés pendant l'essai. `daly-bms` et `energy-manager`
     ont redémarré à 11:07:40, avant l'essai, par l'installation d'un nouveau
     `daly-bms-server` venant d'une autre session (pas par ce travail).
   - Conséquences pour l'étape 3 : ouvrir les fenêtres par HA en WebSocket permet d'enchaîner
     ouverture et mise en service sans copier de code à la main ; choisir l'identifiant
     fabricant de la fabric du service (0xFFF1 par défaut, « Test Vendor » dans HA) ; la
     fabric du service ne pourra être retirée que par un autre administrateur.
3. **Service `matter-gateway`** : code dans le dépôt (`contrib/matter-gateway`), unité
   systemd, utilisateur système, MQTT ; tests sur le Pi5 ; déploiement avec accord.
4. **Thingy:53 et Shorai-32** : le Thingy:53 est alimenté en continu et tourne en Minimal
   End Device toujours à l'écoute (SED et ICD désactivés le 18/09/2026 :
   `C:\ncs\projects\Thingy53\thingy53_project_notes.md`, constat n°5). Son firmware vient de
   l'exemple Nordic, avec des identifiants de développement (racines PAA de développement).
   Lire les règles de `C:\ncs\projects\Thingy53\CLAUDE.md` avant d'y toucher. Puis bascule du
   § 2, point 3.
5. **Autres capteurs** (MYGGSPRAY, MYGGBETT, BILRESA, mesures des prises), page du Pi5,
   NeoMind.
6. **Actionneurs** : seulement sur décision de l'utilisateur, un seul pilote par appareil.
7. **Retrait de la fabric HA** : tout à la fin, avec le reste du retrait de HA
   (TRANSITION-ble-pi5.md § 5.2).

## 4. Questions pour l'utilisateur

Réponses du 16/12 :

1. Appareil de l'essai : une ampoule KAJPLATS disponible (fait, § 3 étape 2).
2. La Maison d'Apple reste administratrice.
3. Les appareils indisponibles dans HA ne sont pas tous présents physiquement.
4. 192.168.1.28 : interrupteur Tasmota en service (interface Matter de Tasmota non mise en
   service).
5. `esp-ot-br-01` : peut-être déconnecté.
6. Homey : abandonné.
7. À terme, le Pi5 pilote les lampes, les prises et la serrure (étape 6, un seul pilote par
   appareil ; lecture seule jusque-là).

Questions ouvertes :

1. Quels appareils indisponibles dans HA sont réellement en place (pour savoir lesquels
   mettre en service à l'étape 5) ?
2. Identifiant fabricant de la fabric du service : garder 0xFFF1 (« Test Vendor ») ?
3. Étape 3 : écrire le service `contrib/matter-gateway` (branche dédiée, tests sur le Pi5,
   déploiement avec accord) ?

## 5. Contrôles en lecture seule

```bash
# Pi5 : route vers le réseau Thread, routeurs de bordure, nœuds Matter
ip -6 route | grep "proto ra"
timeout 8 avahi-browse -rpt _meshcop._udp | grep -a "^="
timeout 8 avahi-browse -pt _matter._tcp | grep -a "^+" | awk -F";" '{print $4}' | cut -d- -f1 | sort | uniq -c
timeout 8 avahi-browse -rpt _matterc._udp | grep -a "^="
# Services de production (PID avant et après chaque action)
for s in daly-bms energy-manager mosquitto-broker ble-gateway neomind; do echo "$s $(systemctl show -p MainPID --value $s)"; done
```

Côté HA (serveur MCP `homeassistant` de Claude Code) : `ha_get_device(integration="matter")`
liste les appareils ; sur un appareil, `node_diagnostics` donne le réseau, la disponibilité,
les adresses et les fabrics. `ha_manage_radio(radio="matter")` liste les commandes WebSocket
Matter de HA, dont `matter/open_commissioning_window` et `matter/remove_matter_fabric`
(cette dernière demande `confirm=True`).

```bash
# Pi5 : découverte mDNS vue par matter-rust (copie de test, aucune requête vers un appareil)
cd /mnt/nvme/pi5-home/matter-test && ./target/debug/examples/pi5_mdns_check
```
