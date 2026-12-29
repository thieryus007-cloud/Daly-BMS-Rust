# Transition — architecture RS485 : cartes WNT, BMS Daly et Pi5

Document de reprise pour une nouvelle session. Il remplace, pour la partie BMS, le §5 de
`docs/TRANSITION-hat-rs485-can.md` (le HAT y reste décrit).

**Pour reprendre** :

1. Lire ce document en entier, puis `CLAUDE.md`, `docs/TRANSITION-gestion-bms-can.md` §3 (règles
   de travail) et §8.4 (incident du 02/12/2026), `docs/TRANSITION-hat-rs485-can.md` §3, §4 et
   §5.1, `docs/protocole-can-dl-wnt.md`.
2. Le §0 donne l'état en service ; le §8, les options étudiées pour le port CAN du HAT et
   la décision du 04/12/2026 (port non utilisé). Les §5 et §6 datent d'avant la mise en
   service.

## 0. État actuel (03/12/2026) — option A en service : temps réel, paramètres, écritures

> **Ports depuis le 29/12/2026** : le CM5 est dans un boîtier IPCBOX-CM5-A. Le bus ATS / ET112 /
> PRALRAN est sur CH0, `/dev/ttyAMA2` ; la chaîne des cartes DL-WNT est sur CH1, `/dev/ttyAMA3`.
> Le HAT et les noms `ttySC0` / `ttySC1` cités ci-dessous décrivent l'ancien montage
> (`docs/PLAN-changement-boitier-cm5.md`).

Les §1 à §6 ci-dessous gardent l'analyse d'avant les essais ; ce paragraphe donne ce qui est
établi depuis.

