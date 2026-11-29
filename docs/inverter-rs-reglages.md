# Inverter RS 48/6000 230 — réglages VictronConnect (proposition)

Appareil : Inverter RS 48V/6000VA/100A 230V, N° de série 0795405 HQ2634DFG72, firmware v1.30,
instance VRM 0, VE.Can. Il forme le réseau **AC-2** (groupe II, entrée II de l'ATS) ; les
micro-onduleurs **DEYE** se raccordent sur sa sortie (couplage AC).

Ce document compare les réglages relevés dans VictronConnect le 29/11/2026 à une proposition.
Rien n'est appliqué tant que l'utilisateur ne l'a pas fait dans VictronConnect.

## 1. Principes

- **Couplage AC : aucun réglage.** Le RS décale lui-même sa fréquence de sortie quand la
  batterie atteint **sa tension d'absorption** ; l'arrêt des onduleurs PV (fstop) est fixé à
  53,2 Hz et n'est pas réglable. Manuel : PV couplé AC ≤ 5000 W sur ce RS.
- **DVCC désactivé** : chaque chargeur (6 MPPT, RS) régule seul sur ses propres consignes.
  Celui qui a la consigne la plus basse cède le premier.
- **Priorité voulue : MPPT (couplage DC) d'abord.** Les DEYE sont bridés en premier ; les MPPT
  terminent la charge (une seule conversion, et la coupure DEYE d'energy-manager est conçue
  pour cela).
- **Seuils BMS** (identiques sur les BMS 0x01, 0x02, 0x03, lus par `GET /api/v1/bms/{id}/settings`) :

  | Alarme | Niveau 1 | Niveau 2 |
  |---|---|---|
  | Pack haut | 56,0 V | 56,5 V |
  | Pack bas | 48,5 V | 48,0 V |
  | Cellule haute | 3,55 V | 3,60 V |
  | Cellule basse | 2,90 V | 2,85 V |

- **Réglages MPPT** (identiques sur les 6) : absorption 55,50 V, float 54,50 V, égalisation
  56,70 V (automatique désactivée), sans compensation de température.

## 2. Proposition

| Menu | Réglage | Actuel | Proposé | Raison |
|---|---|---|---|---|
| Batterie | Tension d'absorption | 55,50 V | **55,30 V** | Déclenche le décalage de fréquence. En absorption, les MPPT tiennent la batterie à 55,40–55,45 V (consigne 55,50 V à leurs bornes, mesure SmartShunt). Avec la même consigne, le RS ne briderait pas les DEYE : ce sont les MPPT qui céderaient. À 55,30 V, le RS bride les DEYE avant que les MPPT n'atteignent leur consigne. |
| Batterie | Tension float | 54,50 V | **54,30 V** | Même raison en float : les DEYE ne maintiennent pas la batterie à la place des MPPT. |
| Batterie | Arrêt en cas de batterie faible | 37,20 V | **48,0 V** | 37,20 V = 2,33 V par cellule, sous la plage du LiFePO4 et sous les alarmes BMS. 48,0 V = alarme pack bas niveau 2 (3,00 V par cellule). |
| Batterie | Redémarrage et alarme de batterie faible | 43,60 V | **50,0 V** | Alarme affichée sous ce seuil, redémarrage au-dessus (3,125 V par cellule). |
| Batterie | Détection de charge | 56,00 V | **52,0 V** | Seuil de redémarrage après des arrêts répétés : 56,00 V n'est atteint qu'en fin de charge. |
| Batterie | Coupure sur SOC faible | Désactivée (10 % / 20 %) | **Activée, 10 % / 20 %** | Le RS reçoit le SOC du système (identique au SmartShunt) ; la coupure en tension reste en secours. |

Les seuils bas (arrêt, redémarrage, SOC) restent un choix de l'utilisateur : ils fixent
l'ordre d'arrêt entre l'AC-2 (RS) et l'AC-1 (MultiPlus), et l'AC-2 secourt le groupe I via
l'ATS.

## 3. Inchangé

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

- **MPPT 273 (250/100 VE.Can) et 288 (150/70).** Le 28/11 de 11:50 à 12:40, la batterie est
  restée à 56,12–56,18 V (SmartShunt) avec un courant quasi nul, alors que seuls ces deux MPPT
  étaient encore en absorption (les 150/35 étaient en float). Ce palier dépasse l'alarme pack
  haut niveau 1 (56,0 V) et ne correspond pas à une consigne de 55,50 V. Relire leurs tensions
  de charge dans VictronConnect.
- **Puissance totale des DEYE** à leur raccordement : ≤ 5000 W (manuel du RS).
- **Courant de charge total possible** : MPPT 95 + 70 + 4 × 35 = 305 A, plus 100 A par le RS.
  Sans DVCC, rien ne le plafonne globalement : à comparer aux limites de charge des BMS.

## 5. Contrôle après application

Venus ne publie pas les tensions de charge du RS ; seul le courant de charge maximal remonte
(`venus_inverter_rs_charge_current_limit_a`). Une fois les DEYE raccordés, un jour de soleil
batterie pleine, le dashboard Grafana 23 (« Inverter RS (AC-2) ») doit montrer :

- la fréquence du RS qui monte au-dessus de 50,0 Hz quand la batterie atteint 55,30 V, MPPT
  encore en absorption ;
- la puissance PV couplée AC (`venus_inverter_rs_ac_pv_power_w`) qui baisse en même temps ;
- au-delà de 51,0 Hz pendant 3 s, la coupure des DEYE par le Shelly (widget « Relais DEYE » de
  `/dashboard/monitor`).

Sources : manuel Inverter RS Smart (description générale, configuration) ; Victron,
« AC-coupling and the Factor 1.0 rule ».
