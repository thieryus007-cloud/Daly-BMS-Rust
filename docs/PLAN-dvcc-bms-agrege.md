# Plan — DVCC piloté par un BMS agrégé (3 packs Daly)

Statut : **étape S0 (calcul en ombre, sans effet)**. DVCC reste désactivé sur le GX.

## 1. Exigences de l'utilisateur

1. **Ajout ou retrait d'un pack** (évolution ou maintenance) : la charge ne doit jamais
   être désactivée.
2. **Panne du Pi5** : le système doit continuer de fonctionner. Les BMS restent le dernier
   maillon : chacun peut déconnecter son pack s'il détecte un problème.
3. DVCC n'est mis en place que si toutes les précautions sont prises.

## 2. Comportement de Venus OS v3.86

Tiré du code du GX (`/opt/victronenergy/dbus-systemcalc-py`, copie lue le 04/12/2026).

| Point | Code | Conséquence |
|---|---|---|
| Ce qui est un BMS | `batteryservice.py` `is_bms` : tout service `battery` qui publie `/Info/MaxChargeVoltage` | Les 3 services `mqtt_1..3` n'en publient pas : aucun BMS aujourd'hui. |
| Sélection automatique | `batteryservice.py` `_set_bms` : la plus petite `DeviceInstance` parmi les BMS ; alarme `MultipleBatteries` s'il y en a plus d'un | Il faut **un seul** service BMS et le choisir explicitement (`BmsInstance`). |
| BMS perdu | `dvcc.py` l. 1244-1252 : si un chargeur a `/Settings/BmsPresent = 1` et qu'aucun BMS n'est présent, Venus cesse d'écrire aux MPPT | Les MPPT passent en **erreur #67 « BMS connection lost » et arrêtent de charger**. C'est le risque « panne du Pi5 → plus de charge » : à exclure. |
| DVCC désactivé | `dvcc.py` l. 1593-1621 (`_legacy_update_solarchargers`) : dès qu'un service `battery` publie `/Info/MaxChargeCurrent`, les MPPT passent en mode BMS (bit 3), courant max 1 000 A | Publier `/Info/*` a un effet **même DVCC désactivé** : les MPPT mémorisent `BmsPresent = 1`. Ne rien publier avant la décision. |
| DVCC sans BMS ni ESS | `dvcc.py` l. 476-488 et 1525-1533 | La consigne de tension de l'**Inverter RS** est imposée aux 6 MPPT, à la place de leur propre tension d'absorption (compensée en température). |
| Courant max utilisateur | `dvcc.py` l. 1284-1290 | `/Settings/SystemSetup/MaxChargeCurrent` (90 A) devient actif et se répartit entre MPPT, RS et Multi. |

État relevé le 04/12/2026 vers 13 h 30 :

- **DVCC** : `Bol = 0` (désactivé). `BmsInstance = -1` (automatique), aucun BMS disponible.
- **Réglages inactifs tant que DVCC est désactivé** : `MaxChargeCurrent = 90`,
  `SharedVoltageSense = 1`, `SharedTemperatureSense = 1`.
- **Moniteur de batterie** : SmartShunt `battery/274`, sans sonde de température.
- **Chargeurs** : les 6 MPPT (`ttyUSB0-5`) et l'Inverter RS sont à `BmsPresent = 0` et
  `NetworkMode = 0`.
- **Multi** (`vebus.ttyS4`) : sans assistant ESS, `/Dc/0/MaxChargeCurrent = 40 A`.

## 3. Architecture proposée

### 3.1 Un seul BMS virtuel, publié par le GX lui-même

`dbus-mqtt-venus`, qui tourne **sur le GX**, publie un service supplémentaire
`com.victronenergy.battery.mqtt_bms` (instance 150). C'est le seul service qui expose
`/Info/MaxChargeVoltage`, `/Info/MaxChargeCurrent`, `/Info/MaxDischargeCurrent` et
`/Info/BatteryLowVoltage`. Les services `mqtt_1..3` restent sans `/Info/*`.
`BmsInstance` est réglé explicitement sur 150.

Ce service est calculé côté GX à partir des messages par pack déjà reçus
(`santuario/bms/N/venus`).

### 3.2 Agrégation : un pack absent ne bloque jamais la charge

Un pack compte s'il remplit les trois conditions :

- son message a moins de N secondes (proposition : 30 s) ;
- il est `Connected = 1` ;
- son BMS autorise la charge (`AllowToCharge = 1`, MOSFET de charge fermé).

| Limite | Calcul | Remarque |
|---|---|---|
| CCL (charge) | Somme des CCL des packs qui comptent | |
| CCL d'un pack | Nominal, à décider (§ 5), réduit à froid | Daly `chg_ut` : alarme sous 10 °C, coupure sous 0 °C |
| DCL (décharge) | Somme des DCL des packs qui comptent | Daly `dsg_oc.l1 = 100 A` par pack |
| CVL (tension) | Valeur fixe | À décider, § 5 |

- **Pack retiré ou muet** : il sort de la somme et la CCL baisse. La charge continue avec
  les packs restants.
- **Pack ajouté** : il entre dans la somme dès son premier message.
- **CCL à 0** : uniquement si **tous** les packs présents refusent la charge (froid,
  protection). C'est le comportement voulu : sinon les BMS couperaient eux-mêmes.

