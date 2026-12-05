# Inverter RS 48/6000 230 — réglages VictronConnect

Appareil : Inverter RS 48V/6000VA/100A 230V, N° de série 0795405 HQ2634DFG72, firmware v1.30,
instance VRM 0, VE.Can. Il forme le réseau **AC-2** (groupe II, entrée II de l'ATS) ; les
micro-onduleurs **DEYE** se raccordent sur sa sortie (couplage AC).

Réglages en service, relevés dans VictronConnect le 29/11/2026. Venus ne publie pas les
tensions de charge du RS : les relire dans VictronConnect après toute intervention.

Les DEYE (2 micro-onduleurs de 2000 W, soit 4000 W) ne sont pas raccordés pour l'instant.

## 1. Principes

- **Couplage AC : aucun réglage.** Le RS décale lui-même sa fréquence de sortie quand la
  batterie atteint **sa tension d'absorption** ; l'arrêt des onduleurs PV (fstop) est fixé à
  53,2 Hz et n'est pas réglable. Manuel : PV couplé AC ≤ 5000 W sur ce RS.
- **DVCC activé** (BMS agrégé `battery.mqtt_bms`, `docs/PLAN-dvcc-bms-agrege.md`) : le GX
  envoie à tous les chargeurs (6 MPPT par `/Link/ChargeVoltage`, RS par `vecan0`) la même
  tension de charge CVL de 55,2 V, qui l'emporte sur leurs consignes d'absorption, et
  plafonne le courant de charge total à la CCL des packs.
- **Priorité voulue : MPPT (couplage DC) d'abord.** Les DEYE sont bridés en premier ; les MPPT
  terminent la charge (une seule conversion, et la coupure DEYE d'energy-manager est conçue
  pour cela). **À revoir avant de raccorder les DEYE** : l'écart de consigne qui assurait
  cette priorité (RS 55,30 V, MPPT 55,50 V, § 2) ne joue plus sous DVCC, tous les chargeurs
  recevant 55,2 V. Le décalage de fréquence du RS à cette tension est à vérifier ce jour-là.
- **Seuils BMS** (identiques sur les BMS 0x01, 0x02, 0x03, lus par `GET /api/v1/bms/{id}/settings`) :

  | Alarme | Niveau 1 | Niveau 2 |
  |---|---|---|
  | Pack haut | 56,0 V | 56,5 V |
  | Pack bas | 48,5 V | 48,0 V |
  | Cellule haute | 3,55 V | 3,60 V |
  | Cellule basse | 2,90 V | 2,85 V |

- **Réglages MPPT** (captures VictronConnect du 29/11) : absorption 55,50 V et float 54,50 V
  partout.

  | MPPT | Courant max | Égalisation | Compensation de température | Coupure température basse |
  |---|---|---|---|---|
  | 273 — 250/100 Sud (VE.Can) | 95 A | Désactivée | Désactivée | 0 °C |
  | 288 — 150/70 Toiture | 70 A | 56,70 V, automatique désactivée | Désactivée | Désactivée |
  | 291 — 150/35 T.Sud | 35 A | 56,70 V, automatique désactivée | Désactivée | Désactivée |
  | 290, 292 — 150/35 T.Nord, T.milieu | 35 A | — | à relire | — |

  Le 289 (150/35 Toit montagne) reste relié au Cerbo mais sa chaîne PV est débranchée : elle
  passe sur le 273.

  Batterie LiFePO4 : la compensation de température reste désactivée sur tous les MPPT. Avec
  −64,80 mV/°C (pente plomb-acide, référence 25 °C), un MPPT qui se croit à 15 °C tient
  56,15 V au lieu de 55,50 V, au-dessus de l'alarme pack haut niveau 1 des BMS (56,0 V).

## 2. Réglages ajustés pour l'installation

| Menu | Réglage | Valeur | Raison |
|---|---|---|---|
| Batterie | Tension d'absorption | **55,30 V** | Déclenche le décalage de fréquence. En absorption, les MPPT tiennent la batterie à 55,40–55,45 V (consigne 55,50 V à leurs bornes, mesure SmartShunt). Avec la même consigne que les MPPT, le RS ne briderait pas les DEYE : ce sont les MPPT qui céderaient. À 55,30 V, le RS bride les DEYE avant que les MPPT n'atteignent leur consigne. |
| Batterie | Tension float | **54,30 V** | Même raison en float : les DEYE ne maintiennent pas la batterie à la place des MPPT. |
| Batterie | Arrêt en cas de batterie faible | **48,00 V** | Alarme pack bas niveau 2 des BMS (3,00 V par cellule), au-dessus de toute coupure BMS. |
| Batterie | Redémarrage et alarme de batterie faible | **50,00 V** | Alarme affichée sous ce seuil, redémarrage au-dessus (3,125 V par cellule). |
| Batterie | Détection de charge | **52,00 V** | Seuil de redémarrage après des arrêts répétés (3,25 V par cellule, batterie en charge). |
| Batterie | Coupure sur SOC faible | **Activée, 10 % / 20 %** | Le RS reçoit le SOC du système (identique au SmartShunt) ; la coupure en tension reste en secours. |

Les seuils bas (arrêt, redémarrage, SOC) fixent l'ordre d'arrêt entre l'AC-2 (RS) et l'AC-1
(MultiPlus) ; l'AC-2 secourt le groupe I via l'ATS.

## 3. Réglages d'origine conservés

| Menu | Réglage | Valeur | Commentaire |
|---|---|---|---|
| Général | Mode | On | Garder « On » pour le couplage AC. |
| Système | Configuration | Indépendant, L1, instance 0, 1 onduleur | Un seul RS. |
| Système | Prévenir l'îlotage du réseau CAN | Activé | Ne concerne que plusieurs RS en parallèle. |
| Onduleur | Tension / fréquence de sortie | 230 V / 50 Hz | — |
| Onduleur | Ne pas redémarrer après un court-circuit (VDE 2510-2) | Désactivé | — |
| Batterie | Chimie / capacité | LiFePO4 / 1300 Ah | 320 + 360 + 620 Ah. |
| Batterie | Courant de charge / décharge max | 100 A / 100 A | Plafonne la charge par les DEYE (≈ 5,4 kW). |
| Batterie | Coupure dynamique | Désactivée | Le manuel la déconseille quand d'autres appareils partagent la batterie (MultiPlus, MPPT). |
| Batterie | Égalisation automatique | Désactivée | Ne pas lancer d'égalisation manuelle : 56,70 V dépasse l'alarme pack haut niveau 2 (56,5 V). |
| Batterie | Mode distant | Allumage/Arrêt à distance | — |

## 4. Points à vérifier hors du RS

- **MPPT 290 et 292** : relire le champ « Compensation de température » (Désactivé attendu).
- **Puissance des DEYE** : 2 × 2000 W = 4000 W, sous la limite de 5000 W du RS : les deux
  peuvent être raccordés sur l'AC-2.
- **Courant de charge total possible** : MPPT 95 + 70 + 3 × 35 = 270 A (289 hors service),
  plus 100 A par le RS une fois les DEYE raccordés. DVCC le plafonne à la CCL du BMS
  agrégé (130 A par temps froid, jusqu'à 266 A, 90 A en repli).

## 5. Contrôle après application

Un jour où la batterie atteint la fin de charge : palier SmartShunt
(`venus_shunt_voltage_v`) au plus à la CVL de 55,2 V (DVCC), sans palier au-dessus de
56 V. Le passage des MPPT en float (54,50 V) sous DVCC reste à observer.

Venus ne publie pas les tensions de charge du RS ; seul le courant de charge maximal remonte
(`venus_inverter_rs_charge_current_limit_a`). Une fois les DEYE raccordés, un jour de soleil
batterie pleine, le dashboard Grafana 23 (« Inverter RS (AC-2) ») doit montrer :

- la fréquence du RS qui monte au-dessus de 50,0 Hz quand la batterie approche la CVL de
  55,2 V (DVCC ; 55,30 V sans DVCC), et l'ordre de bridage DEYE / MPPT obtenu (§ 1) ;
- la puissance PV couplée AC (`venus_inverter_rs_ac_pv_power_w`) qui baisse en même temps ;
- au-delà de 51,0 Hz pendant 3 s, la coupure des DEYE par le Shelly (widget « Relais DEYE » de
  `/dashboard/monitor`).

## 6. Affichage dans VRM et la console Venus

Le tableau de bord VRM et la vue d'ensemble de la console n'affichent qu'un seul
onduleur-chargeur, que Venus choisit uniquement parmi les appareils VE.Bus
(`/VebusService` = MultiPlus-II 276) : le RS n'y a pas de case. Il est compté ailleurs :

- **Charges AC** = sortie AC du MultiPlus + sortie AC du RS + PV sur la sortie (ET112 0x07)
  (`system/0/Ac/ConsumptionOnOutput`, Venus v3.85).
- **Puissance DC** = estimation : puissance de la batterie (SmartShunt) moins la
  consommation DC mesurée par le MultiPlus et par le RS. Une valeur négative de quelques
  dizaines de watts vient de l'imprécision de ces mesures à faible charge, pas d'une source DC.

Le détail du RS se lit dans la liste des appareils VRM, dans VictronConnect (à distance via
VRM), sur `/visualization` et dans Grafana 23.

Sources : manuel Inverter RS Smart (description générale, configuration) ; Victron,
« AC-coupling and the Factor 1.0 rule » ; code de Venus `dbus-systemcalc-py`
(`delegates/multi.py`, `delegates/invertercharger.py`, `dbus_systemcalc.py`).
