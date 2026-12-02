# Transition — gestion complète des BMS Daly par le bus CAN des cartes parallèles

Document de reprise pour une nouvelle session de travail. Il décrit l'installation actuelle, ce
qui est déjà connu du protocole CAN des cartes parallèles Daly DL-WNT, et le plan pour amener la
gestion des BMS sur le Pi5 en trois niveaux.

**État** : les BMS sont lus en écoute seule sur le bus CAN depuis le commit `dd6903e`. Seules les
valeurs de base (tension, courant, SOC, cellules, températures) sont décodées. Les alarmes,
l'équilibrage et les paramètres ne le sont pas encore. Les écritures sont impossibles.
L'étape 0 est en service depuis le commit `e2abf54` : les anciennes commandes RS485 des BMS
répondent 409. BMSTool est décompilé dans `C:\Daly-RE\src` et le protocole est décrit dans
`docs/protocole-can-dl-wnt.md` (alarmes, équilibrage, MOS, paramètres, écritures).

**Pour reprendre** :

1. Lire ce document en entier, puis `CLAUDE.md` à la racine du dépôt,
   `docs/integration-materiel.md` §1.1 et `docs/protocole-can-dl-wnt.md`.
2. L'étape 0 (§4) et les §5.1 à §5.4 sont faits. Les points encore ouverts sont listés au §6 de
   `docs/protocole-can-dl-wnt.md`. Continuer par le niveau 1 (§6), en vérifiant par corrélation
   (§5.5) les champs marqués « B » qu'il utilise.
3. Les niveaux 1, 2 et 3 (§6 à §8) se font dans cet ordre : chacun s'appuie sur le précédent.

---

## 1. Objectif et contraintes

### 1.1 Les trois niveaux

