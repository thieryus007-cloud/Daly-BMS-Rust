# Plan — DVCC piloté par un BMS agrégé (3 packs Daly)

Statut : **terminé — DVCC en service depuis le 05/12/2026 17:15 UTC.** Le BMS agrégé
`battery.mqtt_bms` (instance 150) pilote les MPPT, l'Inverter RS et le Multi ;
`publish_info = true` sur le GX et dans `nanoPi/config-nanopi.toml`. Résultats et
suites en exploitation : § 6.4 et § 6.5.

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
| Tension avec un BMS | `dvcc.py` l. 1525-1537 | La CVL du BMS l'emporte : la consigne de l'Inverter RS ne sert que **sans** BMS. Seul son décalage solaire (`/Link/ChargeVoltageSolarOffset`) s'ajoute ; il est invalide sur ce RS, les MPPT reçoivent donc la CVL telle quelle. Le RS (VE.Can) la reçoit par `vecan0`. |
| `/Info/BatteryLowVoltage` | `dvcc.py` l. 1443 | Recopié tel quel dans `/BatteryOperationalLimits/BatteryLowVoltage` du Multi ; l'effet côté Multi n'est pas documenté. |
| Courant de charge du Multi | `dvcc.py` l. 1433-1439 | Avec un BMS, Venus relève `/Dc/0/MaxChargeCurrent` du Multi (40 A) au moins à la CCL, en RAM. Sans effet ici (pas d'entrée AC) ; le retour arrière le remet à 40 A. |
| Compensations | `dvcc.py` l. 1300-1314 | `HasDcSystem = 1` : le courant des charges DC s'ajoute à la limite ; le courant tiré par le Multi aussi. Celui de l'Inverter RS non : la batterie reçoit au plus la CCL moins ce que tire le RS. |
| Température partagée | `batterysense.py` l. 179-205 | `TemperatureService = default` : température du moniteur de batterie (SmartShunt, sans sonde), donc rien n'est partagé. |
| Choix du BMS | `batteryservice.py` l. 207-221 | `BmsInstance = 150` : seul ce service est retenu, même si un autre publiait `/Info/*`. Le moniteur de batterie reste `battery/274` (réglage explicite). |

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
`/Info/MaxChargeVoltage`, `/Info/MaxChargeCurrent` et `/Info/MaxDischargeCurrent`. Les
services `mqtt_1..3` (instances 151 à 153) restent sans `/Info/*`. `BmsInstance` est
réglé explicitement sur 150.

`/Info/BatteryLowVoltage` n'est pas publié : le chemin du Multi reste invalide, comme
aujourd'hui. Le service ne publie pas non plus de température.

Code : `crates/dbus-mqtt-venus/src/dvcc_service.rs`. Le service n'existe que si
`[venus.dvcc_bms] publish_info = true` ; il est republié toutes les 5 s.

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

Les BMS gardent leurs propres coupures, comme aujourd'hui. `/Alarms/InternalFailure = 1`
(avertissement) sur `mqtt_bms` signale un repli qui dure au moins 60 s ; un simple
redémarrage du service (environ 5 s de repli) ne déclenche pas l'alarme.

### 3.4 Risque résiduel et retour arrière

**Risque résiduel : arrêt de `dbus-mqtt-venus` sur le GX lui-même.** Si ce processus
s'arrête, `mqtt_bms` disparaît. daemontools le relance en quelques secondes. Le délai
avant l'erreur #67 côté MPPT reste à mesurer (étape S2).

**Retour arrière, en une commande** : `scripts/dvcc-retour-arriere-gx.sh`, sur le GX :

```bash
ssh -i ~/.ssh/id_nanopi root@192.168.1.120 'sh -s' < scripts/dvcc-retour-arriere-gx.sh
```

1. `Bol = 0`, `BmsInstance = -1`, `MaxChargeCurrent = 90` ;
2. `publish_info = false` et relance de `dbus-mqtt-venus` ;
3. dans la foulée, `/Settings/BmsPresent = 0` et `NetworkMode = 0` sur les 6 MPPT et
   l'Inverter RS (sinon erreur #67) ;
4. `/Dc/0/MaxChargeCurrent` du Multi remis à 40 A ;
5. relevé final.

## 4. Étapes

Chaque étape a une prédiction écrite et un critère d'arrêt.

| Étape | Contenu | Effet sur la charge |
|---|---|---|
| S0 | Calcul de l'agrégat dans `dbus-mqtt-venus`, publié **hors `/Info`** (journal + chemins de diagnostic). Drapeau `dvcc_bms.publish_info = false`. Observation 24 à 48 h. | Aucun |
| S1 | Avec l'utilisateur, sur une plage sans soleil fort : `publish_info = true`, `MaxChargeCurrent = -1`, `BmsInstance = 150`, `Bol = 1`. Relevés : `/Link/*` des MPPT, BOL du Multi, Inverter RS. | Limites DVCC actives |
| S2 | Tests, toujours avec l'utilisateur : (b) `daly-bms` arrêté 3 min → repli, pas de #67 ; (c) `svc -d dbus-mqtt-venus` pendant 10 s → #67 ou non, onduleurs en marche. Le cas (a), un seul pack muet, n'a pas de moyen de test sans toucher la configuration de production de `daly-bms` : il est couvert par le test unitaire `removed_or_silent_pack_never_stops_charging` et suit le même code que (b). | Contrôlé |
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

**Plafond utilisateur de 90 A** : désactivé (`-1`) à l'activation. Sinon il
s'appliquerait en plus de la CCL des packs. Entre le 22/11 et le 05/12/2026, la charge
solaire a dépassé 90 A presque chaque jour (40 à 115 min par jour, jusqu'à 156 A le
27/11). Ce plafond en aurait retiré 10 à 56 Ah par jour. Le repli garde 90 A.

## 6. Résultat de S0 et procédure S1/S2

### 6.1 Observation S0 (04/12 13:24 → 05/12 15:28 UTC)

Une ligne `DVCC BMS agrégé (ombre, sans effet)` par changement, au moins toutes les
10 min, dans `/var/log/dbus-mqtt-venus/current` du GX ; 161 lignes.

- **CVL** : 55,2 V en permanence. **DCL** : 300 A en permanence (3 packs frais).
- **Repli** : uniquement aux 4 redémarrages du service le 04/12 (déploiements), à chaque
  fois moins de 30 s. Aucun pack muet en dehors.
- **CCL** : 130 A (3 packs « froid », cellule la plus froide sous 10 °C) la plupart du
  temps ; 194 à 266 A quand les packs 1 et 2 se réchauffent ; 99 A le 05/12 à 10:15 UTC,
  pack 3 en « fin de charge » (cellule ≥ 3,50 V).
- **Charge réelle** : solaire au plus 119 à 124 A par jour sur la semaine (156 A le
  27/11). La CCL « froid » de 130 A n'aurait limité que le 27/11, pendant 31 min.

### 6.2 Scripts (sur le GX, lancés depuis le Pi5)

| Script | Rôle |
|---|---|
| `scripts/dvcc-activation-gx.sh` | S1 : `publish_info = true`, vérification de `mqtt_bms`, `MaxChargeCurrent = -1`, `BmsInstance = 150`, `Bol = 1` |
| `scripts/dvcc-retour-arriere-gx.sh` | Retour à l'état d'avant (§ 3.4) |
| `scripts/dvcc-releve-gx.py` | Lecture seule. Sans argument : relevé complet ; `suivi D P` : une ligne toutes les P s pendant D s |

```bash
K="-i ~/.ssh/id_nanopi"
ssh $K root@192.168.1.120 'python3 -' < scripts/dvcc-releve-gx.py
ssh $K root@192.168.1.120 'sh -s' < scripts/dvcc-activation-gx.sh
```

Si l'activation s'arrête en cours de route après `publish_info = true`, lancer le
retour arrière : `/Info/*` est publié sans DVCC, les MPPT passent en mode BMS.

### 6.3 Prédictions

**S1**, 25 s après `Bol = 1` :

- `/ActiveBmsService = com.victronenergy.battery.mqtt_bms`, un seul BMS disponible,
  `/Dvcc/Alarms/*` à 0, `/Control/Dvcc = 1`, `/Dc/Battery/ChargeVoltage = 55,2` ;
- MPPT en marche : `NetworkMode = 13` (réseau, consigne, BMS), `BmsPresent = 1`,
  `/Link/ChargeVoltage = 55,2`, `/Link/ChargeCurrent` réparti, erreur 0 ;
- `vecan0` : `ChargeVoltage = 55,2` ; Inverter RS : `DischargeCurrent = 300` ;
- Multi : BOL 55,2 V et 300 A, `BatteryLowVoltage` invalide ;
- Multi et RS toujours en onduleur, tension batterie inchangée.

**S2 (b)**, `daly-bms` arrêté 3 min : `mqtt_bms` reste présent, CCL 90 A au plus 35 s
après l'arrêt, alarme à 1 vers 90 s, aucune erreur chargeur ; retour à la CCL des packs
au plus 10 s après la relance.

**S2 (c)**, `dbus-mqtt-venus` arrêté 10 s : `mqtt_bms` absent, Venus cesse d'écrire aux
MPPT ; Multi et RS restent en onduleur. Une erreur #67 dans ces 10 s fixerait le délai
de tolérance ; sinon il est supérieur à 10 s, ce qui couvre un redémarrage normal du
service (5 s). De nuit, un MPPT à l'arrêt peut ne pas signaler l'erreur : à refaire de
jour si rien n'apparaît.

### 6.4 Résultats (05/12/2026, de nuit, aucune production solaire)

**S1**, activation à 17:15:53 UTC (`dvcc-activation-gx.sh`), relevé 26 s après : conforme.

| Point | Avant | Après |
|---|---|---|
| `Bol` / `BmsInstance` / `MaxChargeCurrent` | 0 / -1 / 90 | 1 / 150 / -1 |
| `/ActiveBmsService` | vide | `battery.mqtt_bms`, seul BMS disponible ; `/Dvcc/Alarms/*` à 0 |
| `/Dc/Battery/ChargeVoltage` | vide | 55,2 V |
| `mqtt_bms` | absent | CVL 55,2 V, CCL 130 A, DCL 300 A, 3 packs, alarme 0 |
| 6 MPPT | NM 0, `BmsPresent` 0 | NM 13, `BmsPresent` 1, `/Link/ChargeVoltage` 55,2, erreur 0 |
| Inverter RS | `BmsPresent` 0 | `BmsPresent` 1, `DischargeCurrent` 300, `/Link/ChargeCurrent` 100, onduleur |
| `vecan0` | vide | `ChargeVoltage` 55,2, NM 13 |
| Multi (BOL) | vide | CV 55,2, CC 130, DC 300, `BatteryLowVoltage` 655,35 ; onduleur |

`BatteryLowVoltage = 655,35` : `dvcc.py` (ligne 1443) recopie
`bms_service.batterylowvoltage`, `None` ici puisque `/Info/BatteryLowVoltage` n'est pas
publié ; le Multi l'affiche en 0xFFFF × 0,01, la valeur « non disponible » de VE.Bus.
Constat : Multi en onduleur, `/Alarms/LowBattery = 0`, 53,08 V.

**S2 (b)**, `daly-bms` arrêté 3 min (`energy-manager`, `PartOf=daly-bms`, arrêté avec
lui et relancé explicitement) : conforme.

| Événement (UTC) | Prédit | Mesuré |
|---|---|---|
| Arrêt 17:18:10 → CCL 90 A (repli) | ≤ 35 s | 32 s (17:18:42), `packs = 0` |
| Alarme `/Alarms/InternalFailure = 1` | ~90 s | 92 s (17:19:42) |
| Chargeurs pendant l'arrêt | erreur 0, NM 13 | erreur 0, NM 13 ; Multi et RS en onduleur |
| Relance 17:21:11 → CCL 130 A, alarme 0 | ≤ 10 s | 7 s (17:21:18) |

**S2 (c)**, `dbus-mqtt-venus` arrêté 10 s sur le GX (`svc -d` 17:23:29, `svc -u`
17:23:39) : conforme. `mqtt_bms` absent 11 s, `/ActiveBmsService` vide pendant ce temps,
aucune erreur chargeur, Multi et RS en onduleur. À la relance : repli 90 A pendant 4 s,
puis CCL 130 A et 3 packs à 17:23:44. Les MPPT étaient à l'arrêt (état 0) : l'absence
de #67 n'est donc pas encore démontrée en production.

**Constat du 06/12 (12:11 UTC, après un arrêt d'environ 3 h pour l'ajout d'un Lynx Power
In)** : tout est reparti seul ; CCL 266 A (pack 1 108 A, pack 2 96 A, pack 3 62 A
« froid »), brièvement 194 A quand le pack 1 repasse sous 10 °C. Les MPPT en charge sont
en **`State` 252 « External control »** (prédiction 3/4/5 fausse), NetworkMode 13, erreur
0, `/Link/ChargeCurrent` reçu. Un MPPT (`ttyUSB3`) est débranché pour l'instant, à
reconnecter par l'utilisateur.

### 6.5 Suites en exploitation

1. **Règle du chauffe-eau** : `production_curtailed` accepte `State` 252 en plus de 4/5/6
   (toujours avec `MppOperationMode = 1` et SOC ≥ 98 %), commit 8bdad73, tests OK sur le
   Pi5. **Reste à déployer** sur le Pi5 (`bash scripts/deploy-pi5.sh`, sans
   `--apply-config`) ; tant que ce n'est pas fait, la décharge de régulation batterie
   pleine est imputée au chauffe-eau.
2. **Recalage du SmartShunt** : il fixe le SOC système (coupure sur SOC faible du RS
   10/20 %, seuil de 98 % du chauffe-eau). Du 23/11 au 05/12, le premier passage à 100 %
   s'est fait à 55,37–55,46 V, jamais à 55,2 V ou moins. Lire sa « tension chargée » dans
   VictronConnect (SmartShunt → Réglages → Batterie) ; si elle dépasse environ 55,1 V, la
   baisser sous la CVL (par exemple 55,0 V). Suivi : `/History/TimeSinceLastFullCharge`.
3. **S2 (c) de jour** (`dbus-mqtt-venus` arrêté 10 s, MPPT en charge) : non fait. De nuit,
   aucune erreur en 11 s d'absence ; le comportement des MPPT en charge reste à constater.
4. **Palier de tension** : SmartShunt au plus à 55,2 V ; passage ou non en float.
5. **Bilan S3**, à une semaine (vers le 12/12) : journal `DVCC BMS agrégé (publié sur
   D-Bus …)` du GX, replis et alarmes, charge réelle comparée à la CCL, erreurs #67,
   recalages du SmartShunt.

**À revoir avant de raccorder les DEYE** : sous DVCC, le RS et les MPPT reçoivent la même
CVL ; l'écart de consigne RS 55,30 V / MPPT 55,50 V qui faisait brider les DEYE en
premier ne joue plus (`docs/inverter-rs-reglages.md` § 1).

**Précaution d'exploitation** : la sauvegarde
`/data/daly-bms/config.toml.bak-20261205-avant-dvcc` du GX n'a pas de section
`[venus.dvcc_bms]`, donc `publish_info = false` par défaut. La restaurer seule, sans
le script de retour arrière, mettrait les chargeurs en erreur #67.
