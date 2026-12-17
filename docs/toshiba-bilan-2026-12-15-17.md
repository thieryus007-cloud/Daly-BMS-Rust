# Bilan Toshiba Shorai — 48 h du 15/12/2026 13:20 au 17/12/2026 13:20

Bilan des réglages réellement appliqués aux trois unités, de la température extérieure,
de la puissance consommée et des températures, pour choisir les réglages des créneaux
(page `/dashboard/toshiba`, onglet **Règles**). Guide de référence :
[toshiba-mise-en-service-shorai.md](toshiba-mise-en-service-shorai.md) § 8.

## 1. Sources et méthode

| Donnée | Source |
|---|---|
| Puissance | Tasmota « Climatisation » `tongou_3BC764` (unité extérieure = les 3 unités ensemble), redb `tasmota_power_w{id="1"}` |
| Température extérieure | sonde de l'unité extérieure relue par les unités, redb `toshiba_ac_outdoor_temp_c` |
| Réglages | état relu sur chaque unité : marche, mode, préréglage, puissance max, consigne (redb `toshiba_ac_*`) ; ventilation et volets : historique Home Assistant `climate.shorai_31/32/33` |
| Pièce 32 (« lit ») | capteur de pièce de Shorai-32 (Thingy:53 « Entrée »), redb `toshiba_room_temp_c{zone="Shorai-32"}` |
| Lu par l'unité | capteur d'air repris de chaque unité (pas de 1 °C), redb `toshiba_ac_current_temp_c` |
| Événements | journaux `daly-bms` (règles enregistrées depuis la page) et `energy-manager` (commandes envoyées par la règle) |

Les tableaux des § 5 et 6 sont produits (puis annotés : « figé », cellules de changement abrégées) par [`scripts/toshiba_bilan.py`](../scripts/toshiba_bilan.py),
à lancer sur le Pi5 pour refaire ce bilan sur n'importe quelle fenêtre :

```bash
python3 scripts/toshiba_bilan.py --end "2026-12-17 13:20" --hours 48 --step-hours 1
```

## 2. Réglages pendant les 48 h

- **Shorai-33** (cuisine) : arrêtée tout le temps.
- **Shorai-31 et Shorai-32** : en marche tout le temps, chauffage, **ECO**, puissance
  max **50 %**, ventilation **auto**, volets **arrêtés** (vérifié dans l'historique HA
  sur toute la fenêtre). 🌡 régulation de relance en ECO : sans effet, le préréglage de
  relance étant le même que celui du créneau.
- Seule la **consigne** a changé, sur les deux unités ensemble, depuis la page Règles :

| Depuis | Consigne 31 et 32 | Commande envoyée |
|---|---|---|
| avant la fenêtre (14/12 15:06 pour 32) | 20 °C | — |
| 16/12 16:50 | 18 °C | `{"target_temp":18}` |
| 16/12 18:33 | 20 °C | `{"target_temp":20}` |
| 17/12 07:35 | 21 °C (en service) | `{"target_temp":21}` |

