# Transition — mise en service du HAT Waveshare RS485 CAN (B) sur le Pi5

> **03/12/2026** : pour les BMS, ce document est remplacé par
> `docs/TRANSITION-architecture-rs485-wnt.md` (chaîne RS485 des cartes WNT ou liaison directe
> avec chaque BMS). Les §3, §4 et §5.1 ci-dessous restent valables.
>
> **État du HAT (03/12/2026, 15 h 55)** : configuré (`dtparam=spi=on`, overlays
> `mcp2515-can0` et `sc16is75x-spi`, voir `docs/TRANSITION-architecture-rs485-wnt.md` §0).
> RS485_1 (`/dev/ttySC1`) porte la chaîne des cartes parallèles Daly, en lecture et en
> écriture. RS485_0 (`/dev/ttySC0`) porte le bus ATS / ET112 / PRALRAN (`[serial] port`) ;
> l'adaptateur FTDI reste branché, sans fils, pour le retour arrière. Le port CAN n'est
> pas câblé ; son oscillateur (16 MHz) est vérifié en boucle interne (17 h 20).
> **Décision du 04/12/2026 : le port CAN n'est pas utilisé** (option A) ; `can0` est en
> écoute seule (`CAN0_LISTEN_ONLY=on`). Options étudiées : §8 de
> `docs/TRANSITION-architecture-rs485-wnt.md`.

Document de reprise pour une nouvelle session. Il fait suite à
`docs/TRANSITION-gestion-bms-can.md` (gestion des BMS par le bus CAN des cartes parallèles) et
à `docs/PLAN-parametrages-bms.md` (page « Paramétrages BMS »).

**Pour reprendre** :

1. Lire ce document en entier, puis `CLAUDE.md`, `docs/TRANSITION-gestion-bms-can.md` §3 (règles
   de travail) et §8.4 (incident du 02/12/2026), `docs/protocole-can-dl-wnt.md`.
2. Suivre les étapes du §5, dans l'ordre. Chaque étape a son retour arrière.

---

## 1. Décision de l'utilisateur (02/12/2026)

Le HAT **Waveshare RS485 CAN HAT (B)**, déjà monté sur le Pi5 et jamais configuré, remplace
le dongle USB-CAN et l'adaptateur USB-RS485 FTDI :