### 3.3 Panne du Pi5 : repli, jamais de « BMS perdu »

Si **aucun** message pack frais n'arrive pendant N secondes (Pi5, `daly-bms` ou MQTT en
panne), le service `mqtt_bms` **reste présent** sur D-Bus et passe en **limites de
repli**. Venus ne voit donc jamais de BMS perdu : pas d'erreur #67.

Les limites de repli sont celles d'aujourd'hui, donc jamais pires que l'existant :

- CVL = la tension d'absorption actuelle des MPPT ;
- CCL = 90 A, le réglage utilisateur actuel ;
- DCL élevée.

Les BMS gardent leurs propres coupures, comme aujourd'hui. Une alarme visible signale le
repli (proposition : `/Alarms/InternalFailure = 1` sur `mqtt_bms`).

### 3.4 Risque résiduel et retour arrière

**Risque résiduel : arrêt de `dbus-mqtt-venus` sur le GX lui-même.** Si ce processus
s'arrête, `mqtt_bms` disparaît. daemontools le relance en quelques secondes. Le délai
avant l'erreur #67 côté MPPT reste à mesurer (étape S2).

**Retour arrière, en une commande** :

1. `Bol = 0` ;
2. `BmsInstance = -1` ;
3. arrêt de la publication de `/Info/*` (drapeau de configuration) ;
4. `/Settings/BmsPresent = 0` sur les 6 MPPT et l'Inverter RS ;
5. vérifier `NetworkMode = 0` sur ces mêmes chargeurs.

## 4. Étapes

Chaque étape a une prédiction écrite et un critère d'arrêt.

| Étape | Contenu | Effet sur la charge |
|---|---|---|
| S0 | Calcul de l'agrégat dans `dbus-mqtt-venus`, publié **hors `/Info`** (journal + chemins de diagnostic). Drapeau `dvcc_bms.publish_info = false`. Observation 24 à 48 h. | Aucun |
| S1 | Avec l'utilisateur, sur une plage sans soleil fort : `publish_info = true`, `BmsInstance = 150`, `Bol = 1`. Relevés : `/Link/*` des MPPT, BOL du Multi, Inverter RS. | Limites DVCC actives |
| S2 | Tests, toujours avec l'utilisateur : (a) pack 3 muet 2 min (arrêt de sa lecture) → CCL réduite, charge maintenue ; (b) `daly-bms` arrêté 3 min → repli, pas de #67 ; (c) `svc -d dbus-mqtt-venus` pendant 10 s → délai avant #67 mesuré. | Contrôlé |
| S3 | Exploitation, puis bilan à une semaine. | — |

## 5. Valeurs retenues (accord de l'utilisateur le 04/12/2026)

Réglages `[venus.dvcc_bms]` de `dbus-mqtt-venus` ; les valeurs par défaut du code sont
celles-ci (`crates/dbus-mqtt-venus/src/dvcc_bms.rs`).

| Limite | Valeur |
|---|---|
| CVL | 55,2 V (16 × 3,45 V, calibrage SOC 100 % des BMS) |
| CCL nominale d'un pack | 0,3 C plafonné à 140 A : 108 A (360 Ah), 96 A (320 Ah), 140 A (620 Ah) |
| Froid (cellule la plus froide) | 0 A sous 2 °C ; 0,1 C sous 10 °C |
| Chaud (cellule la plus chaude) | 0,1 C dès 45 °C ; 0 A dès 50 °C |
| Fin de charge (cellule la plus haute) | 0,05 C dès 3,50 V ; 0 A dès 3,55 V (alarme Daly `cell_ov.l1`) |
| Charge refusée par le BMS (`AllowToCharge = 0`) | 0 A pour ce pack |
| DCL | 100 A par pack frais, jamais 0 tant qu'un pack est frais |
| Repli (aucun pack frais depuis 30 s) | CVL 55,2 V, CCL 90 A, DCL 300 A |

Précisions :

- **Hystérésis** : 1 °C ou 0,05 V avant de quitter un état restrictif.
- **Pourquoi la limite de fin de charge** : entre le 03/11 et le 03/12/2026, l'alerte
  `cell_ovp` (cellule > 3,60 V) s'est déclenchée 22 fois sur le pack 1 ; la CVL seule ne
  l'empêche pas.
- **Pourquoi une DCL jamais nulle** : une DCL à 0 éteint les onduleurs (Multi, Inverter RS)
  sur un site hors réseau. La coupure de décharge reste confiée aux BMS.

**Étape S0 en place** : le calcul tourne sur le GX et écrit une ligne `DVCC BMS agrégé
(ombre, sans effet)` dans `/var/log/dbus-mqtt-venus/current` à chaque changement, et au
moins toutes les 10 min. Rien n'est publié sur D-Bus.

À traiter avant S1 :

1. **Service `mqtt_bms` et chemins `/Info/*`** : à coder, après l'observation de S0.
2. **`/Info/BatteryLowVoltage`** : vérifier ce que le Multi en fait avant de le publier. Le
   seuil Daly `pack_uv.l2` est à 48,0 V.
3. **Inverter RS** : sa consigne de tension ne doit pas l'emporter sur la CVL. À vérifier en
   S1 (`N2kDeviceInstance`, `/Link/ChargeVoltageSetpoint`).