Les règles ont aussi été enregistrées le 15/12 à 15:07 et 19:10 sans commande envoyée
(aucun réglage relu sur les unités n'a changé) ; le contenu des créneaux n'est pas
journalisé. Les redémarrages d'energy-manager (déploiements) relisent la configuration
sans rien changer.

## 3. Synthèse pour choisir les réglages

| Réglages 31 et 32 (33 arrêtée) | Puissance mesurée | Équivalent 24 h | Ext. °C | Pièce 32 (lit) |
|---|---|---|---|---|
| ECO 50 % 20 °C — palier haut (15/12 13:20 → 16/12 16:50, 27 h 30) | ≈ 490 W (484–500) | ≈ 11,8 kWh | 8–15 | inexploitable 22 h (capteur figé, § 4.4) ; 16,5 → 17,9 de 12:20 à 16:50 (jour) |
| ECO 50 % 18 °C (16/12 16:52 → 18:35) | ≈ 200 W pendant 40 min, puis ≈ 260 W | ≈ 5,9 kWh | 10–13 | 17,9 → 16,4 (− 0,9 °C/h, début de soirée) |
| ECO 50 % 20 °C — palier bas (16/12 18:35 → 17/12 07:35, 13 h, nuit) | ≈ 255 W (251–272) | ≈ 6,2 kWh | 6–11 | 16,4 → 14,0 (− 0,18 °C/h) |
| ECO 50 % 21 °C — palier haut (17/12 07:35 → 13:20, matin) | ≈ 660 W les 20 premières minutes, puis ≈ 495 W (483–504) | ≈ 12 kWh | 7–12 | 14,0 → 17,0 (+ 0,5 °C/h, de jour) |

Total des 48 h : **20,3 kWh**.

Mesures juste avant la fenêtre, pour comparaison (15/12 matin, extérieur 4-6 °C) :
32 seule en ECO 50 % (31 arrêtée) ≈ 250-320 W ; 31 en standard + 32 en ECO ≈ 830 W ;
31 et 32 en ECO 50 % 20 °C la nuit du 14 au 15/12 ≈ 470 W (palier haut).

## 4. Constats

### 4.1 Deux paliers de puissance pour les mêmes réglages affichés

Avec 31 et 32 en ECO 50 % à 20 °C, l'unité extérieure a tenu **≈ 490 W** du 14/12 15:06
au 16/12 16:50, puis **≈ 255 W** toute la nuit du 16 au 17/12. Le palier change au moment
où une consigne est envoyée, mais pas à chaque envoi :

| Envoi | Avant | Après |
|---|---|---|
| 16/12 16:50, 20 → 18 °C | ≈ 510 W | ≈ 150-200 W en 4 min |
| 16/12 18:33, 18 → 20 °C | ≈ 265 W | inchangé, ≈ 255 W toute la nuit |
| 17/12 07:35, 20 → 21 °C | ≈ 265 W | ≈ 660 W en 2 min, 20 min, puis ≈ 495 W |

La consigne affichée ne suffit donc pas à prévoir la consommation : à 20 °C, les deux
paliers ont été observés. Les unités lisent toutes 10-14 °C, bien sous chacune de ces
consignes, sur les deux paliers.

Le palier bas (≈ 255 W) est du même ordre que Shorai-32 seule en ECO (≈ 250-320 W) ;
une piste est qu'une seule des deux unités chauffe réellement sur le palier bas. Elle
n'est pas vérifiée : il n'y a pas de mesure par unité intérieure (§ 7, essai B).

### 4.2 Pics sans changement de réglage

Pics de **≈ 910-980 W pendant quelques minutes**, environ toutes les 10 h, sans commande
ni changement de réglage (15/12 ≈ 20:00, 16/12 ≈ 06:00 et 16:44, 17/12 ≈ 02:00 et
12:00) ; cause non identifiée. Ils sont inclus dans les moyennes (≈ + 20 W sur l'heure
concernée).

### 4.3 Effet sur la pièce de Shorai-32

- Palier bas, nuit (extérieur 6-9 °C) : la pièce perd ≈ 0,18 °C/h (16,4 → 14,0 °C en 13 h).
- Palier haut, matin du 17/12 (extérieur 7 → 12 °C, de jour) : la pièce gagne
  ≈ 0,5 °C/h (14,0 → 17,0 °C en 5 h 45).
- Aucune période de la fenêtre ne donne le palier haut **de nuit** avec un capteur de
  pièce fiable : on ne sait pas encore s'il maintient la pièce la nuit.

### 4.4 Capteur de pièce figé 22 h

Le Thingy:53 a gardé **16,52 °C** dans Home Assistant pendant **21,7 h** (du 15/12 vers
14:30 au 16/12 vers 12:20). L'automatisation HA republie la dernière valeur toutes les
5 min : le Pi5 l'a reçue comme fraîche, et la régulation (capteur « le plus chaud des 2 »)
l'a utilisée. La protection « capteur muet depuis plus de 20 min » ne voit pas un capteur
figé dont la valeur est republiée.

Le Thingy est resté branché : 90 recharges très brèves (≈ 13 s chacune, 19 min au total),
sans commune mesure avec la charge du 13/12 qui faussait la lecture de + 6 °C.

À prévoir avec les nouveaux capteurs de pièce : publier chaque nouvelle mesure du capteur
(et non une republication sur minuteur), pour qu'un capteur qui ne rapporte plus passe
« indisponible » après 20 min.

## 5. Périodes à réglages constants

| Période | Durée | 31 | 32 | 33 | Ext. °C moy (min–max) | Puissance W moy (min–max) | kWh | Pièce 32 °C début → fin (min–max) | Lu par 31 °C | Lu par 32 °C | Lu par 33 °C |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 15/12 13:20 → 16/12 16:52 | 27h32 | ECO 50 % 20 °C | ECO 50 % 20 °C | arrêt | 10.6 (8.0–15.0) | 494 (484–983) | 13.61 | 16.7 → 18.0 (16.5–18.0) | 13 (13–14) | 12 (12–14) | 13 (13–15) |
| 16/12 16:52 → 16/12 18:35 | 1h43 | ECO 50 % 18 °C | ECO 50 % 18 °C | arrêt | 11.7 (10.0–13.0) | 244 (148–355) | 0.42 | 17.9 → 16.4 (16.0–17.9) | 13 (12–14) | 12 (12–14) | 13 (13–14) |
| 16/12 18:35 → 17/12 07:37 | 13h02 | ECO 50 % 20 °C | ECO 50 % 20 °C | arrêt | 7.7 (6.0–11.0) | 261 (251–911) | 3.40 | 16.4 → 14.1 (13.9–17.2) | 12 (11–13) | 11 (10–12) | 13 (12–13) |
| 17/12 07:37 → 17/12 13:20 | 5h43 | ECO 50 % 21 °C | ECO 50 % 21 °C | arrêt | 9.7 (7.0–12.0) | 503 (483–967) | 2.88 | 14.1 → 16.9 (14.0–17.1) | 12 (11–13) | 12 (10–13) | 13 (12–14) |

« Lu par 33 » : unité arrêtée, son capteur donne la température de la cuisine sans
souffle.

## 6. Heure par heure

| Tranche | Réglages 31 / 32 / 33 | Ext. °C | Puissance W moy (min–max) | kWh | Pièce 32 °C début → fin | Lu par 31 °C | Lu par 32 °C | Lu par 33 °C |
|---|---|---|---|---|---|---|---|---|
| 15/12 13:20–14:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 14.9 | 499 (497–502) | 0.33 | 16.7 → 16.7 | 13 | 12 | 15 |
| 15/12 14:00–15:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 14.0 | 498 (494–503) | 0.50 | 16.7 → 16.5 | 13 | 12 | 15 |
| 15/12 15:00–16:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 12.8 | 495 (492–498) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 14 |
| 15/12 16:00–17:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 12.0 | 494 (492–496) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 17:00–18:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 11.2 | 492 (489–494) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 18:00–19:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 10.8 | 490 (488–492) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 19:00–20:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 10.4 | 489 (487–491) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 20:00–21:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 10.0 | 511 (487–958) | 0.51 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 21:00–22:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.2 | 492 (487–498) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 22:00–23:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.6 | 490 (487–492) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 15/12 23:00–00:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.0 | 488 (485–490) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 00:00–01:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.0 | 487 (486–490) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 01:00–02:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.9 | 489 (486–491) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 02:00–03:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.8 | 489 (486–491) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 03:00–04:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 490 (488–491) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 04:00–05:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 490 (489–492) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 05:00–06:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 491 (489–492) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 06:00–07:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 511 (489–954) | 0.51 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 07:00–08:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 494 (490–499) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 08:00–09:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 492 (489–494) | 0.49 | 16.5 → 16.5 (figé) | 13 | 12 | 13 |
| 16/12 09:00–10:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.9 | 491 (484–496) | 0.49 | 16.5 → 16.5 (figé) | 13 | 13 | 13 |
| 16/12 10:00–11:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 10.1 | 488 (486–489) | 0.49 | 16.5 → 16.5 (figé) | 13 | 13 | 13 |
| 16/12 11:00–12:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 10.9 | 490 (488–492) | 0.49 | 16.5 → 16.5 (figé) | 13 | 13 | 13 |
| 16/12 12:00–13:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 12.0 | 493 (490–497) | 0.49 | 16.5 → 17.4 | 14 | 13 | 13 |
| 16/12 13:00–14:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 13.2 | 497 (495–500) | 0.50 | 17.4 → 17.7 | 14 | 13 | 14 |
| 16/12 14:00–15:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 13.7 | 499 (495–502) | 0.50 | 17.7 → 17.8 | 14 | 13 | 14 |
| 16/12 15:00–16:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 13.0 | 498 (496–499) | 0.50 | 17.8 → 17.9 | 14 | 13 | 14 |
| 16/12 16:00–17:00 | 20 °C puis 18 °C (16:50) | 12.8 | 482 (148–983) | 0.48 | 17.9 → 17.0 | 14 | 13 | 14 |
| 16/12 17:00–18:00 | ECO 50 % 18 °C / ECO 50 % 18 °C / arrêt | 12.0 | 235 (196–276) | 0.24 | 16.9 → 16.2 | 13 | 12 | 13 |
| 16/12 18:00–19:00 | 18 °C puis 20 °C (18:33) | 10.7 | 264 (254–271) | 0.26 | 16.2 → 16.0 | 13 | 12 | 13 |
| 16/12 19:00–20:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.5 | 254 (251–256) | 0.25 | 16.0 → 15.6 | 12 | 11 | 13 |
| 16/12 20:00–21:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 260 (251–262) | 0.26 | 15.6 → 15.7 | 13 | 11 | 13 |
| 16/12 21:00–22:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 9.0 | 260 (258–263) | 0.26 | 15.7 → 15.5 | 13 | 11 | 13 |
| 16/12 22:00–23:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.7 | 259 (257–261) | 0.26 | 15.5 → 15.1 | 12 | 11 | 13 |
| 16/12 23:00–00:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 8.0 | 258 (254–264) | 0.26 | 15.1 → 14.9 | 12 | 11 | 13 |
| 17/12 00:00–01:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 7.5 | 256 (254–258) | 0.26 | 15.0 → 14.8 | 12 | 11 | 13 |
| 17/12 01:00–02:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 7.0 | 256 (254–258) | 0.26 | 14.8 → 14.7 | 12 | 11 | 13 |
| 17/12 02:00–03:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 7.0 | 289 (253–911) | 0.29 | 14.7 → 14.6 | 11 | 11 | 13 |
| 17/12 03:00–04:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 6.4 | 256 (253–260) | 0.26 | 14.6 → 14.4 | 11 | 10 | 12 |
| 17/12 04:00–05:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 6.0 | 255 (251–262) | 0.26 | 14.4 → 14.2 | 11 | 10 | 12 |
| 17/12 05:00–06:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 6.1 | 259 (254–265) | 0.26 | 14.2 → 14.1 | 11 | 10 | 12 |
| 17/12 06:00–07:00 | ECO 50 % 20 °C / ECO 50 % 20 °C / arrêt | 7.0 | 265 (261–272) | 0.27 | 14.1 → 14.0 | 11 | 10 | 12 |
| 17/12 07:00–08:00 | 20 °C puis 21 °C (07:35) | 7.0 | 403 (264–667) | 0.40 | 14.0 → 15.5 | 11 | 10 | 12 |
| 17/12 08:00–09:00 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 7.5 | 493 (490–504) | 0.49 | 15.4 → 15.6 | 12 | 11 | 12 |
| 17/12 09:00–10:00 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 8.4 | 492 (490–499) | 0.49 | 15.6 → 16.2 | 12 | 12 | 12 |
| 17/12 10:00–11:00 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 10.0 | 490 (483–498) | 0.49 | 16.2 → 16.4 | 12 | 12 | 13 |
| 17/12 11:00–12:00 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 11.0 | 488 (486–490) | 0.49 | 16.3 → 16.6 | 13 | 12 | 13 |
| 17/12 12:00–13:00 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 11.9 | 510 (488–967) | 0.51 | 16.6 → 17.0 | 13 | 13 | 13 |
| 17/12 13:00–13:20 | ECO 50 % 21 °C / ECO 50 % 21 °C / arrêt | 12.0 | 498 (494–503) | 0.17 | 17.1 → 16.9 | 13 | 13 | 13 |

## 7. Essais proposés pour trancher

À lancer seulement à la demande de l'utilisateur ; chacun avec son résultat attendu.

- **Essai A — le palier bas se reproduit-il ?** Depuis le palier haut (21 °C, ≈ 495 W),
  passer 31 et 32 à 18 °C, puis à 20 °C après 1 h 30. Attendu, si le 16/12 se reproduit :
  ≈ 150-200 W en quelques minutes après le passage à 18 °C, puis ≈ 255 W maintenus après le retour
  à 20 °C. Si la puissance reste ≈ 490 W à 18 °C, la baisse du 16/12 n'est pas due à la
  consigne seule.
- **Essai B — qu'est-ce que le palier bas ?** Pendant un palier bas, arrêter Shorai-31
  15 min. Puissance inchangée (± 20 W) → 31 ne chauffait plus : le palier bas correspond
  à 32 seule. Baisse de plus de 50 W → les deux unités chauffaient, à régime réduit.
- **Essai C — le palier haut de nuit**, avec un capteur de pièce fiable : 21 °C toute
  une nuit, pour savoir si ≈ 490 W maintient la pièce de Shorai-32 la nuit (la nuit au
  palier bas, elle a perdu ≈ 0,18 °C/h par 6-9 °C extérieurs).