| Port du HAT | Usage | Remplace |
|---|---|---|
| CAN | bus CAN des cartes parallèles Daly DL-WNT (lecture des BMS, comme aujourd'hui) | dongle DSD TECH SH-C31G |
| RS485 n° 1 | ATS CHINT, ET112 (×3), capteur d'irradiance PRALRAN | adaptateur FTDI (`/dev/serial/by-id/usb-FTDI_FT232R_USB_UART_BG03CWA2-if00-port0`) |
| RS485 n° 2 | cartes parallèles Daly, **exclusivement** | (nouveau) |

But du port RS485 n° 2 : rendre possibles **depuis le Pi5** les écritures de paramètres des BMS,
impossibles sans risque par le bus CAN des cartes (§3).

## 2. État au 02/12/2026, 17 h 30

### 2.1 En service

- **Niveau 1** (écoute seule) : alarmes, équilibrage, SOH, chauffage décodés et publiés ; trames
  d'état vides ignorées ; détection des rafales (journal : `rafale anormale`). Code `9be1333`.
- **Niveau 2** (lectures à la demande) : page **« Paramétrages BMS »** (`/dashboard/settings`),
  un onglet par BMS, 5 écrans reproduisant BMSTool (Surveillance, Équilibrage actif,
  Paramètres, Fabrication, Ingénierie). Catalogue `crates/daly-bms-server/src/bms_can_catalog.rs`
  (167 champs, 15 commandes). API : `docs/app-daly-bms-server.md` §12.1. Lectures validées sur
  les 3 packs (écran Paramètres : 105 valeurs en 2,9 s, 0 sans réponse).
- **Configuration de production** (`/etc/daly-bms/config.toml`) : `[bms_can] enabled = true`,
  `interface = "can0"`, `transmit = true`, `write_enabled = false` ; `[serial] port` = FTDI
  `by-id` ci-dessus. `/etc/daly-bms/can0.env` : `CAN0_LISTEN_ONLY=off`.
- **Unités** : `can0-listen.service` (mode lu dans `can0.env`), `can0-busoff-watch.service`
  (relance de `can0` après un bus-off, le dongle gs_usb refusant `restart-ms`).
- `/boot/firmware/config.txt` : `#dtparam=spi=on` (SPI **désactivé**), aucun overlay du HAT.

### 2.2 Écritures : désactivées

Seule l'écriture de l'horloge (`0x161A`) a fonctionné par le bus CAN (3 packs, 12 h 50 et
13 h 15). La première écriture de seuil a provoqué l'incident du §3. Les boutons « Écrire » et
les commandes de la page sont inactifs (`write_enabled = false`) et doivent le rester **sur le
bus CAN**.

## 3. Ce qu'il faut savoir avant de toucher aux cartes

- **Incident du 02/12/2026, 16 h 20 – 16 h 58** : une réécriture de seuil `0x1680`
  (`ff 02 11 0d de`, valeur inchangée) vers le pack 2 a fait entrer la **carte parallèle 2** en
  boucle (environ 560 trames/s `0x16800280` / `0x16808002`, données `01 00 11 0d de`). Les packs
  2 et 3 n'ont plus été publiés vers Victron pendant 37 minutes. Ni l'arrêt du Pi5, ni l'écran
  débranché, ni la remise à zéro de la carte 1 ne l'ont arrêtée.
- **Procédure de secours** (vérifiée) : débrancher 10 s le câble de communication entre la carte
  en boucle et son BMS, puis le rebrancher. Le journal de `daly-bms` signale la carte fautive
  (`rafale anormale`, identifiant en cause).
- **L'écran tactile n'écrit qu'au BMS de la carte sur laquelle il est branché (carte 1,
  BMS-360), par la liaison série de cette carte, jamais par le CAN** (vérifié le 02/12/2026,
  17 h 10 – 17 h 53) : pendant les essais de l'utilisateur sur la page DataSetting, aucune
  trame d'écriture n'est passée sur le bus ; une modification demandée pour la carte 2 n'a eu
  aucun effet, alors que l'écart d'ouverture d'équilibrage (BOVD) du BMS-360 est passé de
  0,015 V (lu à 15 h 03) à 0,031 V (lu à 17 h 52), puis a été remis à 0,015 V par
  l'utilisateur depuis l'écran (« set successful », relu sur le bus à 17 h 56 ; packs 2 et 3
  inchangés à 0,030 V). Les cartes ne relaient donc pas les écritures
  entre elles. **Pour le port RS485 n° 2, il faut s'attendre à la même limite** : une écriture
  pourrait n'atteindre que le BMS de la carte sur laquelle ce port est branché. À vérifier dès
  l'étape 6.
- **BMSTool n'écrit jamais à travers les cartes parallèles** : en « mode parallèle », il ne fait
  qu'afficher les autres packs ; il écrit au BMS auquel il est connecté (Bluetooth ou liaison
  série du BMS), en **Modbus RTU** (table complète : `C:\Daly-RE\src\PCMaster.Common\ModbusRegisterMap.cs`,
  455 registres) ou en protocole Daly A5.
- **BMSTool n'est pas connecté et ne le sera pas** ; l'écran Daly n'affiche pas l'heure des BMS.
  Toute vérification se fait par relecture depuis le Pi5.
- Les 3 BMS ont le **board number 1** (obligatoire pour les cartes) : deux BMS ne peuvent pas
  partager une même liaison (constaté sur RS485 le 01/12 : ils répondent tous les deux).

## 4. Le HAT : ce qui est connu et ce qui est à vérifier

