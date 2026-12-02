# Transition — mise en service du HAT Waveshare RS485 CAN (B) sur le Pi5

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
