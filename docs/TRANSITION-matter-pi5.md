# Transition — Matter sur le Pi5, sans Home Assistant

Document de reprise pour une nouvelle conversation. Objectif de l'utilisateur : pouvoir retirer
Home Assistant (HA). Le BLE est fait ([TRANSITION-ble-pi5.md](TRANSITION-ble-pi5.md)) ; vient
maintenant Matter, avec [matter-rust](https://github.com/phunapps/matter-rust) sur le Pi5
(décision du 15/12/2026, [TRANSITION-alertengine-v2.md](TRANSITION-alertengine-v2.md) § 4.3).

Logique de contrôle (boutons, lampes, prises, puis tous les appareils) : plan dans
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md).

État relevé le 31/12/2026. Étapes 1 et 2 faites (§ 3). Code dans `main`. La passerelle
`contrib/matter-gateway` est **en service systemd** sur le Pi5 (`matter-gateway.service`,
utilisateur `matter-gateway`) : 35 appareils dans la fabric du Pi5, commandes activées pour
les lampes et les prises (§ 3, étape 6), mise en service des appareils neufs en Bluetooth
vers Thread depuis la page, sans HA (§ 3, étape 8). La page `/dashboard/matter` est en
production : cartes de style Home Assistant, une carte par type d'appareil, fenêtre de
détail comme le « more-info » de HA (couleur, blancs, historique, activité, renommage),
mise en service avec chaque étape et quoi faire en cas d'échec, ping IPv6 de chaque appareil dans l'onglet Réseau
Matter, molettes BILRESA par canal (page de `daly-bms-server` depuis 110727c ; sauvegardes de
ce binaire : les 3 dernières, voir TRANSITION-home-rules.md § 3.1). `energy-manager` redémarre
avec `daly-bms` (`PartOf=daly-bms.service`). Passerelle @ 44a4b73 (étapes
affichées, autorisation depuis la page), redémarrée le 31/12 13:44Z ; retour arrière :
`/usr/local/bin/matter-gateway.bak-20261231-autorisation` (sans l'autorisation depuis la page). L'historique
Matter commence au 16/12 19:03Z
(`/mnt/nvme/daly-bms/matter-history.db`) ; celui de HA n'est pas repris. Copie d'avant la
suppression des 72 appuis rejoués du BILRESA :
`/mnt/nvme/daly-bms/matter-history.db.bak-20261217-avant-purge-appuis`.

## 0. Règles de travail (à relire avant toute action)

- Réponses en français. Tests uniquement sur le Pi5 (`pi5compute@192.168.1.141`, clé
  `~/.ssh/id_ed25519_pi5`). Ne jamais casser les services de production : `daly-bms`,
  `energy-manager`, `mosquitto-broker` (le broker s'appelle ainsi, pas `mosquitto`),
  `ble-gateway`, `remootio-mqtt-rs`, `mqtt-homekit-sensors`. Relever les PID avant
  et après chaque action.
- Dépôt public : aucun secret. Pour Matter, sont secrets : les codes d'appairage (QR `MT:…`,
  code manuel à 11 chiffres), le dataset et la clé du réseau Thread, le fichier d'état du
  contrôleur (clés de sa fabric). Ils restent sur le Pi5 (`/etc` ou `/var/lib`, droits 0600),
  jamais dans le dépôt, la doc, la mémoire ou un journal. Pas d'adresse MAC ni d'identifiant
  d'appareil réel dans le dépôt. Le jeu de données Thread est lu sur un OTBR
  (`GET /node/dataset/active`) seulement pendant une mise en service Bluetooth, gardé en
  mémoire, jamais journalisé, écrit ni publié (décision de l'utilisateur du 17/12). Jamais
  `ot dataset …` ni écriture sur un OTBR. Le code d'appairage est saisi par l'utilisateur
  dans la page, jamais dans la conversation.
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
- Actionneurs : tout est commandable depuis le Pi5 (décision de l'utilisateur, 31/12). Un seul
  automatisme à la fois par appareil. `matter:8` et `matter:25` : jamais coupés par un
  automatisme ni par l'application de la maison. `home-rules` et l'application de la maison
  (:8100) suivent l'autorisation publiée par la passerelle (`control`) pour les lampes et les
  prises : autoriser un appareil dans la page Matter le rend commandable partout.
- Commandes déclarées par les appareils (relevé du 31/12) : lampes KAJPLATS, marche, luminosité,
  blancs, identification (elles annoncent aussi la couleur, que ce modèle à blancs variables « WS » ne
  rend pas : l'application ne la propose pas) ; prises GRILLPLATS, marche et identification ; Thingy:53, marche,
  luminosité, identification ; capteurs et boutons, identification seulement. Toutes sont dans la page.
- Avant de redémarrer `matter-gateway` : vérifier qu'aucune mise en service n'est en cours
  (`santuario/matter/gateway/stats` → `commissioning.running`, ou journal « mise en
  service : … » sans « mis en service » ni « échouée » ensuite), et ne pas en lancer une dans
  les minutes qui suivent un redémarrage : la passerelle réabonne alors tous les appareils
  et l'étape CASE de la mise en service peut échouer. Un capteur endormi peut manquer longtemps
  après un redémarrage (Temperature-32, qui règle Shorai-32 : 1 h 30 le 31/12) : regrouper les
  changements, et comparer la liste des appareils présents avant et après.
- Méthode de compilation et de test sur le Pi5 : TRANSITION-alertengine-v2.md § 5.1 (bundle
  git, copie séparée sur le NVMe, `nice -n 19`, `-j 2`). Modèle à suivre pour un service
  passerelle : `contrib/ble-gateway` (utilisateur système dédié, MQTT retenu, page du Pi5).

## Qui commande quoi (relevé du 31/12/2026)

Relevé par les annonces du réseau (mDNS) et l'inventaire de Home Assistant du 16/12, sans rien
demander aux appareils.

| | Constat |
|---|---|
| Appareils dans l'application | 35 (nœuds 2 à 36), dont 31 répondent. Lampes et prises toutes commandées par `matter-gateway` ; `matter:8` et `matter:25` protégés |
| Dans Home Assistant aussi | nœuds 2 à 5, 7 à 17, 20 et 36 de l'application. Home Assistant garde le droit de les commander, l'application n'en dépend pas |
| Jamais dans Home Assistant | nœuds 21 à 35 |
| **Dans Home Assistant, pas dans l'application** | **un** qui répond, aussi dans la Maison d'Apple : son nœud 43 (capteur IKEA sur pile : le MYGGBETT, contact de porte) |
| Dans son inventaire, sans réponse | prises GRILLPLATS « Cuisine 2 » et « Prise-ch-T », Nanoleaf Sense+ (interrupteur sans fil), serrure Sciener (Wi-Fi, jardin), et une ampoule KAJPLATS : éteints ou absents |

**Ajouter un appareil** : Home Assistant → Paramètres → Appareils et services → Matter → l'appareil → « Partager l'appareil »
(ou Maison d'Apple → l'accessoire → réglages → « Activer le mode jumelage »), puis saisir le code affiché dans
`/dashboard/matter`, onglet « Mise en service », dans les 5 minutes. Contact de porte : ouvrir et fermer la porte pendant
l'ajout, pour le garder éveillé. Tout appareil ajouté est commandable d'office ; l'autorisation se retire ou se rend
depuis la page, sans redémarrage (carte → « Informations techniques »).

**Retirer Home Assistant** : sans utilité pour l'application, qui est déjà administratrice. Appareil par appareil, depuis Home
Assistant : page de l'appareil → menu ⋮ → Supprimer, appareil allumé (sinon son accès reste dans l'appareil). La passerelle
pourrait aussi l'effacer (`RemoveFabric`) : à écrire, son `remove` ne retire que l'accès du Pi5. Pour revenir en arrière il
faudrait remettre chaque appareil en service dans Home Assistant : jamais sans l'accord de l'utilisateur, et seulement quand
rien ne dépend plus de Home Assistant.

---

## 1. État au 16/12/2026

### 1.1 BLE : en place

Portes XIAO (BTHome) reçues sans HA par le Pi5 (dongle UB500) et par les relais ESPHome
1, 2 et 4 (MQTT), décodées par `ble-gateway`, affichées sur `/dashboard/ble`.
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
- Appareils réellement en place (relevé du 16/12 : disponibilité HA, annonce mDNS sur la
  fabric HA, ping IPv6 depuis le Pi5 ; l'utilisateur n'avait pas la liste) :

  | | Appareils |
  |---|---|
  | Présents (18) | ampoules KAJPLATS Éclairage SDB2 822, Lumière Viviana, Lumière Thiery ; prises GRILLPLATS Lave Linge, Frigo 3 (indisponible dans HA mais répond au ping) ; 10 MYGGSPRAY (4 endormis, sans ping mais disponibles dans HA) ; MYGGBETT ; BILRESA ; Thingy:53 |
  | Absents (7) | KAJPLATS chambre et Living 1 ; GRILLPLATS Cuisine 2 et Prise-ch-T ; Nanoleaf A19/A60 et Sense+ ; serrure Sciener (Wi-Fi) |
  | Probablement absent | KAJPLATS SDB3 (annonce mDNS périmée, pas de ping) |
- **Température des chambres 1 et 2** : home-rules publie Temperature-31 (`matter:31`) sur
  `santuario/toshiba_rules/room/Shorai-31` et Temperature-32 (`matter:30`) sur
  `…/Shorai-32`, conservés (`[[relais]]`), à chaque relevé et au plus une fois par minute si
  la valeur ne change pas. L'automatisation HA « Température chambre 2 vers règles
  Shorai-32 » (Thingy:53) est désactivée depuis le 26/12 ; le Thingy:53 va dans l'entrée. `energy-manager`
  accepte `15.3`, `"15.3"` ou `{"temperature": 15.3}`, de −20 à 50 °C, et ignore une valeur
  de plus de 20 min (`ROOM_STALE_S`, la régulation garde alors son état). `daly-bms-server`
  l'enregistre aussi (`toshiba_room_temp_c`).

### 1.3 Réseau Thread « Santuario » vu du Pi5

- Routeurs de bordure : les 4 OTBR (`esp-ot-br-01` à `-04`, 192.168.1.12 à .15) sont
  routeurs dans la partition 622123239 (9 routeurs) le 16/12 à 17:40Z, d'après la
  passerelle (`GET /node` de chacun). `esp-ot-br-01` et `-02` sont alimentés par les ports
  USB du PC. La passerelle journalise chaque passage hors ligne et chaque retour, et la page
  les affiche (onglet OTBR). Le firmware n'a pas de redémarrage par le réseau : un OTBR
  injoignable se redémarre en coupant son alimentation USB (c'est ce qui a remis
  `esp-ot-br-01` et `-02` en ligne le 16/12). Leader d'après le projet OTBR (septembre) :
  SMLight Nano MG24 (192.168.1.11), non revérifié.
- Le Pi5 (Wi-Fi `wlan0`, NetworkManager) a une route vers le préfixe Thread, apprise par les
  annonces de routeur, avec les quatre routeurs de bordure comme passerelles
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
  (VID 0xFFF1) demandent en plus la PAA de test : vérifié le 16/12 avec le Thingy:53, refusé
  (`PAA not in trust store`) jusqu'à l'ajout de `Chip-Test-PAA-FFF1-Cert.der`,
  `Chip-Test-PAA-NoVID-Cert.der` (et `Chip-Test-CD-Cert.der` côté CD) de
  `credentials/development` ; sa déclaration de certification est signée par la clé de
  production 001, déjà présente. La racine « IKEA of Sweden Matter PAA G1 » (VID 0x117C) est
  dans `paa-root-certs`.
- Seconde fabric par fenêtre ECM : documentée par le projet (Tapo P110M en Wi-Fi, 06/06/2026)
  et **vérifiée ici sur Thread le 16/12** (§ 3, étape 2).
- `remove_fabric` refuse de retirer la fabric du contrôleur lui-même (`WouldRemoveSelf`, sans
  option pour forcer). La passerelle envoie donc elle-même `RemoveFabric` sur son propre index
  (`CurrentFabricIndex`), puis oublie le nœud ; HA peut aussi la retirer
  (`matter/remove_matter_fabric`).
- Les KAJPLATS (logiciel 1.2.0) n'ont pas les attributs `ExtAddress` et `Rloc16` du
  diagnostic Thread (ajoutés en Matter 1.4) : le RLOC16 d'un routeur est déduit de ses
  enfants dans la table des voisins.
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
   par IP, sans BLE ni remise à zéro. HA continue de fonctionner. Un appareil neuf est mis
   en service directement par le Pi5, en Bluetooth vers Thread (§ 3, étape 8).
2. Publication MQTT sur le modèle de `ble-gateway`, préfixe `santuario/matter/` :
   `node/<id>/state` (JSON réduit, conservé), `node/<id>/event` (appui de bouton),
   `otbr/<nom>/state`, `gateway/status`, `gateway/stats` (détail :
   `contrib/matter-gateway/README.md`). Mise en service, commandes et noms par l'API locale
   de la passerelle (127.0.0.1:8091), jamais par MQTT. Noms des appareils et état de la
   fabric en `/var/lib/matter-gateway/` (fabric en 0600, utilisateur système dédié,
   sauvegarde hors dépôt : la perdre oblige à remettre en service tous les appareils).
   Fabric : identifiant fabricant 0xFFF1, libellé `Pi5`.
3. Température des chambres 1 et 2 : publiée par home-rules (`[[relais]]`, ci-dessus) à
   partir des capteurs Temperature-31 et Temperature-32 de la passerelle.
4. Page `/dashboard/matter` dans `daly-bms-server`.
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
3. **Service `matter-gateway`** — en service (code dans `main`, fusion e16cf1e).
   - Écrit : `contrib/matter-gateway` (passerelle, unité systemd, utilisateur système,
     exemple de configuration, README) ; dans `daly-bms-server` : registre `matter.rs`, API
     `/api/v1/matter` (lecture et relais vers la passerelle), page `/dashboard/matter`
     (onglets Lampes, Prises, Boutons, Présence, Température, Contacts ; Fumée, Fuites, Air,
     Serrures et Autres s'il y en a, Mise en service, Réseau Matter, OTBR ; cartes de style Home Assistant :
     Tile, curseurs de luminosité et de couleur, interrupteur de prise, carte Entité pour la
     température ; un appareil à plusieurs types, comme le Thingy:53, a une carte dans
     chaque onglet concerné), section `[matter] gateway_url`. Un clic sur le nom ou l'état
     d'une carte ouvre une fenêtre de détail comme le « more-info » de HA : curseur vertical
     de luminosité, roue des couleurs, curseur des blancs, favoris par défaut de HA, grand
     interrupteur de prise ; historique (frise Allumé/Éteint, Détecté/Non détecté,
     Ouvert/Fermé avec les coupures de liaison, graphiques de température, humidité,
     pression, luminosité et puissance ; 24 h, 3 jours, 10 jours) et activité par jour.
   - Historique : `daly-bms-server` (`matter_history.rs`) enregistre les messages MQTT
     `santuario/matter/node/<id>/state` et `…/event` dans SQLite, `matter-history.db` à côté
     de la base metrics-store (NVMe du Pi5 : `/mnt/nvme/daly-bms/`), 10 jours : états à
     chaque changement (disponibilité, marche, présence, contact, serrure, fumée, monoxyde de carbone,
     fuite, gel), mesures (dont CO₂ et PM2,5) au plus
     une par minute, appuis de bouton. Lecture : `GET /api/v1/matter/nodes/{id}/history?hours=`.
     Réglages facultatifs `[matter] history_db` (chemin) et `history_days`.
   - Détecteurs (prêts, aucun appareil en service) : fumée et monoxyde de carbone (`Smoke CO
     Alarm`), fuite et gel (`Water Leak`, `Water Freeze Detector`), pluie, qualité de l'air (CO₂, CO,
     PM2,5). Champs publiés : `smoke`, `co`, `alarm_state`, `testing`, `device_fault`,
     `end_of_life`, `battery_low`, `leak`, `freeze`, `rain`, `air_quality`, `co2_ppm`, `co_ppm`,
     `pm25_ugm3`. Un essai du détecteur (`testing`) ne déclenche pas d'alarme dans l'application.
   - Tests : passerelle 27 tests réussis, clippy pedantic sans avertissement (copie
     `/mnt/nvme/pi5-home/matter-gw`) ; `daly-bms-server` 149 tests réussis (copie
     `/mnt/nvme/pi5-home/dmw-build`) ; page : `scripts/matter-page-bench`, 110 vérifications
     réussies dans Chrome, et rendu avec les données réelles de la passerelle (mode `LIVE`).
   - Essai sur le Pi5 : passerelle lancée à la main depuis la copie de test, commandes
     désactivées, 4 OTBR interrogés ; depuis le 16/12 13:54Z, service systemd avec l'état de
     l'essai (copie de test arrêtée, son état renommé `state.migre-vers-service-20261216`).
     L'ampoule « Lumière Thiery » a été mise en service par l'API de la passerelle (fenêtre
     ouverte par HA, code passé par l'entrée standard) en 5 s : valeurs publiées sur MQTT
     identiques à HA (marche, niveau 66, 454 mireds = 2203 K contre 2202 K arrondi par HA),
     reconnexion depuis l'état enregistré en 2,5 s après redémarrage de la passerelle.
     La prise GRILLPLATS « Prise 573 Lave Linge » a suivi (8 s) : marche, 0,3 W, 230,0 V,
     0,001 A, 10,658 kWh identiques à HA. Elle envoie la fréquence en Hz au lieu de mHz
     (HA affiche 0,05 Hz) : la passerelle corrige (50,0 Hz). Le détecteur MYGGSPRAY
     « Présence-escalier-2 » a suivi (13 s) : pas de présence, 162 lx, pile 100 % et 2,89 V
     identiques à HA ; l'appareil fixe son intervalle maximal à 1800 s (comme avec HA).
     Le bouton BILRESA a suivi (9 s, appuis de l'utilisateur pour le réveiller) : pile
     93 % et 2,95 V identiques à HA, appui simple du bouton 2 reçu.
     Mémoire : 7 Mo. Services de production : PID inchangés.
   - File de rapports par abonnement : 1024 (matter-controller corrigé, voir l'étape 8). À
     256, elle débordait (`Lagged`) dès qu'un appareil envoyait tous ses attributs d'un coup
     (lampes et détecteurs IKEA : 258 ; Thingy:53 : 436). Le Thingy:53 renvoie tous ses
     attributs juste après chaque relecture complète, d'où une boucle relecture/débordement
     toutes les 6 s le 17/12. Depuis, aucune perte, et une relecture complète (après un
     éventuel débordement) au plus une fois toutes les 5 min par nœud.
   - Dépôt du Pi5 (`~/Daly-BMS-Rust`) avancé sur `main` le 16/12 (avance rapide, ses fichiers
     non suivis laissés tels quels).
   - Fabric du Pi5 : **28 appareils**, les 19 repris de HA le 16/12 (tous ceux disponibles
     dans HA sauf le MYGGBETT), 5 prises GRILLPLATS neuves, une lampe Nanoleaf NL67 et 3
     molettes BILRESA mises en service par le Pi5 le 17/12 (nœuds 21 à 29, fabric du Pi5
     seule, étape 8).

     | Nœud | Appareil | Nœud | Appareil |
     |------|----------|------|----------|
     | 2 | Lumière Thiery (KAJPLATS) | 14 | Présence-escalier-1 |
     | 3 | Prise 573 Lave Linge (GRILLPLATS) | 15 | Présence-cuisine-3 |
     | 4 | Présence-escalier-2 (MYGGSPRAY) | 16 | Présence-sdb-3 |
     | 5 | BILRESA chambre | 17 | Présence-couloir-3 |
     | 6 | Lumière Viviana | 18 | Lumière SDB3 |
     | 7 | Éclairage SDB2 822 | 19 | KAJPLATS Cuisine |
     | 8 | Prise 401 Frigo 3 (GRILLPLATS) | 20 | Thingy:53 Entrée |
     | 9 | Présence-chambre2 | 21 | Bouilloire |
     | 10 | Présence-cuisine2 | 22 | P1 |
     | 11 | Présence-salle-de-bain-2 | 23 | P2 |
     | 12 | Présence-cantina | 24 | P4 |
     | 13 | Présence-Living-1 | 25 | P3 congelateur |
     | 26 | L1 (Nanoleaf NL67) | 28 | B2 (BILRESA molette) |
     | 27 | B1 (BILRESA molette) | 29 | B3 rouge (BILRESA molette) |

     Les noms se changent dans la fenêtre de détail (crayon à côté du nom,
     `/var/lib/matter-gateway/labels.json`).

     Indisponibles dans HA le 16/12, donc pas de fenêtre possible : Prise Cuisine 2, Prise-ch-T,
     Nanoleaf Sense+ (Nano Switch), serrure Sciener, Lumières Living 1, Nanoleaf Essentials A19.
     Les détecteurs endormis mettent jusqu'à quelques minutes à se réabonner après un
     redémarrage de la passerelle (nouvelles tentatives automatiques). En attendant, la page
     les classe d'après leur profil retenu (`/var/lib/matter-gateway/nodes.json`) ; un
     appareil absent depuis avant le 17/12 10:10Z reste dans « Autres » jusqu'à son retour.
   - L'abonnement ne demande que les événements postérieurs au dernier numéro retenu dans
     `nodes.json` (`Node::subscribe_filtered`, matter-controller corrigé). Ceux que l'appareil
     livre dans son rapport d'amorçage (appuis faits pendant une coupure, mémoire d'un nœud
     sans numéro retenu) ne sont pas publiés comme des appuis. Sans filtre, la molette B1
     (nœud 27), qui garde beaucoup d'événements, ne finissait pas son amorçage en 30 s
     (indisponible 2 h 30 le 17/12) ; avec, elle s'abonne au premier essai. Aucun appui
     republié aux redémarrages du 17/12.
   - L'échéance de réponse de matter-controller (30 s) est réarmée à chaque morceau du
     rapport d'amorçage, comme dans chip : un appareil endormi ne reçoit chaque accusé qu'à
     son réveil suivant. Après le redémarrage de 14:04Z, les 3 molettes BILRESA se sont
     abonnées au premier essai.
   - Ping IPv6 (onglet Réseau Matter, colonne « Ping IPv6 », `POST
     /api/v1/matter/nodes/{id}/ping`) : 4 pings vers l'adresse de l'appareil dans le préfixe
     Thread routé par les OTBR (`/usr/bin/ping`, sans privilège). Essai du 17/12 : prise
     4/4 à 130 ms, détecteur endormi 4/4 à 1 s ; un appareil endormi qui ne relève ses
     messages qu'à intervalles répond à quelques secondes. Sans adresse annoncée (diagnostics
     pas encore reçus), la page le dit.
   - Reste : mettre en service un capteur de contact (MYGGBETT, plus tard selon
     l'utilisateur), pour valider l'onglet Contacts avec un vrai capteur.
4. **Thingy:53 et Shorai-32** : le Thingy:53 est alimenté en continu et tourne en Minimal
   End Device toujours à l'écoute (SED et ICD désactivés le 18/09/2026 :
   `C:\ncs\projects\Thingy53\thingy53_project_notes.md`, constat n°5). Lire les règles de
   `C:\ncs\projects\Thingy53\CLAUDE.md` avant d'y toucher.
   - Mis en service le 16/12 (nœud 20, 12 s) après l'ajout des racines de développement
     (§ 1.4) dans `/etc/matter-gateway/{paa-root-certs,cd-certs}` (0640
     root:matter-gateway) : température, humidité, pression, pile, LED et présence identiques
     à HA. Premier rapport de 436 attributs (file de 256 pleine, relecture complète), puis
     plus aucune perte malgré l'IMU rafraîchie toutes les 200 ms (intervalle minimal 1 s).
   - Il garde le cluster ICD Management alors que l'ICD est désactivé : la passerelle le
     disait « endormi » ; corrigé, le rôle Thread fait foi (`model::is_sleepy`).
   - Reste : bascule du § 2, point 3 (température de la chambre 2 vers les règles Shorai-32).
5. **Autres capteurs** (MYGGSPRAY, BILRESA, mesures des prises, Thingy:53) : faits, page du
   Pi5 en service. Reste le MYGGBETT.
6. **Actionneurs** : décision de l'utilisateur du 16/12, le Pi5 pilote les lampes et les
   prises. `[control] enabled = true` ; `allow` (`/etc/matter-gateway/config.toml`)
   contient tous les appareils ajoutés par IP, 2 à 20, 32 et 36 ; les suivants sont autorisés
   d'office ou depuis la page (décision du 31/12 : tout est commandable depuis le Pi5 ; retour : `config.toml.bak-20261231-commandes`). Aucune automatisation, aucun script ni aucune
   scène HA ne vise 2 à 20 (vérifié le 16/12 ; 32 n'est pas dans HA, 36 non vérifié) : HA ne garde que ses commandes
   manuelles et ses tableaux de bord. Commandes faites depuis la page le 16/12 (marche, arrêt,
   luminosité, température de couleur sur Lumière Thiery) : état relu identique (39 % =
   niveau 99, 4405 K). La LED du Thingy:53 ne fait que marche et arrêt (pas de variation dans
   son firmware). Serrure : indisponible dans HA, pas encore en service.
   Couleur : la seule lampe de couleur est la Nanoleaf (modes hs, xy et température de couleur). Les
   KAJPLATS sont des « E27 WS globe 1521lm », à blancs variables : elles annoncent le mode xy et
   relisent la couleur demandée (essai du 16/12 sur Lumière Thiery : xy 0,7006 ; 0,2993, la valeur de
   HA), sans pouvoir la rendre. La passerelle convertit teinte et saturation en xy avec la formule de
   HA (`color_hs_to_xy`), et envoie `MoveToHueAndSaturation` aux lampes qui ont ce mode.
7. **Retrait de la fabric HA** : tout à la fin, avec le reste du retrait de HA
   (TRANSITION-ble-pi5.md § 5.2).
8. **Mise en service sans HA (Bluetooth vers Thread)** : en service depuis le 17/12 09:04Z.
   - Page `/dashboard/matter`, onglet Mise en service : l'utilisateur saisit le code (QR
     `MT:…` ou 11 chiffres) et un nom ; chaque étape s'affiche, faite, en cours ou en échec,
     avec la cause de l'arrêt et quoi faire, dont la remise à zéro (`gateway/stats` →
     `commissioning`, `contrib/matter-gateway/README.md` « Étapes affichées »).
   - La passerelle cherche l'appareil en Bluetooth par le discriminateur du code (15 s,
     dongle UB500 `hci1` : `[ble] enabled = true`, `adapter = "hci1"` dans
     `/etc/matter-gateway/config.toml`). Trouvé : jeu de données Thread lu sur un OTBR en
     ligne (en mémoire, et seulement s'il a le même Extended PAN ID que les appareils Thread
     déjà en place), puis mise en service Bluetooth puis Thread (`commission_ble`). Aucune
     annonce : mise en service par IP (appareil déjà sur le réseau, fenêtre ouverte par HA) ;
     un appareil neuf ne s'annonce qu'un temps après sa mise sous tension.
   - Capteur qui rejoint Thread sans jamais s'annoncer (échec répété à « Appareil visible sur
     le réseau ») : le remettre à zéro, puis relancer avec le même code. Vérifié le 31/12 sur un
     TIMMERFLOTTE (nœud 35) : bouton intérieur à côté de °C/°F, 10 s.
   - Appareil mis en service en Bluetooth : commandes autorisées d'office, le Pi5 étant son
     seul contrôleur (`[control] auto_allow_ble = true`, liste
     `/var/lib/matter-gateway/auto_allow.json`, retirée avec le nœud).
   - Crates corrigés dans `contrib/matter-gateway/vendor/`, préparés par
     `prepare-vendor.sh` (empreintes de l'index crates.io vérifiées, `patches/`) : matter-ble
     0.3.4 (choix de l'adaptateur par son nom) et matter-controller 0.19.0 (file d'abonnement
     de 1024 rapports, abonnement avec filtre d'événements, échéance de réponse réarmée à
     chaque morceau d'amorçage), `patches/matter-controller-0.19.0-santuario.patch`, et
     matter-commissioning 0.11.0 (étape franchie signalée à la passerelle).
   - Le 17/12 : 5 prises IKEA GRILLPLATS neuves (nœuds 21 à 25), chacune en service en
     23 à 27 s. Première, « Bouilloire » : trouvée en Bluetooth en 1 s, jeu de données lu sur
     otbr-1 (réseau Santuario, celui des appareils Thread déjà en place), abonnée 11 s plus
     tard ; marche puis arrêt par l'API de `daly-bms-server`, état relu en 2 s.
   - Le 17/12 : lampe Nanoleaf NL67 « L1 » (nœud 26, logiciel 4.1.3), en service en 19 s,
     abonnée 4 s plus tard ; classée lampe, modes de couleur hs, xy et température de couleur
     (153 à 470 mireds).
   - Le 17/12 : 3 télécommandes IKEA BILRESA à molette (produit 0x8000, logiciel 1.8.7,
     nœuds 27 à 29), chacune en service en 21 à 31 s, abonnées avec un intervalle maximal
     de 900 s. 9 touches Matter (Switch) : 3 canaux choisis sur l'appareil (bouton sous les
     voyants, sans événement), et par canal molette dans le sens des aiguilles d'une montre
     (↻, touches 1, 4, 7 : vérifié par l'utilisateur), dans l'autre (↺, 2, 5, 8) et appui
     central (3, 6, 9), comme le pilote SmartThings `ikea_scroll`. Une
     rotation arrive en appuis multiples, un appui par cran (`multi_press_complete`, `presses`
     = crans). La page les montre par canal (« Canal 2 · Molette ↻ 3 crans ») et ne liste
     que les fins de geste.
   - L'étape CASE peut échouer (« CASE session establishment failed », une fois sur 10
     essais arrivés à cette étape le 17/12, réseau calme), 75 s après le début : compatible
     avec la recherche de l'adresse Thread de l'appareil, limitée à 60 s par
     matter-commissioning ; une relance immédiate réussit. La passerelle relance donc
     d'elle-même, une fois (« second essai » sur la page), et journalise
     la cause (« CASE establishment failed », trace de débogage du seul module
     `matter_commissioning::driver::commission`).
   - Session CASE vers un appareil endormi (hors mise en service) : matter-commissioning
     renvoie Sigma1 d'après le SII annoncé, dans un plafond de 60 s ; avec le SII de 9,5 s des
     BILRESA, 3 envois en 37,6 s (« retransmit budget exhausted »). La passerelle réessaie
     seule (10 s, puis attente doublée) ; la molette B3 a demandé 6 essais (7 min) après le
     redémarrage du 17/12 13:45Z, aucun après celui de 14:04Z.
   - Point ouvert : les détecteurs de présence endormis 4 et 13 (SII 17 s, SAI 2,5 s, SAT 1 s,
     sans numéro d'événement retenu) mettent plusieurs minutes à se réabonner après un
     redémarrage de la passerelle (13 : 10 à 13 min le 17/12 ; 4 : 5 min après 14:04Z).
     Relevé UDP 5540 du 17/12 14:13Z (horaires et tailles seulement) : le 13 envoie 4 morceaux
     d'amorçage de 1,2 ko en 10 s, relève chaque accusé à son réveil suivant, acquitte le
     dernier puis n'envoie plus rien pendant 4 min (ni morceau suivant ni réponse
     d'abonnement) ; l'échéance tombe 30 s après le dernier morceau. Les autres essais
     s'arrêtent après 0 ou 1 morceau. Cause non établie.
   - Code refusé (« discriminateur … introuvable ») : vérifier que le code vient de la boîte
     de cet appareil, puis débrancher et rebrancher l'appareil (ou tous ceux en attente)
     pour qu'il s'annonce à nouveau.
   - Restes : enregistrement ICD des détecteurs endormis ; partage d'un appareil du Pi5 vers
     un autre contrôleur (`open_commissioning_window`) ; appareil Wi-Fi par Bluetooth (non
     essayé).

## 4. Questions pour l'utilisateur

Réponses du 16/12 :

1. Appareil de l'essai : une ampoule KAJPLATS disponible (fait, § 3 étape 2).
2. La Maison d'Apple reste administratrice.
3. Les appareils indisponibles dans HA ne sont pas tous présents physiquement.
4. 192.168.1.28 : interrupteur Tasmota en service (interface Matter de Tasmota non mise en
   service).
5. `esp-ot-br-01` : peut-être déconnecté.
6. Homey : abandonné.
7. Le Pi5 pilote les lampes, les prises et, quand elle sera en service, la serrure (étape 6 ;
   pilotage des lampes et des prises activé le 16/12 sur demande de l'utilisateur).

8. Appareils réellement en place : l'utilisateur n'a pas la liste ; relevé fait par Claude
   (§ 1.2).
9. Identifiant fabricant : laissé au choix de Claude : 0xFFF1 (VID de test officiel de la
   CSA ; celui d'un autre fabricant serait une usurpation), libellé de fabric `Pi5`.
10. Étape 3 : oui, sur une branche dédiée, une seule branche gardée au final. Page web avec
    un onglet par type d'appareil (cartes de type HA, modèle des Shorai), un onglet de mise
    en service, un onglet réseau Matter, un onglet pour l'état des 4 OTBR.
11. Les 4 OTBR doivent être présents.

Questions ouvertes :

1. MYGGBETT (porte) : plus tard, selon l'utilisateur. Le 16/12, HA lui-même échoue toutes les
   heures à s'abonner au MYGGBETT et à un autre nœud (0x1d) ; l'ouverture de fenêtre du
   MYGGBETT n'a pas abouti (aucune réponse). Prévoir que l'utilisateur ouvre et ferme la
   porte pendant l'ouverture pour réveiller le capteur (le BILRESA a demandé des appuis).
2. Appareils indisponibles dans HA (§ 3, étape 3) : à mettre en service quand ils
   reviendront.
3. Faits sur accord ou demande de l'utilisateur le 16/12 : service `matter-gateway`, page
   `/dashboard/matter`, fusion dans `main`, tous les appareils disponibles mis en service,
   pilotage des lampes et des prises par le Pi5.

## 5. Contrôles en lecture seule

```bash
# Pi5 : route vers le réseau Thread, routeurs de bordure, nœuds Matter
ip -6 route | grep "proto ra"
timeout 8 avahi-browse -rpt _meshcop._udp | grep -a "^="
timeout 8 avahi-browse -pt _matter._tcp | grep -a "^+" | awk -F";" '{print $4}' | cut -d- -f1 | sort | uniq -c
timeout 8 avahi-browse -rpt _matterc._udp | grep -a "^="
# Services de production (PID avant et après chaque action)
for s in daly-bms energy-manager mosquitto-broker ble-gateway remootio-mqtt-rs mqtt-homekit-sensors; do echo "$s $(systemctl show -p MainPID --value $s)"; done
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

```bash
# Pi5 : service matter-gateway (jamais pgrep -f : il trouve aussi la session ssh)
systemctl status matter-gateway; sudo journalctl -u matter-gateway -n 50 --no-pager -o cat
curl -s 127.0.0.1:8091/api/health; curl -s 127.0.0.1:8091/api/nodes; curl -s 127.0.0.1:8091/api/otbr
mosquitto_sub -h 127.0.0.1 -t 'santuario/matter/#' -v -W 5
# Ne jamais relancer la copie de test /mnt/nvme/pi5-home/matter-gw en même temps que le service.
```

Mise en service par la passerelle : appareil neuf, brancher près du dongle UB500 puis saisir
le code dans l'onglet Mise en service de la page (§ 3, étape 8). Appareil déjà dans HA :
ouvrir la fenêtre dans HA (`matter/open_commissioning_window`), puis même onglet, ou code
passé par l'entrée standard, jamais en argument ni dans un fichier :
`ssh … 'curl -s -H "Content-Type: application/json" --data-binary @- 127.0.0.1:8091/api/commission'`
avec `{"code": "…", "label": "…"}` sur l'entrée standard.