D'après la documentation du fabricant (`C:\Victron-captures\BMS\Spotpear HAT RS485 CAN Isolato
per Raspberry Pi.pdf`, à relire avant de configurer) :

- CAN : contrôleur **MCP2515** sur SPI0 CE0, interruption **GPIO 25**, isolé.
- RS485 : double UART **SC16IS752** sur SPI1, interruption **GPIO 24**, 2 ports isolés
  (habituellement `/dev/ttySC0` et `/dev/ttySC1`).

**À vérifier sur la carte et dans le PDF, avant d'écrire `config.txt`** : fréquence des quartz
(MCP2515 et SC16IS752), noms exacts des overlays pour Debian trixie / noyau 6.18, position des
cavaliers ou interrupteurs de **terminaison 120 Ω** du CAN et des deux RS485, et polarisation
RS485.

Points d'attention :

- **Terminaison CAN** : le dongle actuel termine le bus (interrupteur R120 sur ON). Le HAT doit
  le remplacer à l'identique au même endroit du bus (prise CAN libre de la carte d'extrémité :
  broche 5 CAN-H, 4 CAN-L, 3 CAN-GND, CAN-5V non branché).
- **Nom de l'interface** : avec le dongle débranché, le MCP2515 devrait s'appeler `can0`
  (`[bms_can] interface` et `can0-listen.service` inchangés). À contrôler : si les deux sont
  présents, l'ordre des noms n'est pas garanti.
- **Bus-off** : le MCP2515 accepte `restart-ms`. `can0-busoff-watch.service` peut rester (inutile
  mais sans effet) ou être remplacé par `restart-ms 100` dans `can0-listen.service`.
- **RS485 n° 1** : le chemin `/dev/ttySC*` est stable (pas de ré-énumération USB), mais pas de
  `by-id`. `[serial] port` à changer, 9600 8N1 ; `SharedBus::reopen()` reste valable.

## 5. Étapes proposées

Avant chaque étape : énoncer le résultat attendu ; sauvegarder `config.txt` et `config.toml`
(`sudo cp -p`) ; modifier seulement les clés utiles. Les étapes 1 à 3 coupent brièvement la
lecture des BMS ou des compteurs : les faire avec l'utilisateur prévenu.

| # | Étape | Vérification | Retour arrière |
|---|---|---|---|
| 1 | Activer SPI et les overlays du HAT dans `/boot/firmware/config.txt`, redémarrer le Pi5 | `ip -details link show` montre l'interface du MCP2515 ; `/dev/ttySC0` et `/dev/ttySC1` existent ; `dmesg` sans erreur SPI | restaurer `config.txt`, redémarrer |
| 2 | **CAN** : débrancher le dongle, brancher le CAN du HAT au même endroit, terminaison réglée ; d'abord en **écoute seule** (`CAN0_LISTEN_ONLY=on`) | réception des 3 packs (`/api/v1/bms/N/can/live`), 0 erreur (`ip -s -d link show can0`), GX à jour (batteries 151–153) | rebrancher le dongle |
| 3 | Repasser en émission (`CAN0_LISTEN_ONLY=off`, `transmit = true`) et relire un écran de la page | lectures complètes, 0 sans réponse | `transmit = false`, écoute seule |
| 4 | **RS485 n° 1** : déplacer le bus ATS / ET112 / PRALRAN du FTDI vers le HAT, `[serial] port = "/dev/ttySC0"` (ou SC1) | `/api/v1/monitor/rs485-health` : 0 délai dépassé ; valeurs ET112 et ATS sur le GX | remettre le FTDI et l'ancien `port` |
| 5 | **RS485 n° 2 → cartes parallèles**, en lecture seule d'abord : identifier la prise RS485 de la carte DL-WNT utilisée, puis écouter (aucune émission) pour voir s'il y circule déjà quelque chose | trafic observé ou silence | débrancher |
| 6 | Déterminer le protocole de ce port par des **lectures** (Modbus RTU fonction 03 sur une plage connue de `ModbusRegisterMap`, puis protocole Daly A5 `0x90`), en notant à quel pack répond quelle adresse | réponses cohérentes avec les valeurs déjà lues sur le CAN | arrêter les requêtes |
| 7 | Si le port donne accès aux paramètres d'un pack précis : brancher les écritures de la page sur cette liaison (registres Modbus au lieu des identifiants CAN), une écriture **sans changement** sur un seul pack, utilisateur présent, détection de rafale active | relecture conforme, aucune rafale sur le CAN, packs publiés | `write_enabled = false` |
| 8 | Mettre à jour `CLAUDE.md`, `docs/integration-materiel.md` §1, `docs/app-daly-bms-server.md` §12.1, ce document | — | — |

**Question ouverte majeure (étapes 5 et 6)** : on ne sait pas encore ce que propose la prise RS485
d'une carte DL-WNT. Elle peut être un port de communication avec l'onduleur (protocoles Pylon,
Growatt, Victron… vus dans les réglages des BMS), donc sans accès aux paramètres ; ou un port
donnant accès à chaque pack. Si elle ne donne pas accès aux paramètres, la solution de repli
est une liaison directe avec le port RS485 propre de chaque BMS (une liaison par BMS, à cause
du board number commun), qui demanderait d'autres ports.

### 5.1 Câblage CAN + RS485 des cartes : ce que dit la documentation (recherche du 02/12/2026)

Documentation Daly :

- **Fiche technique DL-WNT V1.0** ([lien](https://communityarchive.victronenergy.com/storage/attachments/dl-wnt-v10-datasheet-of-collection-boarddocx.pdf)) :
  chaque carte a 2 prises CAN et 2 prises RS485 (RJ45 ; les deux prises d'un même port sont
  reliées entre elles, pour chaîner les cartes), une prise RS232 (RJ11, écran) et un contact
  sec. Texte exact : « CAN and RS485 are dual parallel communication interfaces […]. When CAN
  is the host, RS485 is used in parallel, and when RS485 is the host, CAN is in parallel. In
  both cases, you need to flash the corresponding program. » **Un seul des deux ports relie les
  cartes entre elles ; l'autre est le port « hôte » (onduleur ou PC). Le firmware de la carte
  fixe ce choix.**
- Brochage RS485 : broches 1 et 8 = B, 2 et 7 = A, 3 et 6 = GND, 4 et 5 non connectées (9–16 :
  même chose sur la deuxième prise). CAN : 5 = CAN-H, 4 = CAN-L, 3 et 6 = GND, 1, 2, 7 et 8 non
  connectées.
- Débits : CAN 500 kbit/s, RS485 9600 bit/s, les deux utilisables par un PC. Fonction annoncée
  du logiciel PC : « Configure information to each module through the host computer ».
- **Page Daly** « [Interface board specifications](https://www.dalybms.com/news/interface-board-specifications/) » :
  même règle (CAN vers l'onduleur → RS485 entre les cartes, et inversement, avec un firmware
  différent) ; fonction « Set BMS parameters » annoncée ; RS232 et écran ne s'utilisent pas en
  même temps.
- **Manuel PC Master** ([lien](https://www.microcharge.de/anleitungen/PC_Master_Software_V1.0_manual.pdf)) :
  le choix du « board number » donne les informations de chaque BMS en parallèle. Le manuel ne
  dit pas si les écritures passent d'une carte à l'autre.
- Aucune source (Daly, forums DIY Solar, Victron, onvolt.pl) ne décrit des cartes reliées
  **à la fois** en CAN et en RS485, ni l'écriture d'un paramètre d'un pack esclave à travers les
  cartes.

État des BMS (écran Fabrication lu le 02/12/2026 sur les 3 packs) : `inverter_port = RS485`,
`inverter_brand = NONE`. C'est cohérent avec le firmware actuel des cartes : CAN pour relier les
cartes, RS485 pour le port hôte. `can_res` et `rs485_res` valent ON sur les packs 1 et 2, OFF sur
le pack 3. Ce sont des réglages des BMS ; on ne sait pas s'ils commandent les résistances des
cartes.

Conséquences pour l'installation :

- **RS485 n° 2 du Pi5 → port RS485 d'une carte** : c'est le rôle « hôte » que le firmware
  actuel donne déjà à ce port. Pas de changement de firmware, chaînage CAN 1-2-3 inchangé.
- **RS485 vers le Pi5 et CAN vers un onduleur en même temps** : pas possible avec 3 cartes en
  parallèle, car l'un des deux ports doit relier les cartes entre elles. Le GX reçoit
  aujourd'hui les batteries par le Pi5 (151–153) : aucune liaison CAN directe n'est nécessaire.
- **Chaîner aussi le RS485 entre les 3 cartes** : non documenté. Les 3 ports hôtes se
  retrouveraient sur la même paire. Si plusieurs cartes répondent à la même requête, les trames
  entrent en collision (le RS485 n'a pas d'arbitrage, contrairement au CAN). Ne pas le faire
  avant d'avoir testé la carte 1 seule.
- **Hypothèse de l'utilisateur : les modifications ne passeraient que par la liaison RS485.**
  Arguments pour : l'écran écrit par la liaison série de sa carte, jamais par le CAN (§3) ; la
  fiche annonce la configuration de chaque module depuis le PC. Inconnu : si une écriture reçue
  par la carte 1 atteint aussi les packs 2 et 3.

Précision des étapes 5 et 6 : brancher le RS485 n° 2 sur une prise RS485 de la **carte 1
seule**, écouter, puis lire.

- **Résultat attendu**, sur la foi de la fiche et du manuel : la carte 1 répond à 9600 bit/s et
  donne accès en lecture aux 3 packs selon l'adresse DIP, comme sur le CAN.
- **Ce que chaque résultat décide** :
  - (a) La carte 1 donne les 3 packs, avec les valeurs lues sur le CAN : une seule liaison, pas
    de chaînage RS485. Les écritures se testent d'abord sur le pack 1, puis sur le pack 2.
  - (b) La carte 1 ne donne que le pack 1 : ajouter la carte 2 sur la même paire, en lecture
    seule, en vérifiant qu'une seule carte répond par adresse. Si deux cartes répondent : une
    liaison par carte.
  - (c) La carte 1 ne répond pas : le port attend un protocole d'onduleur. Repli : liaison
    directe avec chaque BMS.

## 6. Points en suspens, hors de ce chantier

- `api_key` n'est vérifiée nulle part dans le serveur (préexistant).
- Le test « rejet histogram_quantile » de `deploy-pi5.sh` échoue (réponse `execution`, test qui
  attend `bad_data`) — préexistant.
- Les horloges des BMS avancent d'environ 2 min par heure (packs 1 et 2) ; mise à l'heure
  possible depuis la page quand les écritures seront rétablies.
- Un déploiement complet (`deploy-pi5.sh`, après tests et clippy) prend environ 20 minutes.
- **Arrêt de `daly-bms` bloqué plusieurs minutes** (préexistant). Le 02/12/2026, chaque arrêt
  survenu 17 à 19 minutes après le démarrage précédent a duré 4 à 7 minutes (12 h 11, 12 h 35,
  13 h 07, 15 h 21, 15 h 43 ; à 17 h 20, processus tué au bout de 4 min 40 s), alors que le
  journal indiquait « Arrêt gracieux terminé » aussitôt ; tous les autres arrêts ont été
  immédiats. Hypothèse : une tâche de fond périodique (entretien de la base de métriques,
  12 Go) lancée environ 17 minutes après le démarrage, que le processus attend avant de sortir ;
  `TimeoutStopSec=30min` dans l'unité. Pendant ce temps, plus aucune publication vers Victron.
  À vérifier (quelle tâche tourne à ce moment) puis corriger. En attendant, si l'arrêt dépasse
  1 minute après « Arrêt gracieux terminé » : `sudo systemctl kill -s SIGKILL daly-bms`.

## 7. Références

| Élément | Emplacement |
|---|---|
| Plan et statut de la page | `docs/PLAN-parametrages-bms.md` |
| Protocole du bus CAN des cartes | `docs/protocole-can-dl-wnt.md` |
| Catalogue des champs | `crates/daly-bms-server/src/bms_can_catalog.rs` |
| Client CAN, décodage | `crates/daly-bms-server/src/bms_can.rs` |
| API de la page | `crates/daly-bms-server/src/api/bms_can.rs` |
| Page | `crates/daly-bms-server/templates/settings.html` |
| Bus RS485 partagé (Modbus) | `crates/rs485-bus/src/lib.rs` (SharedBus), `docs/integration-materiel.md` §2 |
| Ancienne écriture Daly A5 (RS485) | `daly-bms-core/src/write.rs` |
| Table Modbus de BMSTool | `C:\Daly-RE\src\PCMaster.Common\ModbusRegisterMap.cs` (hors dépôt, ne jamais copier) |
| Scripts de session sur le Pi5 | `/mnt/nvme/can-sessions/` (`cansession.sh`, `can-l3-*.sh`, journaux) |
| Documentation du HAT | `C:\Victron-captures\BMS\Spotpear HAT RS485 CAN Isolato per Raspberry Pi.pdf` |