- **En production** : `daly-bms-server` @ 601cac4. Section `[bms_can]` de
  `/etc/daly-bms/config.toml` : `interface = ""`, `transmit = false`,
  **`write_enabled = true` (permanent, décision de l'utilisateur du 03/12)**,
  **`rs485_port = "/dev/ttySC1"`** (HAT, port RS485_1, depuis le 03/12 à 15 h 03),
  `rs485_baud = 9600`. Sauvegardes : `config.toml.bak.20261203-avant-rs485` (avant le
  RS485), `config.toml.bak.20261203-135127-avant-ecriture-permanente` (avant
  `write_enabled = true`), `config.toml.bak.20261203-150300-avant-hat-ttySC1` (port CH340).
- **Bus ATS / ET112 / PRALRAN** sur le HAT, port RS485_0 : `[serial] port = "/dev/ttySC0"`
  depuis le 03/12 à 15 h 55 (sauvegarde `config.toml.bak.20261203-155526-avant-hat-ttySC0`,
  port FTDI). Fils de l'adaptateur FTDI déplacés A → A, B → B, masse → G, cavalier 120R en
  place ; 5 appareils lus, 0 délai dépassé, 0 erreur CRC ; GX : ET112, météo et ATS
  connectés. L'adaptateur FTDI reste branché en USB, sans fils : retour arrière = remettre
  les fils dessus et restaurer la sauvegarde.
- **HAT RS485 CAN (B)** (Waveshare, vendu par Spotpear) : `/boot/firmware/config.txt`,
  section `[all]` (sauvegarde `config.txt.bak.20261203-143833-avant-hat`) :

  ```
  dtparam=spi=on
  dtoverlay=mcp2515-can0,oscillator=16000000,interrupt=25
  dtoverlay=sc16is75x-spi,sc16is752,spi1-1cs,spi1-0,int_pin=24
  ```

  - `sc16is752-spi1` est obsolète sous le noyau 6.18 (README des overlays) ; quartz du
    SC16IS752 = 14,7456 MHz (valeur par défaut, confirmée : trames correctes à 9600).
  - RS485_0 = `/dev/ttySC0` (bus ATS / ET112 / PRALRAN), RS485_1 = `/dev/ttySC1` (chaîne des cartes),
    `root:dialout` ; `dalybms` est dans `dialout`.
  - CAN : `MCP2515 successfully initialized`, `can0` monté à 500 kbit/s par
    `can0-listen.service`, **en écoute seule** depuis le 04/12/2026 à 11 h 56
    (`/etc/daly-bms/can0.env` : `CAN0_LISTEN_ONLY=on`, sauvegarde
    `can0.env.bak.20261204-115619-avant-option-A`), rien de câblé, **non utilisé par
    décision de l'utilisateur du 04/12** (option A, §8 ; `interface = ""`).
    **Oscillateur 16 MHz vérifié** (03/12, 17 h 20) :
    en boucle interne du contrôleur (rien n'est émis sur le connecteur), 200 trames
    rebouclées sur 200 à 10 et 50 kbit/s, 11,195 et 2,379 ms par trame → 110 bits par
    trame + 0,18 ms de traitement (111 bits attendus à 16 MHz ; 222 à 8 MHz, 148 à
    12 MHz). Script : `/mnt/nvme/rs485-sessions/can_loop.py`. Après un essai en boucle
    interne, `ip link set can0 type can loopback off` avant de relancer
    `can0-listen.service` (le service ne remet pas ce mode à zéro).
  - **Câblage de la chaîne** : prise RS485 de WNT-1 (RJ45, paire orange 1-2, masse 3/6) →
    bornier RS485_1 (A, B, G), cavalier sur 120R. La polarité a été trouvée par essai
    (inversion des fils orange et blanc-orange). Signe d'une polarité inversée : le HAT
    reçoit des octets illisibles en motif `e5 xx e5 xx … ff ff` (simulation d'un bloc réel
    inversé) ; il suffit alors de permuter A et B.
  - Le CH340 (`/dev/serial/by-id/usb-1a86_USB_Serial-if00-port0`) reste branché, sans câble :
    retour arrière = recâbler la chaîne dessus et remettre son chemin dans `rs485_port`.
- **Temps réel** : les 3 packs dans l'API et sur le GX (`battery.mqtt_1` à `mqtt_3`,
  `Connected = 1`, instances 151 à 153). La batterie active du GX reste la SmartShunt
  (`battery/274`). Chaque pack est relu toutes les 2 s environ ; sur 10 min : environ
  1 900 réponses. Sans diffusion de la carte 1 : 0 délai dépassé, 0 octet écarté (pas
  d'écho sur la chaîne). Avec diffusion : environ 1,3 % de délais dépassés et 2 800 octets
  écartés. Requêtes de paramètres (`jobs`) : 30 sur 10 min, aucune sans réponse.
- **Page « Paramétrages BMS » en Modbus** (`transport = "rs485"`) : 169 champs (147
  modifiables, 11 verrouillés), 15 commandes. Un pack est lu en une fois (6 zones :
  `0x100`–`0x1FF` et `0x220`–`0x22B`, plus le registre `0x20F` lu à part) en 1,1 à 1,2 s,
  puis gardé 10 min ; « Tout relire » force la relecture. Les 5 écrans des 3 packs sont
  lus en entier. Champs sans valeur : `one_line` (`0x220` = `0xFFFF`), `cap_learn`
  (apprentissage de capacité, `0x20F` : la carte répond, valeur hors 0–255, sur les 3
  packs) et les champs non disponibles par les cartes (affichage de l'écran Daly,
  Bluetooth, « Restore default »). `heat_force` (chauffage forcé, `0x1F7`) : OFF sur les
  3 packs.
- **Recharge des paramètres par les cartes 1 et 2** : une lecture de paramètres peut faire
  recharger à la carte les paramètres de son BMS, pendant 35 à 45 s. Pendant ce temps, la
  carte 1 renvoie des zones à zéro et un bloc temps réel vide (registre 60 = 0 cellule), la
  carte 2 ne répond plus ; la carte 3 n'est pas touchée. Observé avec l'ancien code (lecture
  écran par écran) et lors d'un essai isolé en lecture seule ; pas observé sur les 5 lectures
  faites par le code en service (03/12, 13 h 22 – 13 h 24). La condition exacte qui le
  déclenche n'est pas établie.
  Le code le gère : une zone à zéro ou sans réponse est relue toutes les 3 s (75 s au plus),
  une lecture incomplète n'est pas gardée, un bloc temps réel vide n'est pas transmis au
  décodeur (journal : `bloc temps réel vide`, statistique `empty_blocks`).
- **Réglages des packs** : alignés sur les 3 packs (04/12/2026 : 30 écritures à midi, puis
  16 écritures des valeurs de reprise de tension à 20 h 18, 8 écritures des reprises
  d'écart à 20 h 31, puis 05/12 à 06 h 20 : 2 écritures « Fabrication » sur le pack 3 ;
  toutes confirmées par relecture ; journaux `/mnt/nvme/rs485-sessions/ecritures-bms-20261204.log`,
  `ecritures-bms-20261204-reprises.log`, `ecritures-bms-reprises-ecarts.log` et
  `ecritures-bms-fabrication.log` sur le Pi5, avec les anciennes valeurs).

  | Réglage (3 packs) | Valeur |
  |---|---|
  | Charge, sous-température (l1 / l2 / reprise r2 / l3 / r3) | 10 / 0 / 5 / −10 / −5 °C |
  | Charge, surchauffe (l1 / l2 / r2 / l3 / r3) | 40 / 50 / 45 / 60 / 55 °C |
  | Décharge, sous-température (l1 / l2 / r2 / l3 / r3) | 0 / −10 / −5 / −20 / −15 °C |
  | Décharge, surchauffe (l1 / l2 / r2 / l3 / r3) | 55 / 60 / 55 / 65 / 60 °C |
  | Ouverture équilibrage (tension / écart) | 3,40 V / 0,015 V |
  | Calibrage SOC 0 % / 100 % | 2 700 / 3 445 mV |
  | Surtension cellule (l1 / l2 / l3 / reprise r2 / r3) | 3 550 / 3 600 / 3 600 / 3 550 / 3 550 mV |
  | Surtension pack (l1 / l2 / l3 / r2 / r3) | 56,0 / 56,5 / 56,5 / 56,0 / 56,0 V |
  | Sous-tension cellule (l1 / l2 / l3 / r2 / r3) | 2 900 / 2 850 / 2 850 / 3 000 / 2 900 mV |
  | Sous-tension pack (l1 / l2 / l3 / r2 / r3) | 48,5 / 48,0 / 48,0 / 50,4 / 48,8 V |
  | Écart de tension cellules (l1 / l2 / l3 / r2 / r3) | 150 / 250 / 250 / 100 / 100 mV |
  | Écart de température (l1 / l2 / l3 / r2 / r3) | 10 / 15 / 15 / 14 / 14 °C |
  | Chauffage : mise en marche / arrêt | 0 / 5 °C |
  | Démarrage du ventilateur | 45 °C |
  | Veille | Jamais |
  | Horloge | remise à l'heure chaque nuit à 02:30 (voir plus bas) |
  | Port onduleur / marque | CAN / Victron Energy (pack 3 : écrit le 03/12 à 15 h 11 depuis la page « Paramétrages BMS ») |
  | Résistances de fin de bus CAN / RS485 | ON / ON |

  Chaque valeur de reprise de tension est du bon côté du seuil qu'elle termine : en dessous
  pour une surtension, au-dessus pour une sous-tension.

  Écrans relus en entier sur les 3 packs : « parameter_rw » (109 clés) et « engineering »
  (6 clés) identiques, à part l'horloge ; « manufacturing » (40 clés) : ne diffèrent que
  les valeurs propres à chaque pack (capacité 360 / 320 / 628 Ah, date de fabrication,
  numéro de série, SOC, totaux de charge et décharge).

- **Alarmes de température de charge sur le GX** : `/Alarms/LowChargeTemperature` et
  `/Alarms/HighChargeTemperature` sur `battery.mqtt_1..3` (binaire GX du 04/12, `03c5b19` ;
  l'ancien est conservé en `/data/daly-bms/dbus-mqtt-venus.bak-3386b18`). Niveau Daly ≥ 1
  → 1 : sous 10 °C, chaque pack affiche « Low charge temperature » (avertissement).
- **DVCC** : activé sur le GX depuis le 05/12 17:15 UTC (étape S1), piloté par le BMS agrégé
  `battery.mqtt_bms` (instance 150) publié par `dbus-mqtt-venus`. Détail et valeurs :
  `docs/PLAN-dvcc-bms-agrege.md`.
- **Journal de `dbus-mqtt-venus` sur le GX** : `/var/log/dbus-mqtt-venus/current` (10 × 1 Mo,
  lecture `tai64nlocal < …`), en service depuis le 04/12 ; avant, la sortie était perdue.
- **Service « platform » (sauvegardes du Pi5)** : il n'avait jamais fonctionné, car le nom
  `com.victronenergy.platform` appartient au service `venus-platform` de Venus v3.x
  (« name already taken on the bus »), et `energy-manager` ne publiait qu'un statut fixe.
  Corrigé le 04/12 : service `com.victronenergy.santuario.pi5`, état réel des sauvegardes
  redb (`/Backup/*`) et carte SD (`/SdCard/*`) lu dans systemd, publié toutes les 60 s ;
  `/Connected` passe à 0 après 180 s sans message (`[platform] watchdog_sec`).
- **Telegram** : bot `@santuario_energie_bot` créé le 04/12. Le jeton est à placer
  dans `[alerts]` de `/etc/daly-bms/config.toml`, jamais dans le dépôt.
- Accès au GX depuis le Pi5 : `ssh -i ~/.ssh/id_nanopi root@192.168.1.120`.

- **Câblage** : Pi5 (HAT, RS485_1) → WNT-1 port 1 → WNT-2 → WNT-3, aucune liaison CAN. Les trois BMS
  au board number 1, DIP 1, 2, 3 (inchangés).
- **Protocole du port RS485 des cartes** (firmware 03_WNTK) : Modbus RTU 9600 8N1. La carte
  DIP N répond à l'adresse `0x80 + N`, avec l'adresse de réponse `0x50 + N`, en FC03. Le
  protocole A5 (0x40) ne reçoit aucune réponse. Une seule carte répond par adresse, avec un
  CRC bon : pas de collision sur la chaîne.
  - Temps réel : 127 registres à partir de `0x00` (registre 60 = nombre de cellules).
  - Paramètres : registres `0x100` à `0x22B` (correspondance champ → registre :
    `modbus_location()` dans `bms_can_catalog.rs`). Mot de passe des paramètres en
    `0x126`–`0x128` : jamais lu.
  - Écritures, au format de BMSTool : FC06 (`81 06 01 1b 00 0f a7 f5`) ; FC16 sans octet de
    longueur (`81 10 01 23 00 03 1a 0c 03 0b 37 04 54 c5`, horloge). L'accusé reprend les
    6 premiers octets, environ 40 ms après la requête. **Il vient de `0x51` quel que soit le
    pack écrit** : `82 06 01 1b 00 1e` → `51 06 01 1b 00 1e 74 69`, `82 10 01 23 00 03 …`
    → `51 10 01 23 00 03 7c 6e` (capture brute, cartes 1 et 2 ; la carte 3 n'a pas été
    capturée). Le code reconnaît donc un accusé à sa fonction et à son registre, quelle que
    soit l'adresse. Exceptions possibles : `0x83`, `0x86`, `0x90`.
- **Carte 1 maître de la chaîne, par moments** : la carte 1 émet alors son bloc complet de
  127 registres (adresse 0x51, sans requête) et interroge elle-même les cartes 2 et 3
  (`82 03 00 00 00 7f`, `83 03 00 00 00 7f`), qui répondent depuis 0x52 et 0x53 ; un cycle
  dure environ 1,5 s et occupe presque toute la ligne. Ce mode est intermittent (par
  exemple de 09 h 58 à 10 h 57 le 03/12). Il a démarré 150 ms après chacune des 2 écritures
  FC16 capturées, et après aucune des 2 écritures FC06. Pendant ce mode, des requêtes du Pi5
  restent sans réponse (environ 1,3 % sur 10 min) ; le code interroge dans les silences et
  exploite aussi les blocs des cartes 2 et 3 qui passent sur la ligne. Du 03/12 à 15 h 46
  au 04/12 à 11 h 48, ce mode n'a plus été vu, sauf 2 blocs le 03/12 à 16 h 28
  (statistiques `RS485 WNT` : 0 bloc complet, 0 octet écarté, 0 délai dépassé).
- **Écran Daly sur WNT-1** (observation de l'utilisateur, 04/12/2026) : il affiche
  correctement BMS-360 et BMS-320 ; pour BMS-620, il indique « Online » sans afficher les
  données. Cause non établie, voir §8.5.
- **CH340** (retour arrière) : il livre les octets reçus par paquets USB de 32, soit un paquet
  toutes les 33 ms environ à 9600 bit/s. Un silence de moins de 50 ms n'est donc pas une fin
  de trame ; le code garde cette règle, valable aussi pour le HAT.
- **Code** : `crates/daly-bms-server/src/bms_wnt.rs`, `bms_can_catalog.rs`,
  `api/bms_can.rs` (`ParamBackend` : RS485 prioritaire, sinon CAN).
  - Le module écoute la diffusion de la carte 1.
  - Il interroge les autres packs par demi-blocs (64 + 63 registres), juste après la fin
    d'une diffusion.
  - Il convertit chaque bloc en trames au format CAN et les passe au `CanDecoder` : les
    snapshots, les alarmes, Victron et la page Surveillance ne changent pas.
  - Les lectures et écritures de paramètres passent par une file de requêtes, servie avant
    le temps réel, sur la même ligne.
  - Configuration : `[bms_can] rs485_port`, avec `interface = ""` et `transmit = false`.
  - Statistiques dans le journal toutes les 10 min : `RS485 WNT : statistiques`.
- **Écritures validées le 03/12/2026, l'utilisateur présent** (par l'API, avec
  `write_enabled = true` le temps des essais ; sauvegardes
  `/etc/daly-bms/config.toml.bak.20261203-*-avant-essai-ecriture*`, restaurées après) :

  | Écriture | Pack | Accusé | Relecture |
  |---|---|---|---|
  | FC06 `0x11B` = 0,015 V (même valeur) | 1 | 0x51, conforme | 0,015 V |
  | FC06 `0x11B` 0,015 → 0,016 V | 1 | 0x51, conforme | 0,016 V (après 23 s) |
  | FC06 `0x11B` 0,016 → 0,015 V | 1 | 0x51, conforme | 0,015 V (après 5 s) |
  | FC16 horloge `0x123` | 1, 2, 3 | 0x51 (packs 2 et 3 : non reconnu avant 2b3ccc5) | à −3, 0 et −1 s |
  | FC06 `0x11B` = 0,030 V (même valeur), en service @ 2b3ccc5 | 2, 3 | 0x51, conforme | 0,030 V |
  | FC06 `0x11B` = 0,015 V (même valeur), par le HAT | 1 | 0x51, conforme | 0,015 V |
  | Commandes MOS de charge arrêt / marche (`0x121`) | 1 | 0x51, conforme | état vu par l'utilisateur |
  | Commandes MOS de décharge arrêt / marche (`0x122`) | 1 | 0x51, conforme | état vu par l'utilisateur |
  | MOS charge arrêt / marche, décharge arrêt / marche, @ 1704ad7 (15 h 27) | 1 | 0x51, conforme | `confirmed: true` en 4 à 7 s (4 sur 4) |
  | Équilibrage marche / arrêt (`0xF6`), @ 601cac4 (17 h 40) | 1 | 0x51, conforme | `balance_state` 0 → 2 en 4 s (1 cellule, 926 mA), → 0 en 2 s |
  | Limitation de courant marche / arrêt (`0xF7`) | 1 | 0x51, conforme | `limit_state` 0 → 1 en 4 s (MOS de charge ouvert, courant 0), → 0 en 2 s (MOS de charge refermé) |
  | Chauffage forcé marche / arrêt (`0x1F7`) | 1 | 0x51, conforme | relu ON puis OFF ; MOS de chauffage resté à l'arrêt (3 s d'observation, 8 °C) |

  Après ces 6 commandes, les 169 champs du pack 1 relus sont identiques à ceux d'avant
  (hors horloge, SOC et totaux de charge / décharge).

  Les 3 packs et le GX sont restés à jour pendant et après chaque essai, sauf pendant les
  commandes MOS de 14 h (voir ci-dessous).
- **Rechargement des données par la carte 1 autour des commandes MOS** : avec 2b3ccc5
  (14 h), bloc temps réel vide ou aucune réponse pendant 14 à 38 s après chacune des 4
  commandes, pack 1 « publication suspendue » pendant ce temps. Avec 1704ad7 (15 h 27),
  aucun rechargement sur 4 commandes (0 bloc vide, 0 suspension). Ce qui le déclenche n'est
  pas établi. Le code le gère : il attend la carte avant d'envoyer une commande ou une mise
  à l'heure (60 s au plus), et une commande MOS ne répond 200 que si deux blocs reçus après
  la commande montrent le nouvel état (`confirmed`, 60 s au plus ; sinon 502).
- **Écritures depuis la page « Paramétrages BMS »** : actives en permanence ; chaque écriture
  exige le mot de passe et la confirmation, et est journalisée
  (`journalctl -u daly-bms | grep -E 'ÉCRITURE|COMMANDE'`).
- **Mise à l'heure automatique des BMS chaque nuit à 02:30** (décision de l'utilisateur du
  04/12/2026, seule écriture automatique) : `bms-clock-sync.timer` → `bms-clock-sync.sh`
  → `POST /api/v1/bms/N/can/clock` pour les packs 1 à 3 (même chemin que le bouton
  « Heure Pi5 »). Raison : le 04/12 à 12 h 26, 22,7 h après la mise à l'heure du 03/12 à
  13 h 42, les horloges avaient +65, +62 et +25 min d'avance (2,9, 2,7 et 1,1 min/h). Entre
  la mise à l'heure du 02/12 (13 h 15) et celle du 03/12, la dérive n'avait été que de
  +11 min (pack 1) et +3 min (pack 3) en 24 h ; cause de cet écart non établie. Une
  écriture FC16 a déclenché 2 fois sur 2 le mode maître de la carte 1 le 03/12 (voir
  ci-dessus) : géré par le code, à surveiller dans les statistiques `RS485 WNT` après
  02:30. Journal : `journalctl -t bms-clock-sync`. Installé le 04/12 ; exécution d'essai le
  04/12 à 12 h 33 : 3 packs confirmés en 22 s (avance avant : +66, +62, +26 min ; après :
  −2 s), mode maître de la carte 1 non déclenché (tranche 12 h 28 – 12 h 38 : 0 bloc
  complet, 2 délais dépassés). Premier déclenchement du timer le 05/12 à 02:30 : 3 packs
  confirmés en 15 s (avance avant : +37,6, +35,0, +12,1 min ; après : −2, −2, −1 s), mode
  maître non déclenché (tranche 02 h 26 – 02 h 36 : 12 tâches, 1 délai dépassé, 0 bloc vide).
- **Commandes laissées sans essai — décision de l'utilisateur du 03/12/2026** (« les
  commandes les plus intéressantes ont été validées ») ; ne pas les essayer sans nouvelle
  demande de sa part :
  - apprentissage de capacité (`0x20F`) : réglage OFF/ON permanent selon BMSTool, valeur
    non fournie par les cartes → valeur d'origine inconnue (lisible par BMSTool en
    Bluetooth) ;
  - redémarrage (`0xF0`), veille (`0xF1`, réveil par bouton ou chargeur) et mode ingénieur
    (`0xFD`, effet non documenté, sans commande inverse) : code prêt, aucune envoyée.