| Niveau | Contenu | Le Pi5 émet-il sur le bus CAN ? | Risque |
|---|---|---|---|
| 1 | Décodage complet des trames que les cartes envoient en continu : alarmes, équilibrage, état des MOS. Publication vers Victron et le tableau de bord. | Non (écoute seule, comme aujourd'hui) | Aucun sur le bus |
| 2 | Lecture des paramètres des BMS à la demande : seuils, capacités, calibration, horloge. Affichage dans la page Réglages. | Oui : des requêtes de lecture, comme celles de l'écran Daly | Faible, mais le Pi5 n'est plus en écoute seule |
| 3 | Écritures : calibration du SOC, MOS, seuils, horloge. | Oui : des commandes d'écriture | Réel : verrouillé, manuel, jamais automatique |

La « version light » de BMSTool est une **extension de `daly-bms-server`** : module
`bms_can.rs`, API `/api/v1/bms/...` et pages existantes. Ce n'est pas une application séparée.
Les alarmes arrivent ainsi dans Victron et le tableau de bord sans nouveau service.

### 1.2 Contraintes fixes (posées par l'utilisateur)

- Rien ne change dans ce qui est envoyé à Victron, à l'exception des alarmes, qui sont
  aujourd'hui à 0 (choix de leur sévérité : §6.3). Pas de DVCC.
- Pas de liaison CAN directe entre les BMS et Victron. Le port CAN propre de chaque BMS n'est
  pas utilisé.
- L'écran tactile Daly et les cartes parallèles doivent continuer à fonctionner exactement comme
  aujourd'hui.
- Aucune écriture automatique, jamais. Toute écriture est déclenchée à la main, BMS par BMS.
- Le bus RS485 du Pi5 reste réservé aux ET112, à l'ATS et au capteur d'irradiance PRALRAN.

---

## 2. Installation actuelle

### 2.1 Matériel

- **BMS** : 3 × Daly R24TS (matériel JHB-R24TS-V2.2, firmware `70_251124_01T4`).
  - Les trois ont le **board number 1**. C'est obligatoire : une carte parallèle n'interroge son
    BMS qu'à cette adresse. Ne jamais le changer.
- **Cartes** : chaque BMS est relié par UART à une carte parallèle DL-WNT (firmware carte
  `03_WNTK`).
  - Les cartes sont chaînées par câble CAN et numérotées par leurs DIP 1, 2 et 3.
  - L'écran tactile Daly est branché sur le port LCD d'une des cartes.

| Pack (DIP de la carte) | BMS | `[[bms]] address` | Instance Victron |
|---|---|---|---|
| 1 | BMS-360 | 0x01 | 151 |
| 2 | BMS-320 | 0x02 | 152 |
| 3 | BMS-620 (628 Ah nominal selon le BMS) | 0x03 | 153 |

- **Pi5** : Compute Module 5, Debian trixie, noyau 6.18, adresse 192.168.1.141.
- **Dongle USB-CAN** : DSD TECH SH-C31G (candleLight, pilote `gs_usb`, USB `1d50:606f`).
  - Interrupteur BOOT sur OFF : sur ON, le dongle démarre en mode DFU (`0483:df11`).
  - Interrupteur R120 sur ON : il termine le bus.
  - Branché sur la prise RJ45 CAN libre d'une carte d'extrémité : broche 5 → CAN-H,
    broche 4 → CAN-L, broche 3 → CAN-GND. CAN-5V n'est pas connecté.
  - Interface `can0`, 500 kbit/s, écoute seule (`listen-only on`), configurée par
    `contrib/can0-listen.service` à chaque branchement.
  - Avec ce dongle, `gs_usb` refuse les options `restart-ms` et `berr-reporting`. Il n'y a donc
    pas de redémarrage automatique après un bus-off (point important pour le niveau 2).
- **Bus RS485** (adaptateur FTDI, port `by-id`) : ET112, ATS et PRALRAN uniquement. Les BMS n'y
  sont plus raccordés.
- **HAT** Waveshare RS485 CAN HAT (B) monté sur le Pi5, non configuré, hors périmètre (§9).
- **PC Windows** : BMSTool dans `C:\Users\thier\Desktop\BMSTool`. La version affichée est
  V1.14.61.2. Le logiciel se connecte aux BMS en Bluetooth.

### 2.2 Logiciel en production

- `daly-bms-server` @ `dd6903e`, section `[bms_can]` de `/etc/daly-bms/config.toml` :

  ```toml
  [bms_can]
  enabled             = true
  interface           = "can0"
  publish_interval_ms = 2000
  stale_after_ms      = 10000
  ```

- Quand `[bms_can]` est actif, le polling RS485 des BMS est désactivé. La liste
  `[serial] addresses` est alors ignorée.
- **Valeurs publiées** :
  - tension, courant, SOC, capacité restante, cycles ;
  - tensions des 16 cellules et 2 températures, avec min/max et leur position ;
  - MOS charge/décharge, tirés du message 0x06 (interprétation provisoire).
- **Valeurs non décodées** : les alarmes et l'équilibrage sont publiés à 0, la liste des
  cellules en équilibrage est vide, les versions de firmware sont vides.
- **Côté Victron** : les valeurs se lisent sur le GX (portail `d81d13b31a8b`, 192.168.1.120),
  sous les topics MQTT `N/d81d13b31a8b/battery/151|152|153/...`.

### 2.3 Protocole CAN déjà connu

Le bus fonctionne à 500 kbit/s, avec des identifiants étendus sur 29 bits. Il passe environ
100 trames par seconde.

Format observé d'un identifiant : `[type][message][destination][source]`. Le maître du bus a
l'adresse 0x80.

#### Trames envoyées en continu par chaque pack (`0x04 MM 80 PP`)

Ce sont les trames du pack `PP` (= DIP de sa carte) vers le maître 0x80. Le pack 1 en envoie
toutes les ~0,35 s environ ; les packs 2 et 3 toutes les 0,3 à 5 s.

| MM | Contenu | Statut |
|---|---|---|
| 0x00 | Cellules : octet 0 = numéro de trame (1 à 6), puis 3 × u16 BE en mV. La trame 6 contient des emplacements en trop : tronquer au nombre de cellules. | Implémenté, vérifié |
| 0x01 | Températures : octet 0 = numéro de trame, puis 7 × (°C + 40) | Implémenté, vérifié |
| 0x02 | Tension u16 BE × 0,1 V (octets 0–1) ; courant (u16 BE − 30000) × 0,1 A (octets 2–3) ; SOC × 0,1 % (octets 4–5). Octets 6–7 inconnus. | Implémenté, vérifié |
| 0x04 | Cellule max (mV u16, n°), cellule min (mV u16, n°) | Implémenté, vérifié |
| 0x05 | Température max (+40, n°), température min (+40, n°) | Implémenté, vérifié |
| 0x06 | `01 01` = MOS charge / décharge | Provisoire |
| 0x07 | Octet 0 = 2 : état de décharge ? | Non décodé |
| 0x08 | Nombre de cellules, nombre de sondes, capacité restante en mAh (u32 BE), cycles (u16 BE) | Implémenté, vérifié |
| 0x0C | Horloge du BMS | Non utilisé |
| 0x0E | Deux trames ; trame 1 octet 3 = 1 pour les packs 1 et 2. Alarmes ? | Non décodé |
| 0x03, 0x09, 0x0A, 0x0B, 0x0D | — | Non décodés |

#### Trame diffusée par le maître (`0x0400FF80`)

Exemple : `02 29 00 20 9c 16 01 20`. L'octet 0 est passé de 2 à 3 quand le troisième pack a été
ajouté : c'est probablement le nombre de packs en ligne (hypothèse). Le reste est inconnu.

#### Paramètres lus par l'écran (`0x16 RR` et `0x17 RR`)

Ces échanges n'ont lieu que lorsque quelqu'un navigue dans les pages de l'écran Daly.

- Requête du maître au pack PP : `0x16 RR PP 80`, avec 8 octets à zéro.
- Réponse du pack au maître : `0x16 RR 80 PP`.
- Les numéros de paramètre `RR` observés sont impairs.
- Les messages `0x17 RR` suivent le même schéma.

| ID | Contenu | Pack 1 | Pack 2 | Pack 3 | Statut |
|---|---|---|---|---|---|
| 0x1601 | Board number | 1 | 1 | 1 | Conforme |
| 0x1603 | Nombre de cellules (u16 BE) | 16 | 16 | 16 | Conforme |
| 0x1605 | Nombre de sondes (u16 BE) | 2 | 2 | 2 | Conforme à la capture BMSTool |
| 0x1607 | Capacité nominale, mAh (u32 BE, octets 0–3) | 360000 | 320000 | 628000 | Conforme |
| 0x1609 | Capacité réelle, mAh | 360000 | 320000 | 628000 | Conforme |
| 0x160B / 0x160D | Cumuls de charge / décharge en mAh ? | — | — | — | Hypothèse : pour le pack 2, l'ordre de grandeur colle avec 51 cycles × 320 Ah |
| 0x160F | Seuil de mise en marche du chauffage, °C + 40 | 0 °C | 0 °C | 0 °C | Conforme à la capture BMSTool du pack 2 |
| 0x1611 | Seuil d'arrêt du chauffage, °C + 40 | 5 °C | 5 °C | 0 °C | Conforme à la capture BMSTool du pack 2 |
| 0x161B | Horloge : année, mois, jour, heure, minute, seconde | — | — | — | Conforme à l'heure de la capture |
| 0x171D | Calibration SOC : tension 0 % (mV), délai (ms), tension 100 % (mV), délai (ms), 4 × u16 BE | 2700 / 3000 / 3445 / 3000 | 2900 / 3000 / 3500 / 3000 | 2700 / 3000 / 3445 / 3000 | Pack 2 identique à la capture BMSTool du 04/03/2026 |

D'autres paramètres ont été vus mais ne sont pas décodés : 0x1613 à 0x162B, 0x1705, 0x1707. Les
paramètres apparaissent dans le même ordre que le bloc de registres 0x80 de BMSTool (§2.4).

Trois points restent à éclaircir :

- **0x16BE** : requête du maître au pack 2 avec les données `ff 02 xx` (xx = 11, 21, 22, 23, 31,
  32). Son rôle est inconnu ; ce pourrait être une écriture. À éclaircir avant le niveau 2.
- **Identité du maître 0x80** : il interroge les board numbers des packs 2 à 16, mais le pack 1
  répond sans qu'aucune requête n'apparaisse sur le bus. Hypothèse : le maître est la carte DIP 1,
  qui interroge son propre BMS en interne. À confirmer, car cela fixe l'adresse que le Pi5
  pourra utiliser (§7.1).
- **Octets 4–7** : ils sont parfois non nuls dans les réponses (`8b 81 02 08`, `13 89 02 08`).
  Leur sens est inconnu.

### 2.4 BMSTool : ce que contient le logiciel

Ces points ont été vérifiés le 02/12/2026, sans exécuter le logiciel.

- **Technologie** : `BMSTool.exe` est une application .NET Framework 4.7.2 (namespace
  `PCMaster`).
  - SHA-256 : `0FA7BBA0EF3393BEEE80246EBADA35540236F084D6B6AA28FA01850C9369E2AB`.
  - Elle est livrée avec `BMSTool.pdb` : la décompilation par ILSpy restitue les noms d'origine.
- **Adaptateurs CAN gérés** : `ControlCAN.dll` (famille ZLG VCI : USBCAN, CANalyst-II…) et
  PEAK PCAN-Basic. Le dongle SH-C31G n'est ni l'un ni l'autre : BMSTool ne peut pas l'utiliser.
- **Table de registres** : `PCMaster.Common.ModbusRegisterMap`, 455 entrées.
  - Bloc temps réel 0x00–0x7F : cellules et températures, tension, courant, SOC, alarmes
    (`MODBUS_ERROR_01..04`, `MODBUS_NEW_ERROR1_2..13_14`), équilibrage (`BAL_ST`, `BAL_CUR`,
    `BAL_POS_1To16`…), MOS (`CHG_MOS`, `DISCHG_MOS`, `PRE_MOS`, `HEAT_MOS`, `FAN_MOS`).
  - Blocs de paramètres 0x80 à 0x385 : seuils de niveaux 1, 2 et 3, calibration du SOC, table
    OCV (SOC0 à SOC100), configuration.
- **Fonctions CAN** : leurs noms reprennent les identifiants vus sur le bus.
  - Réception : `CAN_ClickEventMsg0x1661`, `0x1663`, `0x1700`, `0x1707`, `0x1709` … `0x171B`,
    `0x1801` … `0x185D`.
  - Émission : `Send0x170ACanFrm`, `Send0x181ACanFrm` … `Send0x1852CanFrm`,
    `SendCanData_SocCalibSignal`, `SendCanData_ProcSignal`, `SendCanData_SpecialProtectParam`.
  - Gestion des cartes et des trames : `CanParallelBoardID`, `ParallelProcessData`,
    `CanMsgParsing`, `RecvCanMsgProc`, `GetCanID`, `mapCanId`.
- **Liaisons série** : `SerialPort_ParseDalyProtocol` (protocole A5) et
  `SerialPort_ParseModbusRtu`.
- **Libellés d'alarme** : `lbl_ErrorCodeByte1..16`, `lbl_ErrorCodeBit1..16`,
  `SpecialAlarmArrayText`, `strAlarmShowName`.
- **Pages de l'interface** : `FrmParallel`, `FrmParameter`, `FrmProduct` (Manufacturing),
  `FrmEngineering` (commandes MOS, équilibrage, reset, calibration du courant), `FrmBalance`.

### 2.5 Outils prêts

- **Enregistreur CAN sur le Pi5** : `/mnt/nvme/can-sessions/cansession.sh start [heures]` (4 h
  par défaut), `stop` (affiche le résumé), `status`.
  - Sortie : `session-AAAAMMJJ-HHMMSS.log` (une ligne par trame : `heure ISO à la ms`, `ID`,
    `[dlc]`, données) et `.summary`.
  - L'enregistreur est passif et tourne en parallèle de `daly-bms-server`.
- **Captures existantes sur le Pi5** :
  - `/mnt/nvme/can-parallele-2026-12-01-1749.log` (2 packs) ;
  - `/mnt/nvme/can-parallele-3packs-1827.log` (3 packs).

  Format : `t(s) E<id> [dlc] données`. Elles contiennent les échanges 0x16/0x17 du §2.3.
- **PC** : SDK .NET 10.0.401 installé ; `ilspycmd` pas encore installé.
- **Accès au Pi5** : `plink -batch -ssh pi5compute@192.168.1.141 -pw <mot de passe>`.
  - Le mot de passe est fourni par l'utilisateur et n'est jamais écrit dans le dépôt.
  - Pour éviter les problèmes de guillemets, écrire les scripts en local, retirer les CR
    (`sed -i 's/\r$//'`), puis les envoyer avec `pscp`.

---

## 3. Règles de travail

Ces règles s'ajoutent à celles de `CLAUDE.md`.

- Réponses en français.
- Avant chaque test, énoncer le résultat attendu et ce que chaque issue prouverait.
- Chercher la cause dans le code, pas dans l'environnement. Ne jamais contredire un fait énoncé
  par l'utilisateur.
- Les outils qui accèdent à de l'USB ou du série sur le PC se lancent dans PowerShell, pas dans
  Git-Bash.
- Toute action physique demandée à l'utilisateur se donne broche par broche.
- **Le code décompilé de BMSTool ne va jamais dans le dépôt git**, ni ailleurs en ligne. Il reste
  dans `C:\Daly-RE\`, hors dépôt.
  - Ce qui entre dans le dépôt : notre propre description du protocole (§5.4) et notre propre
    code Rust.
  - Décompiler pour faire communiquer son propre matériel est admis (directive européenne
    2009/24/CE, art. 6) ; redistribuer le code de Daly ne l'est pas.
- **Configuration de production** : modifier uniquement les clés utiles dans
  `/etc/daly-bms/config.toml`, après une sauvegarde `sudo cp -p`.
  - Ne jamais lancer `deploy-pi5.sh --apply-config`.
  - Déployer avec `sudo bash scripts/deploy-pi5.sh`, après avoir poussé le code. Le script fait
    lui-même un `git pull` : lancer d'abord `git pull --ff-only` sur le Pi5 pour qu'il ne se
    modifie pas en cours d'exécution.
- **Accord explicite de l'utilisateur, présent sur place**, avant :
  - la première émission du Pi5 sur le bus CAN (niveau 2) ;
  - le premier essai de chaque nouveau type d'écriture (niveau 3).
- Mettre à jour la documentation de référence à la fin de chaque niveau (§10).

---

## 4. Étape 0 — désactiver les anciennes commandes RS485 des BMS

**Statut** : en service depuis `e2abf54` (fonction `reject_if_bms_on_can` dans
`crates/daly-bms-server/src/api/bms.rs`, test `bms_commands_conflict_when_read_on_can`).
Vérifié sur le Pi5 : les 8 points d'API répondent 409, la page Réglages affiche le message pour
les 3 BMS, et `rs485-health` ne montre aucun délai dépassé ni erreur CRC.

### Problème

Les pages Réglages (`settings.html`) et Détail BMS (`bms_detail.html`) appellent encore les
anciens points d'API qui parlent aux BMS par le bus RS485. Depuis `dd6903e`, les BMS ne sont plus
sur ce bus, mais le port série reste ouvert pour les appareils Modbus (`state.set_port`). Ces
appels envoient donc des trames Daly A5 sur le bus Modbus, où aucun BMS ne répond.

Conséquences :

- **Ouvrir la page Réglages** lance automatiquement `GET /api/v1/bms/{id}/settings` pour chaque
  BMS, avec jusqu'à 3 tentatives de plusieurs commandes. Le polling des ET112, de l'ATS et du
  PRALRAN est perturbé pendant ce temps.
- **Calibrer le SOC** depuis la page Détail BMS (`POST /soc`) répond « ok » avec l'avertissement
  « Pas d'ACK », alors que rien n'a atteint le BMS : le code traite un délai dépassé comme un
  succès.

### Correction à faire

- Quand `[bms_can] enabled = true`, ces points d'API répondent `409 Conflict` avec un message
  explicite, par exemple : « BMS lus via le bus CAN — commande indisponible tant que le niveau
  2/3 n'est pas en service ». Ils n'envoient plus rien sur le bus RS485.
- Les pages affichent ce message.

Points d'API concernés :

- `GET /settings` ;
- `POST /soc` et `POST /reset` ;
- `POST /settings/cell-voltage-alarms`, `pack-voltage-alarms`, `current-alarms`,
  `delta-alarms`, `balancing`.

`POST /mos`, `/soc/full` et `/soc/empty` répondent déjà 501.

### Vérification

- Ouvrir la page Réglages : le message s'affiche.
- `/api/v1/monitor/rs485-health` ne montre aucun nouveau délai dépassé sur les appareils Modbus.

---

## 5. Phase de rétro-ingénierie : décompiler BMSTool et écrire la spécification

**Statut** : §5.1 à §5.4 faits. `ilspycmd` 11.2 installé, copie conforme au SHA-256 dans
`C:\Daly-RE\input\`, décompilation dans `C:\Daly-RE\src` (seules 9 méthodes Bluetooth n'ont pas
été décompilées, hors périmètre). La prédiction du §5.3 est confirmée : BMSTool décode les
échanges `0x16`/`0x17` et aussi les trames temps réel `0x04 MM`. Les trois points ouverts du
§2.3 : `0x16BE` est une lecture (seuil de température de la carte) ; `0x80` est l'adresse hôte
du protocole, que BMSTool utilise aussi ; le sens des octets 4–7 reste ouvert.

### 5.1 Préparation (PowerShell, sur le PC)

1. Installer le décompilateur : `dotnet tool install -g ilspycmd`.
2. Copier le dossier BMSTool vers `C:\Daly-RE\input\`. Ne jamais modifier l'original.
   - Vérifier que le SHA-256 de `BMSTool.exe` correspond à celui du §2.4.
   - `BMSTool.pdb` doit être à côté de l'exe : c'est lui qui donne les noms d'origine.
3. Décompiler : `ilspycmd -p -o C:\Daly-RE\src C:\Daly-RE\input\BMSTool.exe`.
   - Rien n'est exécuté : la décompilation lit le fichier sans le lancer.
   - `ControlCAN.dll` est le pilote standard ZLG : il n'y a rien à décompiler dedans.

### 5.2 Ce qu'il faut extraire

1. **Format des identifiants CAN** : `GetCanID`, `mapCanId`, `CanParallelBoardID`.
   - Adresse source utilisée par le PC.
   - Rôle de l'adresse 0x80.
   - Schéma `type / message / destination / source`.
2. **Trames envoyées en continu** (`0x04 MM`) : sont-elles traitées dans `ParallelProcessData`,
   `CanMsgParsing` ou `RecvCanMsgProc` ? Si oui, relever le sens de chaque octet, en
   particulier pour MM 0x03, 0x06, 0x07, 0x09 à 0x0E.
3. **Alarmes** :
   - correspondance entre les octets et bits d'erreur et leurs libellés ;
   - niveaux (`eAlarmLevel` Lv1 à Lv5) ;
   - où les alarmes circulent sur le CAN (trame cyclique ou paramètre).
4. **Équilibrage et MOS** : état, courant, positions des cellules en équilibrage, état de
   chaque MOS.
5. **Paramètres** (`CAN_ClickEventMsg0x16xx/0x17xx/0x18xx`, `CheckModbusRead*`) :
   - correspondance entre le numéro `RR` et le registre ;
   - échelle, unité, signe, plage de valeurs.
6. **Écritures** :
   - fonctions `Send0x...CanFrm`, `SendCanData_SocCalibSignal`, `SendCanData_ProcSignal`,
     `SendCanData_SpecialProtectParam`, `ParaSet0x06` et `ParaSet0x10` ;
   - accusés de réception et codes d'erreur ;
   - mot de passe éventuel (`MODBUS_PARAMETER_PASSWARD1..3`) ;
   - délais.
7. **Chronologie d'un échange** : temps de réponse attendu, nouvelles tentatives, une ou
   plusieurs requêtes en cours à la fois.

### 5.3 Prédiction à vérifier

Le code décompilé contient le décodage des échanges 0x16xx/0x17xx, puisque les noms de
fonctions reprennent ces identifiants.

- **Si c'est confirmé**, le dictionnaire se transpose directement en Rust.
- **Sinon**, la table de registres donne quand même le sens des valeurs. La correspondance avec
  les trames se fait alors par corrélation (§5.5), ce qui est plus long.

Pour les trames envoyées en continu (`0x04 MM`), aucune fonction ne porte leur nom : la
décompilation dira si BMSTool les traite.

### 5.4 Livrable

Le document `docs/protocole-can-dl-wnt.md`, rédigé avec nos propres mots, contient :

- des tableaux par identifiant (octets, type, échelle, unité) ;
- la liste des alarmes ;
- la liste des paramètres ;
- les commandes d'écriture.

Chaque champ est marqué **« vérifié sur capture »** ou **« issu de BMSTool, non vérifié »**.
Ce document est la référence de l'implémentation. Il ne contient aucun extrait de code
décompilé.

### 5.5 Vérifier par corrélation

Une séance se déroule ainsi :

1. Je lance `cansession.sh start` sur le Pi5.
2. L'utilisateur ouvre BMSTool en Bluetooth sur le PC et parcourt les pages du BMS voulu
   (alarmes, Active Balancing, Parameter RW, Manufacturing).
3. L'utilisateur note l'heure de chaque action à la seconde et enregistre des captures d'écran
   dans `C:\Victron-captures\BMS`.
4. Je rapproche les valeurs affichées des octets enregistrés.

Les captures d'écran BMSTool du 04/03/2026 (`C:\Victron-captures\BMS\BMSTool-screenCopy.pdf`,
BMS-320) servent déjà de référence pour le pack 2.

---

## 6. Niveau 1 — décodage complet en écoute seule

**Statut** : en service depuis `94910cf` (02/12/2026, 11 h 10). Alarmes (0/1 vers Victron,
détail dans `AlarmDetails`), équilibrage, SOH et chauffage décodés. Vérifié : API conforme à
l'état des packs (température de charge basse niveau 1 sur les packs 1 et 2), alarmes du GX à 0
sur les 6 champs transmis (le pont Venus ne transmet pas `LowChargeTemperature`).
Équilibrage validé par corrélation le 02/12/2026 vers 13 h 20 (capture passive
`/mnt/nvme/can-sessions/session-20261202-111206.log`) : la cellule signalée en équilibrage sur
le pack 3 est la cellule 14, la plus haute (3,459 V). L'équilibrage est passif : état et
courant de `0x0A` restent à 0.

### 6.1 Contenu

- **Alarmes** : tous les bits connus, avec leur niveau.
- **Équilibrage** : état actif ou non, courant, cellules en cours d'équilibrage.
- **MOS** : charge, décharge, et précharge si disponible. Confirmer l'interprétation du
  message 0x06.
- **Autres trames** encore inconnues (0x03, 0x07, 0x09 à 0x0E), à décoder si elles sont utiles.

### 6.2 Implémentation

- Dans `crates/daly-bms-server/src/bms_can.rs`, compléter `CanDecoder` (état par pack) puis
  `snapshot()`, qui remplit :
  - `alarms` (structure `Alarms` de `daly-bms-core`) ;
  - `balancing` et `balances` ;
  - `io.allow_to_charge` et `io.allow_to_discharge`.
- Ajouter des tests unitaires à partir de trames réelles capturées, comme le test existant
  `decodes_captured_pack`.
- Aucune modification de configuration n'est nécessaire. Déploiement standard.

### 6.3 Décision à prendre avec l'utilisateur : sévérité des alarmes vers Victron

Aujourd'hui, la structure `Alarms` ne reçoit que 0 ou 1 (voir `parse_alarm_flags` à l'époque du
RS485). Victron distingue 0 (normal), 1 (avertissement) et 2 (alarme).

- **Par défaut** : garder 0/1, comme à l'époque du RS485. Rien ne change pour Victron.
- **Option** : envoyer 1 pour une alarme Daly de niveau 1 et 2 pour les niveaux 2 et 3. Cela
  change le comportement du GX : notifications, et éventuellement arrêt.

Ne pas passer à l'option sans l'accord de l'utilisateur.

### 6.4 Validation

- **Équilibrage** : il se produit naturellement en fin de charge. Sur la capture BMSTool du
  04/03, à SOC 100 %, l'équilibrage actif était à 802 mA sur la cellule 4. Comparer avec BMSTool
  en Bluetooth au même moment.
- **Alarmes** : une alarme réelle est peu probable en fonctionnement normal.
  - Valider d'abord par le décodage croisé (§5.5) et les tests unitaires.
  - Une alarme provoquée (par exemple relever temporairement le seuil « SOC bas niveau 1 »)
    demande une écriture : seulement après le niveau 3 et avec l'accord de l'utilisateur.
- **Victron** : les topics `N/d81d13b31a8b/battery/15x/Alarms/...` reflètent les valeurs
  décodées.

---

## 7. Niveau 2 — lecture des paramètres à la demande

**Statut** : premier essai d'émission fait le 02/12/2026 à 11 h 23, utilisateur devant l'écran,
avec l'accord de l'utilisateur (script `/mnt/nvme/can-sessions/can-tx-test.sh`, journal
`tx-test-20261202-112258.log`). 3 lectures `0x1601`, 0 erreur, état `ERROR-ACTIVE`, retour
automatique en écoute seule ; l'utilisateur n'a rien observé d'anormal sur l'écran. Résultats :
les cartes ne répondent qu'à la source `0x80` (une
requête de source `0x81` est restée sans réponse) ; les packs 1 et 2 ont répondu en 4 à 7 ms ;
aucun effet sur les trames temps réel. **Le Pi5 émettra donc avec la source `0x80`**, comme
BMSTool et l'écran. Le §7.1 ci-dessous est ainsi tranché pour l'adresse.

**En service depuis le 02/12/2026 à 11 h 53** (code `b131678`, mise en service supervisée,
utilisateur devant l'écran, script `can-l2-golive.sh`, journal
`/mnt/nvme/can-sessions/l2-golive-20261202-115111.log`). `transmit = true` dans
`/etc/daly-bms/config.toml` (sauvegarde `config.toml.bak-l2-20261202-115111`),
`CAN0_LISTEN_ONLY=off` dans `/etc/daly-bms/can0.env`. Les 3 packs ont répondu aux 120 lectures
chacun (0 sans réponse, 3,3 s par pack, 0 erreur sur le bus) ; l'utilisateur n'a rien observé
d'anormal sur l'écran. Valeurs conformes aux valeurs
connues (capacités 360/320/628 Ah, calibration SOC du pack 2 = 2900/3000/3500/3000, seuil de
charge basse niveau 1 = 10/10/−10 °C). Le Pi5 n'émet que lorsqu'on ouvre la page Réglages.
Constat pour le niveau 3 : les horloges des BMS avancent de 53 min (packs 1 et 2) et 22 min
(pack 3) à 11 h 53.

### 7.1 Ce que la rétro-ingénierie doit fournir d'abord

- Le format exact des requêtes.
- **L'adresse source que le Pi5 doit utiliser.** Ce ne sera pas 0x80 si 0x80 est la carte
  maître : il ne faut ni se faire passer pour elle, ni détourner les réponses destinées à
  l'écran.
- La liste des paramètres `RR`, avec leur sens et leur échelle.
- Les délais.
- Le rôle de 0x16BE.

### 7.2 Passage du dongle en émission

- Modifier `contrib/can0-listen.service`, ou créer une variante, pour configurer `can0` sans
  `listen-only`, toujours à 500 kbit/s. Prévoir la configuration en écoute seule pour le retour
  arrière.
- **Bus-off** : le dongle ne gère pas `restart-ms`. Il faut donc surveiller l'état (`ip -details
  link show can0`) et faire `down` puis `up` en cas de bus-off. Journaliser chaque occurrence.
- Ajouter une clé de configuration, par exemple `[bms_can] transmit = false`, désactivée par
  défaut.

### 7.3 Implémentation

- `CanSocket::write_frame()` dans le module `linux` de `bms_can.rs`.
- Un gestionnaire de requêtes :
  - une seule requête en cours par pack ;
  - un délai d'expiration ;
  - un débit limité, du même ordre que celui de l'écran ;
  - les réponses rapprochées des requêtes par identifiant.
- **À la demande uniquement** : `GET /api/v1/bms/{id}/settings` passe par le CAN (fin du
  « 409 » de l'étape 0 pour ce point d'API). Pas d'interrogation périodique, sauf décision
  contraire.
- La page Réglages affiche les paramètres lus sur le CAN, en lecture seule.

### 7.4 Première émission (accord explicite, utilisateur présent)

- **Prédiction** :
  - l'écran Daly continue d'afficher normalement ;
  - les cartes continuent de publier ;
  - aucune trame d'erreur ;
  - les réponses arrivent au Pi5.
- **Mesures** :
  - `ip -details -statistics link show can0` (erreurs d'émission, bus-off) ;
  - une séance `cansession.sh` pendant le test ;
  - l'utilisateur observe l'écran.
- **Retour arrière** : `transmit = false`, puis redémarrage du service : le Pi5 revient en écoute
  seule.

### 7.5 Validation

Pour chaque pack, comparer les paramètres lus avec les pages Parameter RW et Manufacturing de
BMSTool en Bluetooth. Exemple déjà connu : 0x171D du pack 2 = 2900 / 3000 / 3500 / 3000, comme
sur la capture du 04/03.

---

## 8. Niveau 3 — écritures

### 8.1 Commandes envisagées

La liste est à confirmer par la rétro-ingénierie :

- calibration du SOC ;
- MOS de charge et de décharge (marche/arrêt) ;
- seuils d'alarme ;
- paramètres d'équilibrage ;
- réglage de l'horloge.

### 8.2 Jamais exposé

Ces commandes ne seront jamais exposées, quelle que soit la demande d'implémentation :

- mise à jour de firmware ;
- « Restore default » ;
- **board number** : le changer couperait le BMS de sa carte ;
- nombre de cellules, nombre de sondes, type de batterie ;
- calibration du courant, résistance de mesure, paramètres de court-circuit ;
- changement de mot de passe, réglages Bluetooth et 4G.

Le reset du BMS est à décider avec l'utilisateur.

### 8.3 Garde-fous

- `[bms_can] write_enabled = false` par défaut.
- Mot de passe et confirmation explicite à chaque écriture, un seul pack par requête.
- Liste blanche de paramètres, avec contrôle de plage d'après BMSTool.
- **Relecture après écriture** par le niveau 2 : on compare la valeur relue avec la valeur
  demandée, et l'écart est signalé.
- Chaque écriture est journalisée : pack, paramètre, ancienne valeur, nouvelle valeur, heure.
- **Aucun déclenchement automatique.** Ni l'energy-manager ni aucune règle n'écrit dans un BMS.

### 8.4 Premiers essais

- Commencer par un paramètre sans effet sur la sécurité, par exemple l'horloge, sur un seul
  pack.
- Puis la calibration du SOC.
- Chaque nouveau type de commande : accord explicite de l'utilisateur, présent sur place.
- **Vérification par relecture sur le bus CAN uniquement** (décision de l'utilisateur du
  02/12/2026) : BMSTool n'est pas connecté et ne le sera pas, et l'écran Daly n'affiche pas
  l'heure du BMS. La carte DL-WNT répond aux lectures depuis un cache qu'elle rafraîchit auprès
  du BMS : la relecture doit être répétée pendant plusieurs secondes, pas faite aussitôt.

**Premier essai (horloge), 02/12/2026 à 12 h 50** : pack 2 mis à l'heure du Pi5. L'accusé
(`0x161A`, octet 0 = 1) arrive en 4 ms ; la relecture faite 25 ms après renvoyait encore
l'ancienne heure (cache de la carte) et la session s'est arrêtée là, comme prévu pour un
résultat non vérifié. Une relecture 30 s plus tard donnait l'heure du Pi5 à 1 s près :
l'écriture était bien appliquée. Correction : relecture chaque seconde pendant 20 s au plus.
Constat : l'horloge du pack 2 avançait d'environ 1,5 min en 48 min avant la mise à l'heure.

**Packs 1 et 3, 13 h 15** (code `6dbdaa7`) : mis à l'heure et vérifiés par relecture (pack 1 :
+56 min → −2 s ; pack 3 : +22 min → −1 s), 0 erreur sur le bus. `write_enabled` n'est activé
que le temps d'une session (`/mnt/nvme/can-sessions/can-l3-clock.sh HH:MM "packs"`), puis la
configuration d'origine est restaurée.

**Incident du 02/12/2026, 16 h 20 – 16 h 58 — écritures désactivées.** Page « Paramétrages
BMS » (`docs/PLAN-parametrages-bms.md`) : première réécriture de validation, sur le pack 2, du
seuil « surtension cellule niveau 1 » à sa valeur actuelle (`0x1680`, `ff 02 11 0d de`).
Accusé 1, relecture conforme, puis la **carte parallèle 2 est entrée en boucle** : environ 357
trames/s `0x16800280` et 200/s `0x16808002`, données `01 00 11 0d de`, pendant 37 minutes.
Effets : trames temps réel des packs 2 et 3 presque absentes, BMS 2 et 3 non publiés vers
Victron, carte 3 envoyant des trames vides (0 V, SOC 0 %), écran indiquant la carte 1 en
défaut puis « CMOS off » pour le BMS-620, et des milliers d'écritures de la même valeur dans
le BMS-320. Le Pi5 repassé en écoute seule (16 h 22) n'a pas arrêté la boucle, ni l'écran
débranché, ni la remise à zéro de la carte 1 ; la **remise à zéro de la carte 2** (câble
carte ↔ BMS débranché 10 s) l'a arrêtée à 16 h 57 min 51 s. Retour à la normale vérifié
(3 packs, MOS ON, GX). Corrections : trames d'état vides ignorées, détection des rafales
(journal « rafale anormale »). **Écritures désactivées** (`write_enabled = false`) jusqu'à
comprendre comment une carte DL-WNT attend une écriture ; lectures réactivées. Prochaine
étape : observer sur le bus une écriture faite depuis l'écran tactile.

### 8.5 Raccordement aux pages existantes

Les points d'API `POST /soc` et `POST /settings/*` passent par le CAN (fin du « 409 » de l'étape
0). `POST /mos` n'est implémenté que si l'utilisateur le demande.

---

## 9. Hors périmètre

- **HAT Waveshare RS485 CAN HAT (B)**, monté sur le Pi5. Selon la documentation du fabricant :
  - CAN par MCP2515 sur SPI0 CE0, interruption GPIO 25 ;
  - 2 × RS485 isolés par SC16IS752 sur SPI1, interruption GPIO 24.

  Les overlays et la fréquence du quartz sont à vérifier le jour où on l'utilise. Il pourrait
  remplacer le dongle USB (CAN isolé) et l'adaptateur FTDI. Ce sera un projet séparé.
  Documentation : `C:\Victron-captures\BMS\Spotpear HAT RS485 CAN Isolato per Raspberry Pi.pdf`.
- **Liaison CAN directe entre les BMS et Victron** : non souhaitée.

---

## 10. Documentation à tenir à jour à la fin de chaque niveau

- `docs/protocole-can-dl-wnt.md` : le protocole (créé en phase de rétro-ingénierie).
- `docs/integration-materiel.md` §1.1 : câblage, écoute seule ou émission.
- `docs/app-daly-bms-server.md` : clés `[bms_can]`, points d'API.
- `CLAUDE.md` : inventaire (BMS sur CAN, service `can0`).
- `Config.toml` du dépôt : nouvelles clés documentées, désactivées par défaut.

## 11. Références

| Élément | Emplacement |
|---|---|
| Module CAN | `crates/daly-bms-server/src/bms_can.rs` |
| Configuration `[bms_can]` | `crates/daly-bms-server/src/config.rs`, `Config.toml` |
| Anciennes commandes RS485 des BMS | `crates/daly-bms-server/src/api/bms.rs`, `daly-bms-core/src/write.rs` |
| Pages concernées | `templates/settings.html`, `templates/bms_detail.html` |
| Structure des alarmes | `daly-bms-core/src/types.rs` (`Alarms`), `commands.rs` (`parse_alarm_flags`) |
| Service `can0` | `contrib/can0-listen.service`, section 5.ter de `scripts/deploy-pi5.sh` |
| Enregistreur CAN | Pi5 : `/mnt/nvme/can-sessions/` |
| Captures | Pi5 : `/mnt/nvme/can-parallele-*.log` |
| BMSTool (original) | `C:\Users\thier\Desktop\BMSTool` |
| Copie et décompilation | `C:\Daly-RE\` (hors dépôt) |
| Captures d'écran BMSTool, photos, documentation du HAT | `C:\Victron-captures\BMS` |
| Protocole UART Daly V1.21 | `docs/Daly-UART_485-Communications-Protocol-V1.21-1.pdf` |