- **Port CAN du HAT : non utilisé** (décision de l'utilisateur du 04/12/2026, option A) ;
  `can0` en écoute seule, non câblé. Options étudiées et conditions pour revenir sur ce
  choix : §8.
- **Pack 3 (BMS-620) — réglage PROVISOIRE depuis le 09/12/2026 12 h 42** : `soc_cal.v100` =
  3550 mV (au lieu de 3445, valeur des 3 packs). Cause : connexion résistante sur la cellule 14
  (liaison 13 ↔ 14 à 30 mV sous 43 A, resserrée → 2 mV ; la cellule 14 reste ~45 mV au-dessus
  de ses voisines en charge, liaison 14 ↔ 15 non accessible sans démontage). Sous charge, la
  cellule 14 dépassait 3445 mV vers 60 % de SOC réel → le BMS recalait le SOC à 100 % chaque
  matin, et l'écart sous courant (≈ 100 mV) déclenchait les alertes « Déséquilibre cellules ».
  SOC réécrit à 66 % (59,9 % avant le saut de 11 h 47 + 38 Ah), vérifié, suivi 3 min.
  **À faire** : quand le pack 3 sera réellement plein, l'utilisateur le déconnecte et resserre
  toutes ses connexions ; ensuite remettre `soc_cal.v100` = 3445 (page « Paramétrages BMS »,
  pack 3) et contrôler l'écart sous charge (< 15 mV attendu sur la cellule 14).
  Journal des écritures : `/mnt/nvme/rs485-sessions/ecritures-bms-20261209-pack3-soc.log`.
- Le SOH n'est pas dans le bloc temps réel ; il est publié à 100 % par défaut.

Règles inchangées : le mot de passe du Pi5 n'est jamais écrit dans le dépôt ; le code
décompilé de BMSTool reste dans `C:\Daly-RE` ; toute **nouvelle sorte d'émission ou
d'écriture** demande l'accord explicite de l'utilisateur, présent, à une heure fixée (il
n'est pas près du PC quand il est près des batteries) ; sauvegarder `config.txt` et
`config.toml` (`sudo cp -p`) avant de les modifier ; ne jamais lancer
`deploy-pi5.sh --apply-config` ; sur le PC, les outils USB/série passent par PowerShell.

---

## 1. Proposition de l'utilisateur (03/12/2026)

Constat de départ : le bus CAN des cartes donne les lectures, pas les écritures (incident du
02/12). Proposition : piloter et surveiller les BMS par une chaîne RS485 entre les cartes WNT.

| BMS | Carte | DIP | Port 1 RS485 | Port 2 RS485 |
|---|---|---|---|---|
| BMS-360 | WNT-1 | ON-OFF (1) | Pi5, câble USB-RS485 | WNT-2 port 1 |
| BMS-320 | WNT-2 | OFF-ON (2) | WNT-1 port 2 | WNT-3 port 1 |
| BMS-620 | WNT-3 | ON-ON (3) | WNT-2 port 2 | — |

- **Aucune liaison CAN** : ni entre les cartes WNT (confirmé par l'utilisateur le 03/12), ni
  entre WNT-1 et le Pi5. Écran tactile débranché.
- Câblage en place le 03/12/2026.
- Prérequis proposé : BMS-360 = adresse 0x01, BMS-320 = 0x02, BMS-620 = 0x03. Le câble
  USB-RS485 serait déplacé sur WNT-2 port 1, puis WNT-3 port 1, pour changer l'adresse de
  BMS-320 puis de BMS-620, puis remis sur WNT-1.
- Ensuite : page « Paramétrages BMS » en RS485, publication vers Victron comme avant.
- HAT : valider qu'il fonctionne, sans l'utiliser pour l'instant.

## 2. État relevé le 03/12/2026, 08 h 52 – 08 h 55

- **Pi5** : injoignable avant sa remise sous tension par l'utilisateur, démarré à 08 h 52.
- **USB** :
  - FTDI `BG03CWA2` → `/dev/ttyUSB0`, bus ATS, ET112 ×3 et PRALRAN : interrogés, 0 erreur.
  - CH340 (`1a86:7523`) → `/dev/ttyUSB1`, nommé
    `/dev/serial/by-id/usb-1a86_USB_Serial-if00-port0` : c'est le câble vers WNT-1. Aucun
    programme ne l'ouvre. Le CH340 n'a pas de numéro de série : si un deuxième CH340 est
    branché, utiliser `/dev/serial/by-path/`.
- **CAN** : pas de dongle, pas de `can0`. `daly-bms` retente toutes les 5 s (`No such
  device`) : **les BMS ne sont plus lus**.
- **GX** : batteries 151, 152 et 153 `Connected = 0`. La batterie active est la SmartShunt
  300A (instance 274).
- **HAT** : SPI désactivé (`#dtparam=spi=on`), aucun overlay, pas de `/dev/ttySC*`.
- **Configuration de production** inchangée : `[bms_can] enabled = true`, `transmit = true`,
  `write_enabled = false` ; `[serial] port` = FTDI.
- **Écoute de la ligne RS485 de WNT-1** (30 s, 9600 8N1, aucune émission) : 0 octet. C'était
  attendu, car un port hôte ne parle que si on l'interroge. Ce silence ne prouve pas que le
  câble est bon.

## 3. Analyse de la méthode

### 3.1 Ce qui est établi

- Bus CAN des cartes : lectures fiables. Les écritures sont dangereuses : l'écriture d'un seuil
  a mis la carte 2 en boucle pendant 37 min le 02/12.
- DIP ON-OFF = 1, OFF-ON = 2, ON-ON = 3 : conforme à la table de la fiche technique. Déjà en
  place.
- Une écriture par liaison série est plausible : l'écran tactile écrit au BMS de sa carte par
  la liaison série de cette carte, jamais par le CAN (02/12).

### 3.2 Point bloquant : le changement d'adresse des BMS

Il y a deux adresses différentes :

- **l'adresse DIP de la carte** : numéro du pack entre les cartes (1, 2, 3) ;
- **le « board number » du BMS** : adresse du BMS sur la liaison entre la carte et son BMS.
  La carte n'interroge que le board 1.

Essai de l'utilisateur, le 01/12/2026 :

- BMS-360 passé au board 4 : sa carte l'a perdu. Revenu à 1 : données revenues.
- BMS-320 au board 2 : la carte était « Online », mais toutes ses valeurs étaient à zéro.
  Passé à 1 : données correctes.

**Conséquence : mettre BMS-320 à 2 et BMS-620 à 3 couperait ces deux BMS de leur carte.** Les
trois BMS restent au board 1 ; ce sont les DIP des cartes qui distinguent les packs.

### 3.3 Ce que le Pi5 a en face de lui sur une prise RS485 de carte

La carte communique avec son BMS par une liaison UART (connecteur P2, `UART_RX2/TX2`, fiche
DL-WNT). Ses prises RS485 sont gérées par le microcontrôleur de la carte. Le Pi5 branché sur
WNT-2 parle donc à la carte 2, pas directement au BMS-320. Changer une adresse de BMS par ce
chemin supposerait que la carte relaie l'écriture à son BMS. C'est inconnu, et une écriture
relayée a déjà bloqué la carte 2 le 02/12.

### 3.4 Rôle des ports avec le firmware actuel des cartes (03_WNTK)

- Le CAN relie les cartes et le RS485 est le port hôte. Les 3 BMS ont `inverter_port = CAN`
  et `inverter_brand = Victron Energy` (relu en Modbus le 04/12 ; voir §0). La lecture par le
  CAN du 02/12 donnait RS485 / NONE sur les 3 packs : le pack 3 l'était encore le 03/12 à
  13 h 22, les packs 1 et 2 étaient déjà en CAN / Victron Energy à la première lecture Modbus.
- La chaîne RS485 relie donc **trois ports hôtes**.
- Selon la fiche technique, relier les cartes par le RS485 demande l'autre firmware : « When
  CAN is the host, RS485 is used in parallel, and when RS485 is the host, CAN is in parallel.
  In both cases, you need to flash the corresponding program. »
- La documentation ne dit ni comment chaque carte répond sur son port hôte, ni ce qu'elle
  fait sans liaison CAN avec les autres cartes.
- **Les cartes ne sont plus reliées en CAN** (03/12). Chaque carte est donc seule avec son
  BMS : la carte 1 ne peut pas relayer les packs 2 et 3. Sur la chaîne RS485, une carte peut
  au mieux répondre pour son propre pack. L'option A ne marche que si les trois cartes
  répondent à **trois adresses différentes**, tirées de leur DIP. Si elles répondent toutes à
  la même adresse (leurs BMS étant tous au board 1), leurs réponses se superposent.

### 3.5 Indices tirés de BMSTool décompilé (`C:\Daly-RE\src`)

- **Modbus RTU sur liaison série** (`SerialUpgrade.cs`, `UpgradeProtrol.cs`) : l'adresse
  esclave vaut 0x80 + board number, soit 0x81 pour le board 1. Lecture en FC03, écriture en
  FC06/FC16 à la même adresse.
- **Mode « Parallel Manage »** (`FrmParallel.cs`) : BMSTool interroge 0x81 à 0x90 (FC03,
  registres 0x00–0x7E). Les réponses reviennent avec l'adresse 0x50 + N (0x51 pour le pack 1).
- **Registres pour reconnaître un pack** (`PCMaster.Common\ModbusRegisterMap.cs`) : 0x38 =
  tension totale, 0x3A = SOC. La capacité nominale serait en 0x109–0x10A (bloc 0x100, à
  confirmer) : 360, 320 ou 628 Ah, ce qui identifie le BMS sans ambiguïté.
- **Protocole Daly A5** (code actuel `crates/daly-bms-core`) : adresse 0x3F + board, soit
  0x40 pour le board 1, et commandes 0x90 et suivantes.

## 4. Deux architectures possibles

### Option A — chaîne RS485 des cartes (proposition de l'utilisateur), BMS au board 1

Conditions, qu'aucune documentation ne garantit :

1. chaque carte répond sur son port RS485 à une adresse qui lui est propre, ou la carte 1
   répond pour les trois packs, mais **jamais deux cartes à la même requête** (le RS485 n'a
   pas d'arbitrage) ;
2. la carte relaie une écriture vers son BMS sans se bloquer.

Avantage : le câblage est en place, avec un seul port sur le Pi5.

Limite : sans CAN vers le Pi5, la détection de rafale (journal `rafale anormale`) ne voit plus
une carte en boucle.

### Option B — liaison directe avec le port RS485 propre de chaque BMS

Un port du Pi5 par BMS, puisque les trois sont au board 1 :

- HAT RS485 n° 1 ;
- HAT RS485 n° 2 ;
- câble CH340.

Le FTDI reste sur ATS, ET112 et PRALRAN.

Ce qui est acquis :

- Le Pi5 a lu et écrit les BMS en RS485 jusqu'au 01/12, en protocole A5 avec
  `daly-bms-core`. Écritures disponibles : MOS, SOC, seuils, équilibrage (`write.rs`).
- La carte et le Pi5 branchés sur le même BMS ont fonctionné ensemble, lors d'un essai court
  le 01/12, de 10 h 48 à 10 h 50.
- Les cartes, leur liaison CAN et l'écran ne changent pas.

À faire :

- gérer un port série par BMS dans `daly-bms-server` (code) ;
- poser trois câbles vers les ports RS485 des BMS.

### Recommandation

1. Tester d'abord l'option A **en lecture seule** (étape 2 du §6). Le câblage est en place et
   le test prend environ 15 minutes, utilisateur présent.
2. Si une condition de A n'est pas remplie, passer à l'option B.
3. Dans les deux cas, **aucun changement d'adresse de BMS**.

## 5. Questions à poser au début de la conversation

1. ~~Les cartes sont-elles encore reliées entre elles en CAN ?~~ **Non** (réponse de
   l'utilisateur le 03/12/2026 ; c'était déjà dit dans sa description, ne pas reposer la
   question).
2. Quel quartz porte le MCP2515 du HAT (8, 12 ou 16 MHz, marqué sur le composant) ? Et où sont
   les cavaliers de terminaison 120 Ω (CAN et deux RS485) ?
3. Pour l'option B seulement : le port RS485 propre de chaque BMS est-il libre et accessible ?

## 6. Étapes

Avant chaque étape : énoncer le résultat attendu et ce que chaque résultat déciderait.

| # | Étape | Vérification | Retour arrière |
|---|---|---|---|
| 0 | Mettre `CAN0_LISTEN_ONLY=on` dans `/etc/daly-bms/can0.env`, après sauvegarde : une fois le HAT activé, son MCP2515 prendra le nom `can0`, et rien ne doit être émis sur un port CAN non branché | `ip -d link show can0` affiche `LISTEN-ONLY` après l'étape 1 | restaurer `can0.env` |
| 1 | **Valider le HAT** : sauvegarder `config.txt`, puis ajouter `dtparam=spi=on`, `dtoverlay=mcp2515-can0,oscillator=<quartz>,interrupt=25` et `dtoverlay=sc16is752-spi1,int_pin=24`. Vérifier d'abord la présence de ces overlays dans `/boot/firmware/overlays`, puis redémarrer | `dmesg` : MCP2515 initialisé, pas d'erreur SPI ; `can0`, `/dev/ttySC0` et `/dev/ttySC1` présents. Essai CAN en boucle interne (`loopback on`, une trame émise puis reçue). Essai RS485 : l'utilisateur relie SC0 et SC1 (A–A, B–B), octets émis d'un côté puis reçus de l'autre | restaurer `config.txt`, redémarrer |
| 2 | **Option A, lectures seules** sur le CH340, 9600 8N1, heure fixée avec l'utilisateur. (a) Modbus FC03 d'un registre (0x3A, SOC) vers 0x81, puis 0x82, puis 0x83 : une requête à la fois, 3 essais chacune, 1 s d'écart, octets bruts enregistrés. (b) Même chose en A5 0x90 vers 0x40, 0x41, 0x42. (c) Si une adresse répond, lire la capacité nominale pour savoir quel BMS a répondu | voir la grille ci-dessous | arrêter les requêtes |
| 3 | **Option A, écriture** (seulement si l'étape 2 est concluante) : réécrire **sans changement** l'écart d'ouverture d'équilibrage (déjà modifié sans souci depuis l'écran le 02/12), sur le pack 1, puis sur le pack 2. Utilisateur présent devant les cartes | relecture conforme ; LED et écran des cartes normaux | débrancher 10 s le câble entre la carte en boucle et son BMS (procédure du 02/12) |
| 4 | **Option B** (si A échoue) : câbler le port RS485 de chaque BMS vers un port du Pi5 ; ajouter dans le code un port par `[[bms]]` ; réutiliser l'interrogation A5 de `daly-bms-core` | les 3 BMS lus, 0 délai dépassé, GX à jour | `[bms_can]` ou état précédent |
| 5 | Passer la page « Paramétrages BMS » en RS485 : à chaque champ du catalogue, associer son registre Modbus (`ModbusRegisterMap.cs`) ou sa commande A5. Lectures d'abord ; écritures sans changement sur un seul pack, utilisateur présent | mêmes valeurs qu'en CAN le 02/12 | `write_enabled = false` |
| 6 | Publication vers Victron comme avant (`bms/N/venus`, instances 151–153) | GX : `Connected = 1` sur 151–153 | — |
| 7 | Mettre à jour `CLAUDE.md`, `docs/integration-materiel.md` §1, `docs/app-daly-bms-server.md` et ce document | — | — |

Grille de décision de l'étape 2 :

- **Prévision** (cartes sans liaison CAN entre elles) : 0x81 et 0x40 obtiennent une réponse.
  La question décisive est de savoir **qui** répond :
  - une seule carte (CRC bon) : l'adressage suit le DIP, et 0x82 et 0x83 doivent alors
    répondre avec les SOC et capacités des packs 2 et 3 ;
  - les trois cartes en même temps (CRC faux, trames superposées) : l'adressage suit le board
    number des BMS, qui vaut 1 partout.
- **Une réponse valide (CRC bon) par adresse, avec le SOC et la capacité du pack attendu** :
  l'option A convient pour les lectures. Passer à l'étape 3.
- **CRC faux ou trames superposées** : plusieurs cartes répondent. Refaire avec WNT-1 seule
  sur la chaîne.
  - Si WNT-1 seule répond proprement, la chaîne n'est pas utilisable telle quelle : option B,
    ou une liaison par carte.
- **Aucune réponse à 9600 bit/s** : le port attend un protocole d'onduleur, ou le câblage A/B
  est inversé. Inverser A et B une fois, puis passer à l'option B.

## 7. Retour arrière

- Pour arrêter la lecture RS485, restaurer `/etc/daly-bms/config.toml.bak.20261203-avant-rs485`
  puis redémarrer `daly-bms`.
- Les cartes n'étant plus reliées en CAN, ce retour arrière ne rend pas les trois packs : le GX
  perd alors les batteries 151 à 153.

## 8. Port CAN du HAT : options étudiées et décision (04/12/2026)

**Décision de l'utilisateur, 04/12/2026 : option A, le port CAN du HAT n'est pas utilisé.**
Appliqué le 04/12 à 11 h 56 : `/etc/daly-bms/can0.env` passé de `CAN0_LISTEN_ONLY=off` à
`on` (sauvegarde `/etc/daly-bms/can0.env.bak.20261204-115619-avant-option-A`), puis
`sudo systemctl restart can0-listen`. Vérifié : `ip -d link show can0` affiche
`can <LISTEN-ONLY> state ERROR-ACTIVE` ; `daly-bms`, qui n'ouvre pas `can0`
(`interface = ""`), n'a pas été relancé et ne signale aucune erreur.

### 8.1 Point de départ

- Les cartes ne sont plus reliées en CAN (03/12). La chaîne RS485 (`/dev/ttySC1`) assure
  seule le temps réel, les paramètres et les écritures.
- Le code lit le CAN et le RS485 en même temps quand `interface` et `rs485_port` sont
  renseignés tous les deux : les deux alimentent le même décodeur (`bms_can.rs`, fonction
  `run`). Les options A et B ne demandent que de la configuration ; l'option C demande du
  code.

### 8.2 Option A : port CAN non utilisé (retenue)

- Rien ne manque : les 3 packs sur le GX, la page « Paramétrages BMS », les écritures.
- `can0` en écoute seule : si un câble CAN est un jour branché sur le HAT, le MCP2515
  n'acquitte aucune trame et n'émet aucune trame d'erreur. En mode normal, il l'aurait
  fait.
- Laissé de côté : le détecteur de rafales (`rafale anormale`), qui ne lit que le CAN et n'a
  pas d'objet tant que les cartes ne sont pas reliées en CAN ; l'affichage du pack 3 sur
  l'écran Daly (§8.5).
- `can0-busoff-watch.service` reste actif, sans effet.

### 8.3 Option B : cartes de nouveau reliées en CAN, HAT en bout de bus, écoute seule (écartée)

Apports :

- un second chemin de lecture, indépendant de la chaîne RS485 : le pack 1 environ toutes
  les 0,35 s (capture du 01/12) au lieu de 2 s ; une lecture qui continue pendant les
  rechargements de carte, les lectures de paramètres et les périodes où la carte 1
  interroge la chaîne ;
- le retour du détecteur de rafales ;
- côté écran, le seul gain serait le pack 3 : sans CAN, l'écran affiche déjà les packs 1
  et 2 (§8.5). Avec les cartes reliées en CAN (01/12 au soir), l'écran avait été validé
  avec les 3 packs.
- Configuration : `interface = "can0"`, `transmit = false`. Le Pi5 n'émet rien sur le
  CAN ; les écritures restent sur le RS485.

Inconnue bloquante : l'adressage RS485 `0x80 + DIP` n'a été établi qu'avec des cartes
**non** reliées en CAN.

- Prévision (non vérifiée) : reliées, les cartes envoient les données de chaque pack au
  maître `0x80` (capture du 01/12), et BMSTool, en « Parallel Manage », interroge `0x81` à
  `0x90` par une seule liaison. La carte maître répondrait alors aussi pour les packs 2 et 3,
  en même temps que les cartes 2 et 3 : trames superposées, CRC faux.
- Test qui tranche (lecture seule, environ 15 min, l'utilisateur présent pour relier les
  cartes en CAN) : FC03 d'un registre vers `0x81`, `0x82` puis `0x83`, 3 essais chacun,
  octets bruts enregistrés.
  - Une réponse au CRC bon par adresse : prévision fausse, B utilisable telle quelle.
  - Trames superposées : il faudrait couper la chaîne RS485 après la carte 1. Les
    écritures vers les packs 2 et 3 n'auraient alors plus de chemin connu (le 02/12,
    l'écran branché sur la carte 1 n'a pas pu écrire au pack 2) : B abandonnée.

### 8.4 Option C : CAN du HAT vers le Cerbo, le Pi5 présenté comme un BMS CAN (écartée)

- Le Pi5 enverrait au Cerbo une batterie unique regroupant les 3 packs, au format BMS CAN
  (SOC, limites de tension et de courant de charge et de décharge), sur un port du Cerbo
  réglé en BMS-Can à 500 kbit/s, distinct du VE.Can de l'Inverter RS (250 kbit/s). Ports
  disponibles sur le Cerbo MK3 : à vérifier.
- Contre : décision de l'utilisateur du 01/12 (pas de liaison CAN vers Victron pour
  l'instant) ; doublon de la publication MQTT en service (batteries 151 à 153) ; le Pi5
  fixerait les limites de charge, un rôle de sécurité ; code d'émission entièrement à écrire.

### 8.5 Écran Daly sur la carte 1, sans liaison CAN

- Observation de l'utilisateur (04/12/2026) : branché sur le port écran de WNT-1, l'écran
  affiche correctement BMS-360 (pack 1) et BMS-320 (pack 2). Pour BMS-620 (pack 3), il
  indique « Online » mais n'affiche pas les données.
- Sans liaison CAN, la carte 1 ne peut tenir les données du pack 2 que de la chaîne RS485.
- Du 03/12 à 15 h 46 au 04/12 à 11 h 48, la carte 1 n'a rien émis sur la chaîne
  (statistiques `RS485 WNT` : 0 bloc complet sauf 2 à 16 h 28 le 03/12, 0 octet écarté ;
  ses requêtes apparaissaient en octets écartés le 03/12).
- **Écran branché depuis le 04/12 vers 11 h 50** (utilisateur) : tranches 11 h 48 – 11 h 58
  et 11 h 58 – 12 h 08, 0 bloc complet, 0 octet écarté, 0 délai dépassé, environ 1 900
  réponses au Pi5. La carte 1 n'interroge donc pas la chaîne pour l'écran : elle tire les
  données du pack 2 des réponses de la carte 2 au Pi5, qu'elle entend passer sur la ligne.
- La cause de l'absence du pack 3 à l'écran n'est pas établie : le Pi5 interroge les
  cartes 2 et 3 de la même façon (demi-blocs de 64 et 63 registres).
- Sans effet sur le Pi5 et le GX : chaque carte répond pour son seul BMS à sa propre
  adresse. Vérifié le 04/12 à 12 h 05 : les 3 packs à jour dans l'API et sur le GX
  (151 à 153, `Connected = 1`), chacun avec ses propres valeurs ; constaté aussi par
  l'utilisateur sur le Cerbo.
