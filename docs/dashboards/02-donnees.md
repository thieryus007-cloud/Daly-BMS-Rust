# 02 — Données : origine, calcul et libellé de chaque valeur

Ce document dit d'où vient chaque valeur affichée et comment elle se calcule. Les formes sont dans
[reference/types.ts](reference/types.ts), le transport dans [01-architecture.md](01-architecture.md).
Les textes et les nombres attendus se vérifient avec
[outils/reference_calculs.py](outils/reference_calculs.py), sur la même maison, au même instant.

**Écriture des sources** (contrôlée par [outils/controle.py](outils/controle.py), à relancer avant
chaque lot : une source qui a changé de forme se voit tout de suite) :

| Écriture | Sens |
|---|---|
| `P:bms:1/soc_pct` | point du socle : `/api/v1/socle/valeurs` de home-rules, champs `valeur`, `qualite`, `ts`, `disponible` |
| `D:/…#/a/b` | daly-bms-server, port 8080 ; après `#`, pointeur dans le JSON |
| `HR:/…#/a/b` | home-rules, port 8092 |
| `EM:/…#/a/b` | energy-manager, port 8081 |
| `[cle=valeur]` dans un pointeur | élément d'une liste choisi par ce champ, **jamais par sa position** |
| `Q:expression` | PromQL instantané, `GET /api/v1/query` de daly-bms-server |

---

## 1. Règles communes

### Qualité

| Qualité | Sens | Règle |
|---|---|---|
| `mesuree` | relevé d'un appareil, à jour | reprise du socle ; pour un document de D ou EM : horodatage de moins de 3 cadences |
| `estimee` | calculée ou déduite | moyennes, sommes de sources différentes, sonde qui n'est pas dans la pièce |
| `prevue` | future | tout ce qui vient du planificateur après maintenant |
| `perimee` | trop vieille, appareil injoignable ou source muette | la valeur reste affichée, avec son âge |
| `absente` | jamais reçue, `null` en amont | « — » |

Un calcul prend **la plus mauvaise** qualité de ses entrées, dans l'ordre `absente`, `perimee`,
`prevue`, `estimee`, `mesuree`. Une entrée absente rend le résultat `null`, sauf quand ce document dit
qu'elle compte pour 0 (usages, § 6).

### Unités, signes, temps

- **Batterie** : positif = charge, négatif = décharge. Même signe pour le SmartShunt et les BMS.
- **Énergie** : amont en Wh pour les ET112 et le Shelly, à diviser par 1 000. Partout ailleurs kWh.
- **Horodatage** : ms Unix dans le contrat. Amont : secondes (planificateur, Matter, BLE), ms (home-rules,
  alertes) ou ISO 8601 (daly-bms-server).
- **Le planificateur date chaque quart d'heure par sa FIN.** À 19:03, le premier point de `futur` est
  19:15 : c'est le quart d'heure en cours. Une puissance est la moyenne des 15 min qui précèdent
  (se dessine à `ts − 7 min 30`), le SOC est la valeur à `ts`. Les créneaux, eux, sont donnés
  `[debut_ts, fin_ts[`, sans décalage.
- **Booléens numériques** : ces clés valent 0 ou 1 en amont ; le service les transmet en `true` ou
  `false` et leur donne le type `booleen` dans le registre : `motion`, `vibration`, `tamper`,
  `battery_low`, `button`, `relais`, `canal1_relais`, `canal2_relais`, `charge_autorisee`,
  `decharge_autorisee`, `equilibrage`, `ignore_ac_in`.
- **Jour** : jour local Europe/Paris, de minuit à minuit (23, 24 ou 25 h).

### Formats (`format.ts`, une fonction par ligne, testée)

| Grandeur | Règle | Exemple |
|---|---|---|
| Puissance | < 100 W : au watt ; < 1 000 W : à 10 W ; au-delà : kW, 2 décimales | 47 W, 440 W, 1,24 kW |
| Énergie | 1 décimale ; ≥ 100 kWh : entier | 12,9 kWh |
| Température de pièce, dehors | 1 décimale | 14,8 °C |
| Consigne, eau | entier | 20 °C |
| État de charge, humidité, pile | entier | 85 % |
| Tension d'un pack, d'une cellule | 1 décimale ; 3 décimales | 53,1 V ; 3,322 V |
| Écart de cellules | mV, entier | 12 mV |
| Courant | 1 décimale | −13,3 A |
| Éclairement, irradiance | entier | 540 W/m² |
| Heure | aujourd'hui « 13:18 » ; hier « hier 18:20 » ; 7 jours « lun. 18:20 » ; avant « 15/07 » | |
| Durée | « 47 min », « 3 h 20 », « 2 j » | |
| Âge | « il y a 4 s », « il y a 34 min » ; au-delà d'un jour, la date | |
| Argent | 2 décimales sous 10 €, sinon entier | 3,20 €, 48 € |

Virgule décimale, vrai signe moins (`−`), espace insécable avant l'unité, apostrophe typographique
(`’`), espace fine insécable pour les milliers. `null` donne « — » sans unité.

---

## 2. Vocabulaire et libellés

Un libellé d'écran vient de ces tables, jamais de la valeur brute.

### Genres

| Genre (`Objet.genre`) | Objets | Icône lucide | Marche | Arrêt |
|---|---|---|---|---|
| `lampe` | matter 2, 6, 7, 18, 19, 26, 36 | `lightbulb` (matter:26 : `moon`) | « 82 % · 2 700 K » | « Éteinte » |
| `prise` | matter 3, 8, 21, 22, 23, 24, 25, 32, 33 ; tasmota:* ; shelly:1 | `plug` (matter:3 `washing-machine`, matter:21 `coffee`, matter:32 et 33 `cooking-pot`, matter:8 et 25 `refrigerator`) | « 47 W » | « Coupée » |
| `presence` | matter 4, 9 à 17 ; radars | `footprints` | « Quelqu’un » | « Personne depuis 13:18 » |
| `climat` | matter 20, 30, 31, 34, 35 | `thermometer` | « 14,8 °C · 70 % » | — |
| `fumee` | détecteurs de fumée et de CO (à venir) | `flame` | « Fumée détectée depuis 14:02 » | « Rien à signaler » |
| `fuite` | détecteurs de fuite et de gel (à venir) | `droplets` | « Fuite depuis 14:02 » | « Au sec » |
| `air` | capteurs de qualité de l'air (à venir) | `wind` | « 1 234 ppm de CO₂ » | — |
| `bouton` | matter 5, 27, 28, 29 | `disc-3` (matter:5 : `circle-dot`) | « Dernier geste 18:07 » | — |
| `mouvement` | les 3 capteurs BLE | `door-closed` (`activity` pour E818) | « Bouge » | « Calme depuis 11:42 » |
| `enceinte` | musique:enceinte | `music-2` | titre en cours | « En pause » |
| `clim` | toshiba:Shorai-31, 32, 33 | selon le mode | « Chauffe · 20 °C » | « Arrêtée » |
| `eau` | lg:chauffe-eau | `droplets` | « Chauffe · 52 °C » | « 32 °C » |
| `batterie` | bms 1, 2, 3 ; victron:smartshunt | `battery-charging` | « 97 % » | — |
| `solaire` | victron:mppt, capteur:irradiance, et112:7 | `sun` | « 4,82 kW » | « 0 W » |
| `energie` | energie:bilan, et112:8, et112:9, ats:chint, deye:relais, toshiba:budget, victron:multiplus, victron:inverter-rs | `zap` (toshiba:budget `gauge`) | « 620 W » | — |
| `acces` | porte du garage, gâche (hors registre) | `warehouse`, `lock` | § 8 | |
| `camera` | caméras, portier (hors registre) | `cctv`, `bell-ring` | | |

Le genre amont (`/api/objets`) n'est pas repris tel quel : `matter:20` y est une lampe (son voyant),
les Shorai un « climat », les capteurs BLE un « capteur ». La table ci-dessus fait foi ; un objet
inconnu de la table prend `presence`, `lampe`, `prise`, `climat`, `fumee`, `fuite`, `air` ou `bouton` selon son genre amont,
sinon `energie`.

### Climatisation

Libellés courts. La page Toshiba actuelle dit « Déshumidification » pour Sec et « Hi Power » pour
Fort : la feuille d'une unité garde ces mots en sous-titre.

| Valeur | Libellé | Icône |
|---|---|---|
| mode `off` / `heat` / `cool` / `dry` / `fan_only` / `heat_cool` | Arrêt / Chaud / Froid / Sec / Ventilation / Auto | `power` `flame` `snowflake` `droplet` `fan` `refresh-cw` |
| en marche, verbe | Chauffe / Refroidit / Assèche / Ventile / Automatique | |
| preset `standard` `hi_power` `eco` | Standard / Fort / Éco | |
| preset `silent_1` `silent_2` `sleep` `comfort` `floor` | Silence 1 / Silence 2 / Nuit / Confort / Sol | |
| preset `eight_deg` `fireplace_1` `fireplace_2` | Hors gel 8 °C / Cheminée 1 / Cheminée 2 | |
| `pwr_level` 50, 75, 100 | 50 %, 75 %, 100 % | |
| ventilation `auto` `quiet` `low` `low_medium` `medium` `medium_high` `high` | Auto / Silence / 1 / 2 / 3 / 4 / 5 | |
| balayage `off` `vertical` `horizontal` `both` `pos1`…`pos5` | Fixe / Vertical / Horizontal / Les deux / Position 1…5 | |
| pilotage `auto` `observe` `manual` | Automatique / Observation / Manuel | |
| suspension `next_slot`, `manual` | « Manuel jusqu’à 00:00 », « Manuel, sans fin » | `hand` |

`eight_deg` n'est offert qu'en mode Chaud. Les autres préréglages rares (`floor`, `fireplace_*`,
`silent_2`, `sleep`, `comfort`) sont dans « Plus de réglages ».

### Eau chaude

| Valeur | Libellé | Sous-titre |
|---|---|---|
| `VACATION` | En veille | « Ne chauffe pas » |
| `HEAT_PUMP` | Pompe à chaleur | « Chauffe doucement » |
| `TURBO` | Turbo | « Chauffe vite : soleil en trop » |

Raison (`EM:/api/rules-status#/water_heater/rule/reason`), affichée en phrase :

| Raison amont | Phrase |
|---|---|
| `SOC bas` | Attend que la batterie atteigne {soc_min} %. |
| `irradiance faible` | Attend plus de soleil ({irradiance_min} W/m² au moins). |
| `cuve à température cible` | L’eau est à la température voulue. |
| `batterie en décharge` | Attend que le soleil couvre la maison. |
| `batterie pleine` | La batterie est pleine : le soleil en trop chauffe l’eau. |
| `conditions OK` | Le soleil suffit : l’eau chauffe. |
| `hors créneau du plan` | Le plan a choisi un autre moment : {prochain créneau}. |
| `réseau connecté` | Réseau électrique connecté : la chauffe attend. |
| `données manquantes : mode conservé` | Une mesure manque : dernier mode gardé. |
| autre | le texte amont, première lettre en capitale |

### Énergie

| Valeur | Libellé |
|---|---|
| chargeur `Off` / `Bulk` / `Absorption` / `Float` / `Storage` / `Equalize` / `Fault` | Arrêté / Charge / Absorption / Maintien / Stockage / Égalisation / Défaut |
| chargeur `External control`, `State 252` | Piloté par le Cerbo |
| onduleur `Inverting` / `Off` / `Fault` | Alimente la maison / Arrêté / Défaut |
| onduleur `Passthru` / `Bulk` / `Absorption` / `Float` | Passe le réseau / Charge / Absorption / Maintien |
| défaut de l'Inverter RS `HighTemperature` / `HighVoltage` / `LowVoltage` / `LowSoc` | Température haute / Tension de batterie haute / Tension de batterie basse / Batterie trop basse |
| `HighVoltageAcOut` / `LowVoltageAcOut` / `Overload` / `Ripple` / `ShortCircuit` | Tension de sortie haute / Tension de sortie basse / Surcharge / Ondulation de la tension / Court-circuit |
| ATS `AC-1 MultiPlus`, `AC-2 …` | « MultiPlus (AC-1) », « Inverter RS (AC-2) » |
| plan `Batterie` / `Solaire` / `Charge` / `Chauffe-eau` / `Écrêtage` / `Écrêtage évité` | Sur la batterie / Au soleil / Charge la batterie / Chauffe l’eau / Soleil sans emploi / Soleil récupéré |
| usages `eau` `clim` `electro` `froid` `autres` | Eau chaude / Climatisation / Électroménager / Froid / Autres |

**« Écrêtage » se dit « soleil sans emploi »** dans tous les écrans (« perdu » dans les tableaux).

### Automatismes, alarmes

| Valeur | Libellé | Repère |
|---|---|---|
| `actif`, `observation`, `inactif` | En service / Observe / À l’arrêt | encre pleine / contour pointillé / contour |
| `brouillon` renseigné | Brouillon | puce « Brouillon » |
| `suspendu` renseigné | En pause | puce « En pause » |
| `severite` `critical`, `warning` | Critique / Haute | `octagon-alert`, `triangle-alert` |
| gravité locale `moyenne`, `basse` | Moyenne / Basse | `circle-alert`, `info` |

---

## 3. Lieux

Étages, zones et affectations viennent de `HR:/api/lieux#/zones`, `HR:/api/lieux#/etages` et
`HR:/api/lieux#/affectations`. Les noms courts sont dans la configuration (`[maison.zones]`),
remplaçables par la préférence `courts`.

| Zone | Nom | Nom court | Étage |
|---|---|---|---|
| `etage-4-cuisine` | Cuisine | Cuisine 4 | 4 |
| `etage-4-salle-de-bain` | Salle de bain | Bain 4 | 4 |
| `etage-4-chambre-1` | Chambre 1 | Chambre 4-1 | 4 |
| `etage-4-chambre-2` | Chambre 2 | Chambre 4-2 | 4 |
| `etage-4-technique` | Technique | Technique | 4 |
| `etage-3-cuisine` | Cuisine | Cuisine 3 | 3 |
| `etage-3-salle-de-bain` | Salle de bain | Bain 3 | 3 |
| `etage-3-chambre-1` | Chambre 1 | Chambre 1 | 3 |
| `etage-3-chambre-2` | Chambre 2 | Chambre 2 | 3 |
| `etage-3-couloir` | Couloir | Couloir 3 | 3 |
| `etage-2-cuisine` | Cuisine | Cuisine 2 | 2 |
| `etage-2-salle-de-bain` | Salle de bain | Bain 2 | 2 |
| `etage-2-chambre` | Chambre | Chambre ét. 2 | 2 |
| `etage-1-sejour` | Séjour | Séjour 1 | 1 |
| `etage-1-salle-de-bain` | Salle de bain | Bain 1 | 1 |
| `cantina-sejour` | Séjour | Cantina | Cantina (0) |
| `escalier-1`, `escalier-2`, `escalier-3` | Escalier 1, 2, 3 | Escalier 1, 2, 3 | extérieurs, rattachés aux étages 1, 2, 3 |
| `etage-4-terrasse` | Terrasse | Terrasse | extérieur, à l'étage 4 |
| `jardin-4`, `jardin-3`, `jardin-2` | Jardin 4, 3, 2 | Jardin 4, 3, 2 | extérieurs, rattachés aux étages 4, 3, 2 |

Une zone extérieure (`genre = "exterieur"`) peut garder son étage en amont, comme la terrasse ; sinon la
coupe de la maison la place d'après le numéro de son nom (`[maison.exterieurs]` : `escalier-3 = "etage-3"`,
`jardin-4 = "etage-4"`…). Un capteur de climat posé dehors montre sa mesure, mais ne compte ni dans le
conseil d'aérer, ni dans la fourchette de températures du résumé Confort.

**Nom court d'un objet**, première règle qui donne un nom : préférence `courts` ; configuration
(table du § 4) ; nom court de sa zone pour une lampe, une clim, un capteur de présence, de climat ou
de mouvement ; nom du registre coupé à 14 caractères, sur un mot entier.

---

## 4. Les appareils

Tous figurent dans l'écran Appareils ; la dernière colonne donne les autres écrans.
**A** Accueil, **É** Énergie, **P** Pièces, **C** Confort, **L** Lumières, **S** Sécurité,
**M** Musique, **Y** Système. « Commande » : clés acceptées par
[reference/commandes.rs](reference/commandes.rs) ; vide = lecture seule.

**Noms.** Les noms affichés sont ceux du registre. Deux lampes et cinq disjoncteurs ne sont pas nommés
ici (le dépôt est public) ; l'écran, lui, montre leur vrai nom.

### Cantina et étage 1

| Objet | Appareil | Genre | Court | Commande | Écrans |
|---|---|---|---|---|---|
| `matter:12` | Présence-cantina | présence | Cantina | | P S A |
| `matter:3` | Prise du lave-linge | prise | Lave-linge | `on` (confirmation si ≥ 10 W) | P É A |
| `matter:13` | Présence-Living-1 | présence | Séjour 1 | | P S |
| `matter:36` | Séjour-1, KAJPLATS | lampe | Séjour 1 | `on`, `brightness_pct`, `color_temp_k` | P L |
| `ble:<id>` | XIAO-DOOR A6F1, capteur de porte du séjour | mouvement | Porte séjour 1 | | P S |

### Étage 2

| Objet | Appareil | Genre | Court | Commande | Écrans |
|---|---|---|---|---|---|
| `matter:10` | Présence-cuisine2 | présence | Cuisine 2 | | P S |
| `matter:19` | KAJPLATS Cuisine (jamais vue) | lampe | Cuisine 2 | `on`, `brightness_pct`, `color_temp_k` | P L |
| `matter:25` | P3 congélateur, **protégé** | prise | Congélateur P3 | jamais d'arrêt | P É S |
| `matter:35` | TempCuisine2, TIMMERFLOTTE | climat | Cuisine 2 | | P C A |
| `matter:32` | Cuisine-Induction, plaque à induction | prise | Plaque | `on` | P É |
| `matter:11` | Présence-salle-de-bain-2 | présence | Bain 2 | | P S |
| `matter:7` | Éclairage SDB2 | lampe | Bain 2 | `on`, `brightness_pct`, `color_temp_k` | P L A |
| `matter:28` | Molette B2 (vert) | bouton | Molette B2 | | P |
| `matter:9` | Présence-chambre2 | présence | Chambre ét. 2 | | P S |
| `matter:26` | Nanoleaf L1, veilleuse | lampe | Nanoleaf | `on`, `brightness_pct`, `color_temp_k`, `couleur` | P L A |

### Étage 3

| Objet | Appareil | Genre | Court | Commande | Écrans |
|---|---|---|---|---|---|
| `matter:15` | Présence-cuisine-3 | présence | Cuisine 3 | | P S |
| `matter:21` | Bouilloire | prise | Bouilloire | `on` | P É A |
| `matter:33` | P5CuissonVapeure, cuiseur vapeur (GRILLPLATS) | prise | Cuiseur vapeur | `on` | P É |
| `matter:8` | Prise du Frigo 3, **protégé** | prise | Frigo 3 | jamais d'arrêt | P É S |
| `toshiba:Shorai-33` | Climatiseur de la cuisine | clim | Shorai-33 | `reglage`, `suspension` | P C A |
| `matter:16` | Présence-sdb-3 | présence | Bain 3 | | P S |
| `matter:18` | Lumière SDB3 | lampe | Bain 3 | `on`, `brightness_pct`, `color_temp_k` | P L A |
| `matter:2` | Lampe de la chambre 1 | lampe | Chambre 1 | `on`, `brightness_pct`, `color_temp_k` | P L A |
| `matter:5` | BILRESA beige, bouton double | bouton | Bouton ch. 1 | | P |
| `matter:27` | Molette B1 | bouton | Molette B1 | | P |
| `matter:31` | Temperature-31 | climat | Chambre 1 | | P C A |
| `matter:20` | Thingy:53 Entrée | climat | Entrée | | P C S |
| `toshiba:Shorai-31` | Climatiseur de la chambre 1 | clim | Shorai-31 | `reglage`, `suspension` | P C A |
| `ble:<id>` | BTHome sensor E818 Unit # 01, capteur de mouvement | mouvement | Capteur E818 | | P S |
| `matter:6` | Lampe de la chambre 2, **intermittente** | lampe | Chambre 2 | `on`, `brightness_pct`, `color_temp_k` | P L |
| `matter:29` | Molette B3 (rouge), sans relevé | bouton | Molette B3 | | P |
| `matter:30` | Temperature-32 | climat | Chambre 2 | | P C A |
| `toshiba:Shorai-32` | Climatiseur de la chambre 2 | clim | Shorai-32 | `reglage`, `suspension` | P C A |
| `ble:<id>` | XIAO-DOOR 499C, capteur de porte de la chambre 2 | mouvement | Porte chambre 2 | | P S |
| `radar:6001a-01` | Radar 6001A-01 | présence | Chambre 1 | | S P Présence |
| `radar:6001b-01` | Radar 6001B-01 | présence | Chambre 1 | | S P Présence |

### Étage 4 et jardin

| Objet | Appareil | Genre | Court | Commande | Écrans |
|---|---|---|---|---|---|
| `lg:chauffe-eau` | Chauffe-eau LG | eau | Eau chaude | `manuel` (`{mode, duree_h}` ou `{mode: "AUTO"}`) ; durable : les réglages du programme | P C É A |
| `matter:24` | P4 | prise | P4 | `on` | P É |
| `matter:22` | P1 (terrasse) | prise | P1 | `on` | P É |
| `matter:34` | Temperature-ext, TIMMERFLOTTE | climat | Terrasse | | P C A |
| `tasmota:2` | Disjoncteur de la terrasse | prise | Départ 2 | `relais` (couper se confirme) | P É |
| `matter:23` | P2 (technique) | prise | P2 | `on` | P É |
| `bms:1` | BMS-360Ah | batterie | 360 Ah | | É P |
| `bms:2` | BMS-320Ah | batterie | 320 Ah | | É P |
| `bms:3` | BMS-620Ah | batterie | 620 Ah | | É P |
| `victron:smartshunt` | SmartShunt | batterie | Batterie | | É A P |
| `victron:mppt` | Les 6 chargeurs MPPT, ensemble | solaire | Chargeurs | | É |
| `victron:multiplus` | MultiPlus, réseau AC-1 | énergie | MultiPlus | | É |
| `victron:inverter-rs` | Inverter RS, réseau AC-2 | énergie | Inverter RS | | É |
| `energie:bilan` | Bilan : maison, soleil, production du jour | énergie | Bilan | | É A |
| `et112:7` | Compteur des micro-onduleurs | solaire | Micro-onduleurs | | É |
| `et112:8` | Compteur ET112-Maison | énergie | Compteur maison | | É |
| `et112:9` | Compteur ET112-AC2 | énergie | Compteur AC-2 | | É |
| `ats:chint` | Commutateur de sources | énergie | Commutateur | | É |
| `shelly:1` | Shelly des micro-onduleurs DEYE, 2 canaux | prise | DEYE | `canal1_relais`, `canal2_relais` (couper se confirme) | É |
| `deye:relais` | Règle de coupure des DEYE | énergie | Coupure DEYE | | É |
| `tasmota:1` | Disjoncteur de l'unité extérieure des climatiseurs | prise | Départ clim | `relais` (couper se confirme) | É |
| `tasmota:6` | Disjoncteur du chauffe-eau | prise | Départ LG | `relais` (couper se confirme) | É |
| `tasmota:3` | General | prise | Général | `relais` (couper se confirme) | É |
| `tasmota:4` | AC-4 | prise | AC-4 | `relais` (couper se confirme) | É |
| `tasmota:7` | DEYE | prise | DEYE (départ) | `relais` (couper se confirme) | É |
| `tasmota:5` | Disjoncteur sans nom choisi | prise | Départ 5 | `relais` (couper se confirme) | É |
| `tasmota:8` | Disjoncteur sans nom choisi | prise | Départ 8 | `relais` (couper se confirme) | É |
| `tasmota:9` | Disjoncteur sans nom choisi | prise | Départ 9 | `relais` (couper se confirme) | É |
| `tasmota:10` | Disjoncteur sans nom choisi | prise | Départ 10 | `relais` (couper se confirme) | É |
| `toshiba:budget` | Unité extérieure et budget de climatisation | énergie | Clim, total | par les réglages du programme | C É |
| `capteur:irradiance` | Capteur d'irradiance PRALRAN | solaire | Ensoleillement | | É A P |

### Extérieurs et sans lieu

| Objet | Appareil | Genre | Court | Commande | Écrans |
|---|---|---|---|---|---|
| `matter:14` | Présence-escalier-1 | présence | Escalier 1 | | S P |
| `matter:4` | Présence-escalier-2 | présence | Escalier 2 | | S P |
| `matter:17` | Présence-couloir-3 | présence | Escalier 3 | | S P |
| `musique:enceinte` | Enceinte | enceinte | Enceinte | `lecture`, `volume`, `piste`, `jouer`, `ensuite`, `ajouter`, `position`, `mode`, `favori`, `restaurer`, `aller`, `retirer`, `deplacer` | M A |

**Hors registre, affichés aussi** : les 5 champs solaires (§ 6), la température extérieure
(`D:/api/v1/venus/temperatures#/temperatures/[temp_type=Outdoor]/temp_c`), la porte du garage et la
gâche, les caméras et le portier, les 4 relais Bluetooth et les 4 routeurs Thread (écran Système).

**Un nouvel appareil** apparaît seul : il entre dans le registre de home-rules, donc dans le sujet
`registre` au relevé suivant, avec un genre déduit (§ 2) et sa zone. Rien à programmer.

---

## 5. Synthèse

Sujet `synthese` : tout ce que l'Accueil, les pastilles et le kiosque affichent. Les fonctions Rust
reprennent celles de `reference_calculs.py` (mêmes noms, mêmes seuils) et ses tests deviennent les
leurs.

### Titre, ton, phrase

- `titre` : fonction `titre(critiques, points, sources)`, avec `points` = longueur de `a_traiter`,
  `sources` = ceux de genre `source`.
- `ton` : `critique` s'il y a une alarme critique ; `attention` si un élément est de gravité `haute`
  ou `moyenne` ; sinon `calme`.
- `phrase` : fonction `phrase_energie`, suivie de « C’est le moment de lancer une machine. » si
  `energie.niveau = abondante`, entre 7 h et 21 h.

### Énergie (`synthese.energie`)

| Champ | Source ou calcul |
|---|---|
| `soleil_w` | `P:energie:bilan/solaire_w` |
| `maison_w` | `P:energie:bilan/maison_w` (MultiPlus + Inverter RS) |
| `batterie_w` | `P:victron:smartshunt/power_w` |
| `soc_pct` | `P:victron:smartshunt/soc_pct` |
| `soleil_jour_kwh` | `P:energie:bilan/rendement_jour_kwh` |
| `soleil_prevu_kwh` | `soleil_jour_kwh` + `production_restante` (P50 de `HR:/api/v1/plan/prevision?passe_h=48#/futur/pv/p50` jusqu'à minuit) |
| `maison_jour_kwh`, `charge_jour_kwh`, `decharge_jour_kwh` | agrégats du jour en cours (§ 7) |
| `pleine_ts`, `bas` | fonction `pleine_et_bas` sur `HR:/api/v1/plan/energie#/soc_pct` ; `null` si `emis_ts` a plus de 2 h |
| `niveau`, `niveau_detail` | fonction `disponible`, avec `P:victron:mppt/bridees` ; `null` sans plan |
| `flux`, `usages` | § 6 |
| `q` | la plus mauvaise qualité de `soleil_w`, `maison_w`, `batterie_w`, `soc_pct` |

`niveau` s'affiche « Abondante », « Suffisante », « À économiser ».

### Dehors

`D:/api/v1/venus/temperatures#/temperatures/[temp_type=Outdoor]/temp_c` et `humidity_percent`,
si `connected`. Sinon la plus basse des sondes extérieures des Shorai
(`P:toshiba:Shorai-32/outdoor_temp`), qualité `estimee`. Sinon `null`.

### À traiter (`a_traiter`)

| Genre | Condition | Gravité | Titre | Détail | Actions |
|---|---|---|---|---|---|
| `alarme` | alarme non acquittée (active ou revenue), sans sommeil ni masquage | `critical` → critique, `warning` → haute | description de la règle | étiquettes lisibles, puis « revenue à la normale » si `active = false` | `acquitter`, `sommeil` |
| `danger` | détecteur : `smoke`, `co` ou `leak` vrai (même s'il ne répond plus) ; `freeze` ; `device_fault` ou `end_of_life` | critique ; haute ; moyenne | « Fumée détectée », « Fuite d’eau détectée », « Gel détecté », « {appellation} : en panne » | « Cuisine, étage 3 · Sortez et appelez le 18 ou le 112. » | — |
| `source` | source amont muette depuis 2 min | haute | « home-rules ne répond plus » | « Dernières valeurs connues : 18:42. » | — |
| `pause` | automatisme en service mais `suspendu` ou en erreur ; automatisme `prioritaire` à l'arrêt ou en observation dont un objet n'est porté par aucun autre prioritaire en service ; unité Shorai avec `suspended = manual` | moyenne | « Chauffe-eau LG : automatisme en pause », « … en erreur » (nom coupé avant « : » ou « ( ») ; « Shorai-31 est en pause » | la raison amont ; « Il observe, sans commander. », « Il est à l’arrêt. », « Manuel, sans fin. » | `reprendre` pour une unité Shorai (`suspension` = `none`) et pour un automatisme de `[commandes] pausables` ; sinon aucune, le lien mène à la page de l'automatisme |
| `injoignable` | objet déjà vu, tous ses points `disponible = false` depuis 15 min (2 h si l'appareil dort : `sleepy`, ou capteur Bluetooth) et moins de 7 jours ; ni intermittent, ni masqué | basse ; moyenne si protégé ou détecteur (dont l'élément reste après 7 jours) | « {appellation} ne répond plus » | « Étage 3, Salle de bain » (l'âge s'affiche à droite) | `normal` |
| `pile` | `battery_pct` < 15 ou `battery_low` vrai | basse ; moyenne sous 5 % ou pour un détecteur | « {appellation} : pile à 14 % » | « À remplacer dans les prochains jours. » | — |
| `derive` | appareil qui s'écarte de son habitude (`HR:/api/v1/plan/prevision?passe_h=48#/derives`, moins de trois jours) | moyenne ; basse pour un capteur | « MPPT 290 (150/35) : à vérifier » | ce qui a changé, puis quoi faire | — ; le lien mène à Système |

- **Appellation** : nom court, précédé du genre s'il n'est que celui de la pièce (« Présence Bain 3 »).
- **Automatisme remplacé** : l'ancien reste `prioritaire` et à l'arrêt (`chauffe-eau-observation`,
  `shorai-decision`) ; ses objets sont servis par un autre, ce n'est pas une pause.
- **Alarme d'un BMS** : l'étiquette `bms_id=0x01` s'affiche « Batterie 360 Ah ».
- **Ordre** : gravité, puis le plus récent. L'interface montre 3 éléments et « et 2 autres ».
- **Fatigue d'alarme** : au-delà de 7 jours, un appareil injoignable quitte « À traiter » et reste
  dans Appareils › Injoignables. C'est le cas du boîtier du garage.
- **`normal`** (« C’est habituel pour cet appareil ») ajoute l'objet à la préférence `intermittents`.
- **`depuis`** d'un appareil injoignable : l'instant où le service l'a vu devenir indisponible, gardé
  en mémoire ; après un redémarrage, le plus récent `ts` de ses points.
- **Seuil de pile** : 15 %, celui de l'automatisme `piles-faibles`.
- **Un seul élément par appareil** : le plus grave. Une source muette masque les appareils qu'elle
  porte.
- Les avertissements propres aux BMS (`AlarmDetails`) n'entrent pas ici : écran Batteries.

### Conseil

`conseils` : tous ceux qui s'appliquent, dans cet ordre. L'écran montre le premier qui n'a pas été fermé ;
Confort met « aérer » d'abord. `lieu` : pièce concernée, sinon `null`.

| Ordre | Conseil (`genre`) | Fonction | Lot |
|---|---|---|---|
| 1 | `lave_linge` : partez maintenant, ou attendez {heure} | `conseil_lave_linge` avec `HR:/api/v1/plan/energie#/lave_linge` et `P:matter:3/power_w` | 1 |
| 2 | `aerer` : aérer assécherait {pièce} (ecrans/04-confort.md § 7) | humidité absolue dedans et dehors | 4 |

`pourquoi` (3 phrases au plus, montrées par « Pourquoi ? ») :
1. « Soleil prévu pendant la fenêtre : {moyenne de `pv_w`} en moyenne. »
2. « Batterie à {soc} % maintenant, {soc prévu à la fin de la fenêtre} % attendus à {heure}. »
3. « Calculé par le plan d’énergie de {heure de `emis_ts`}. »

`fin_ts` : fin de la fenêtre. Un conseil fermé d'un geste ne revient pas avant la fenêtre suivante
(mémoire du navigateur).

### Résumés

| Clé | Texte |
|---|---|
| `securite` | « Rien à signaler · » (ou « 2 points à regarder · » si `a_traiter` contient des éléments de l'écran Sécurité), puis « quelqu’un : cuisine 3, chambre 2 » si une présence est en cours, sinon « dernier passage 13:18, cuisine 3 » |
| `confort` | « 14,8 à 17,9 °C · deux pièces chauffées » : extrêmes des températures de pièce, nombre d'unités en marche en mode Chaud (« rafraîchies » en mode Froid), « aucune pièce chauffée » |
| `lumieres` | « Deux lampes allumées », « Aucune lampe allumée » ; « · une injoignable » hors intermittentes |
| `automatismes` | « 24 en service · prochain : préchauffage à 14:30 » : le plus proche, dans les 24 h, parmi les créneaux d'eau chaude et de préchauffage du plan et les déclencheurs `heure` (`a`, `jours` : 1 = lundi) des automatismes actifs qui n'ont pas de déclencheur `etat` (une surveillance n'est pas un rendez-vous) |

Nombres en toutes lettres jusqu'à dix, noms de pièce en minuscules dans une phrase.

### Pièces (`pieces`, une entrée par zone)

| Champ | Règle |
|---|---|
| `temperature_c`, `humidite_pct` | capteur de climat de la zone : `temperature_c` de `matter:31`, `30`, `34` ou `35` (qualité du point) ; sinon la sonde de l'unité Shorai (`P:toshiba:Shorai-33/current_temp`, qualité `estimee`) ; sinon `null`. **Jamais** la température d'un capteur de porte ni d'un objet de `[maison] hors_piece` (Thingy:53) |
| `presence` | un capteur de présence de la zone est à vrai ; `null` sans capteur joignable |
| `dernier_passage` | dernier passage à faux d'un capteur de présence |
| `lumiere` | une lampe joignable allumée : `froide` si > 4 500 K ou teinte bleue (180–270°), sinon `chaude` ; `eteinte` ; `null` sans lampe joignable |
| `clim` | unité en marche : `chauffe` (Chaud), `refroidit` (Froid, Sec) ; `arret` ; `null` sans unité |
| `icone`, `texte` | premier qui existe : eau chaude (`droplets`, « 52 ° ») ; batterie, zone technique (`battery-charging`, « 94 % ») ; irradiance (`sun`, « 540 W/m² ») ; lave-linge (`washing-machine`, « Prêt », « En marche ») ; froid (`refrigerator`, « 47 W ») ; prise (`plug`, « 0 W ») ; porte (`door-closed`, heure du dernier mouvement) |
| `vide` | aucun objet dans la zone |

---

## 6. Flux, usages, champs solaires

### Flux

Fonction `flux(soleil, maison, batterie)`. Le soleil sert d'abord la maison, le reste va à la
batterie ; ce que le soleil ne couvre pas vient de la batterie ; l'écart est « pertes » (onduleurs,
chargeurs, décalage des relevés). La maison est 100 % hors réseau : il n'existe pas d'autre source.

### Usages

| Usage | Puissance | Énergie du jour |
|---|---|---|
| `eau` | `P:lg:chauffe-eau/power_w` | agrégat `eau_kwh` |
| `clim` | `P:toshiba:budget/power_w` | `clim_kwh` |
| `electro` | somme de `power_w` de `matter:3`, `21`, `32` et `33` (`[maison.energie] electro`) | `electro_kwh` |
| `froid` | somme de `power_w` de `matter:8` et `25` (`[maison.energie] froid`) | `froid_kwh` |
| `autres` | maison − somme des quatre, jamais sous 0 | `autres_kwh` |

Une prise absente ou périmée compte pour 0 et rend l'usage `estimee`. Les cinq usages sont toujours
présents, dans cet ordre.

### Réseaux et départs

La maison a deux réseaux de sortie, à ne jamais additionner avec les usages (ce sont les mêmes
watts, vus autrement) :

| Réseau | Onduleur | Départs mesurés |
|---|---|---|
| AC-1 | MultiPlus | climatisation (tasmota 1), Général (3), AC-4 (4), eau chaude (6) |
| AC-2 | Inverter RS | terrasse (2), 5, 8, 9, 10, et les DEYE (7) |

« Non mesuré » d'un réseau = puissance de l'onduleur − somme de ses départs, jamais sous 0. Sur AC-2, le
départ des DEYE produit au lieu de consommer : sa puissance s'ajoute. Le service l'ajoute à
`reseaux.departs` (`reste:1`, `reste:2`, qualité `estimee`).
`tasmota:1` et `tasmota:6` ne servent qu'à couper et remettre le départ : leur puissance est la même
que celle de `toshiba:budget` et de `lg:chauffe-eau`, seuls comptés dans les usages.

### Champs solaires (`[maison.champs]`)

| Chargeur | Nom | Orientation | Pente | Panneaux | Crête | Maximum attendu |
|---|---|---|---|---|---|---|
| 273 | Est-sud-est | 106° | 18° | 9 | 5 580 Wc | 5 130 W |
| 288 | Sud, pente forte | 180° | 33° | 6 | 3 720 Wc | 3 780 W |
| 290 | Sud, à plat A | 180° | 10° | | 1 470 Wc | 1 890 W |
| 291 | Sud, à plat B | 180° | 10° | | 1 470 Wc | 1 890 W |
| 292 | Sud, à plat C | 180° | 10° | | 1 470 Wc | 1 890 W |

Le chargeur 289 n'a pas de panneaux : il est exclu des écrans. Les micro-onduleurs DEYE
(2 × 2 000 W) sont à part : `P:et112:7/power_w`. Orientation en degrés de boussole ; le planificateur
compte depuis le sud, l'est en négatif (`-74` pour le 273).

---

## 7. Agrégats journaliers

Calculés par `energie.rs`, gardés dans `energie_jour` (01 § 9). `D` = durée du jour en secondes ;
chaque requête s'évalue à minuit local du lendemain (`time=`). Requêtes validées sur la maison.

| Clé | Requête ou calcul | Qualité |
|---|---|---|
| `pv_kwh` | `max_over_time(solar_yield_kwh[Ds])` | mesurée |
| `maison_kwh` | `avg_over_time(house_power_w[Ds])` × D / 3 600 000 | mesurée |
| `charge_kwh` | `avg_over_time(clamp_min(venus_shunt_power_w,0)[Ds:60s])` × D / 3 600 000 | mesurée |
| `decharge_kwh` | −`avg_over_time(clamp_max(venus_shunt_power_w,0)[Ds:60s])` × D / 3 600 000 | mesurée |
| `eau_kwh` | `increase(tasmota_energy_total_kwh{id="6"}[Ds])` | mesurée |
| `clim_kwh` | `increase(tasmota_energy_total_kwh{id="1"}[Ds])` | mesurée |
| `electro_kwh` | différences de `energy_kwh` de `matter:3`, `21`, `32` et `33` (`33` depuis le 01/01/2027) | mesurée |
| `froid_kwh` | différences de `energy_kwh` de `matter:8` et `matter:25` | mesurée |
| `autres_kwh` | `maison_kwh` − les quatre usages (absent = 0), jamais sous 0 | estimée |
| `micro_kwh` | `avg_over_time(pvinv_power_w[Ds])` × D / 3 600 000 | mesurée |
| `champ:273_kwh` … | `max_over_time(venus_mppt_yield_today_kwh{instance="273"}[Ds])`, pour 273, 288, 290, 291, 292 | mesurée |
| `obj:matter:3_kwh` … | différences de `energy_kwh`, pour matter 3, 8, 21, 22, 23, 24, 25, 32, 33 (`[maison.energie] prises`) | mesurée |
| `obj:tasmota:3_kwh` … | `increase(tasmota_energy_total_kwh{id="3"}[Ds])`, pour tasmota 2 à 5 et 7 à 10 | mesurée |
| `perdu_kwh` | `HR:/api/v1/plan/ombre?jours=14#/jours`, jour voulu, `energie.ecrete_estime_kwh` | estimée |
| `note_prevu_kwh`, `note_reel_kwh`, `note_quarts` | `HR:/api/v1/plan/qualite?jours=14#/notes`, `serie = "pv"` | estimée |
| `soc_min_pct`, `soc_max_pct` | `min_over_time` et `max_over_time` de `venus_shunt_soc_percent[Ds]` | mesurée |
| `ext_min_c`, `ext_max_c` | `min_over_time` et `max_over_time` de `venus_temp_c[Ds]` | mesurée |
| `pointe_w` | `max_over_time(house_power_w[Ds])` | mesurée |
| `talon_w` | `quantile_over_time(0.05,house_power_w[Ds])` | estimée |
| `ensoleillement_kwh_m2` | `avg_over_time(irradiance_wm2[Ds])` × D / 3 600 000 | mesurée |

**Différences de compteur Matter** : `HR:/api/historique?objet=matter:3&cle=energy_kwh` avec
`debut`, `fin` et `limite=20000` ; dernière valeur connue avant minuit, puis somme des hausses.
Fonction `delta_matter` de référence.

**Compteur qui baisse** (Matter et Tasmota) : après une coupure de courant, il repart de sa dernière sauvegarde, un
peu plus bas (285,43 → 285,40) ; rien n'est ajouté, l'énergie est déjà comptée. Une chute de plus de moitié est une
remise à zéro : la nouvelle valeur compte. `increase` prend toute baisse pour une remise à zéro : un jour où
`max(resets(tasmota_energy_total_kwh[Ds]))` dépasse 0, les compteurs Tasmota se lisent sur leur courbe à la minute
(`query_range`) avec cette règle. Fonction `hausse` de référence.

**`note_*`** compare la prévision de la veille au réel **sur les seuls quarts d'heure de jour sans
bridage** : les deux nombres vont ensemble, et jamais avec `pv_kwh`.

**Jour relevé en partie** (coupure de l'historique) : les moyennes s'étendent à la journée entière. Le
22/12/2026 n'a que 15 h de relevé : 18,0 kWh pour la maison, 11,5 réellement mesurés.

**Le jour du calcul** : `perdu_kwh` et `note_*` sont prêts quelques minutes après minuit ; s'ils
manquent à 00:05, ils sont redemandés à 01:00 et à 06:00.

**Valeurs de référence** (`--jour`, à 1 % près) :

| Clé | 24/12/2026 | 26/12/2026 |
|---|---|---|
| `pv_kwh` / `maison_kwh` | 22,47 / 19,59 | 27,76 / 21,09 |
| `charge_kwh` / `decharge_kwh` | 12,86 / 13,43 | 17,40 / 14,47 |
| `eau_kwh` / `clim_kwh` | 3,20 / 11,52 | 4,61 / 11,68 |
| `electro_kwh` / `froid_kwh` / `autres_kwh` | — / — / 4,88 | 0,81 / 0,55 / 3,44 |
| `soc_min_pct` / `soc_max_pct` | 77,5 / 94,5 | 79,2 / 99,7 |
| `ext_min_c` / `ext_max_c` | 5,2 / 14,7 | 8,3 / 15,4 |

**Grandeurs déduites à l'affichage** :

| Libellé | Calcul |
|---|---|
| Autonomie solaire | `min(1, pv_kwh / maison_kwh)` ; sur une période, sommes d'abord ; si le réseau a servi, 1 − sa part |
| Origine de la consommation | direct = `pv_kwh` − `charge_kwh`, batterie = `decharge_kwh`, réseau = `reseau_kwh` (0 si absent) ; parts de leur somme × `maison_kwh`. La somme compte aussi les pertes des convertisseurs : les parts sont justes, les kWh ramenés à la consommation |
| Moyenne par mois | total / jours relevés × 365 / 12 ; muette avant 28 jours |
| Équivalent sur le réseau | `maison_kwh` × 0,40 €/kWh (`HR:/api/v1/plan/energie#/parametres/eur_kwh`), qualité `estimee` |
| Part d'un usage | `usage_kwh / maison_kwh` |
| Écart à la période précédente | même nombre de jours, même rang ; muet si moins de la moitié des jours existe |

### 7 bis. Jours repris, du 17/12/2025 au 21/12/2026

365 jours ajoutés une fois par `scripts/importer-energie-passee.py`, qui ne modifie jamais un jour portant déjà une
mesure. Deux sources : l'ancien historique (`metrics-jusqu-au-20261220.redb`, dès le 30/04/2026), résumé par heure
avec `exporter-heures` (crates/metrics-store), et Victron VRM (`/installations/{id}/stats`, `kwh` et `bs`, par heure),
lu avec un jeton posé dans un fichier du Pi5. Un jour va de minuit à minuit, heure de Paris.

| Clé | Source, dans l'ordre |
|---|---|
| `pv_kwh`, `charge_kwh`, `decharge_kwh` | VRM si le jour y est entier (20 h), sinon la plus grande des deux mesures. Micro-onduleurs compris |
| `maison_kwh` | `house_power_w` (dès le 04/12/2026) ; compteur ET112 de la maison (dès le 30/04/2026) ; sinon VRM, pertes des convertisseurs comprises : 10 à 12 % de plus |
| `conso_vrm_jours` | 1 quand `maison_kwh` vient de VRM ; sa somme sur un mois est un nombre de jours |
| `reseau_kwh` | VRM : réseau vers la maison et vers la batterie. Le réseau n'a plus servi depuis avril 2026 |
| `eau_kwh`, `clim_kwh`, `obj:tasmota:*` | compteurs Tasmota ; une petite baisse est une reprise après coupure, une chute de plus de moitié une remise à zéro |
| `sans_detail_kwh` | `maison_kwh` − eau − clim : ces jours n'ont ni `electro_kwh`, ni `froid_kwh`, ni `autres_kwh` |
| `soc_min_pct`, `soc_max_pct` | VRM, sinon le SmartShunt |
| `micro_kwh`, `champ:*`, `ext_*`, `pointe_w`, `ensoleillement_kwh_m2` | ancien historique, jours d'au moins 20 h ; absents avant le 30/04/2026 |

Absents : 22 décembre 2025, 29 juillet au 1er août 2026 (ni VRM ni l'ancien historique n'ont de production).

Retirer les jours repris : effacer de `energie_jour` les lignes dont `jour` est avant le 22/12/2026, service arrêté.

Refaire la reprise (sans `--ecrire`, le programme affiche seulement les mois) :

```
exporter-heures <copie.redb> solar_yield_kwh house_power_w venus_shunt_energy_in_kwh venus_shunt_energy_out_kwh \
  venus_shunt_soc_percent pvinv_power_w venus_mppt_yield_today_kwh et112_energy_import_wh \
  tasmota_energy_total_kwh venus_temp_c irradiance_wm2 > heures.tsv
sudo python3 importer-energie-passee.py --base /var/lib/santuario-maison/maison.db --heures heures.tsv --jeton <fichier>
```

---

## 8. D'où vient chaque champ, sujet par sujet

### `registre`

| Champ | Source |
|---|---|
| `etages` | `HR:/api/lieux#/etages` |
| `zones` | `HR:/api/lieux#/zones` ; `exterieur` = `genre` vaut `exterieur` ; `court` : § 3 |
| `objets[]` | `HR:/api/objets`, un élément par objet ; `lieu` : `HR:/api/lieux#/affectations` |
| `objets[].genre` | table du § 2 |
| `objets[].points[]` | `HR:/api/v1/socle/registre#/points`, groupés par `objet` ; `nom` = partie après « · » ; `actions` = `commande.actions` |
| `points[].min`, `max` | `brightness_pct` 1 à 100 ; `color_temp_k` : 1 000 000 / `D:/api/v1/matter#/nodes/[node_id=2]/values/ct_max_mireds` et 1 000 000 / `D:/api/v1/matter#/nodes/[node_id=2]/values/ct_min_mireds` ; `target_temp` 17 à 30 ; `volume` 0 à `P:musique:enceinte/volume_max` |
| `points[].historique` | `serie` si `source.serie` existe ; `evenements` pour `matter:*`, `ble:*`, `toshiba:*/temp_piece_c`, `musique:enceinte/lecture` ; sinon `null` |
| `objets[].protege` | configuration `[commandes] proteges` **ou** `protege` amont |
| `objets[].intermittent`, `masque` | configuration, puis préférences |
| `objets[].hors_piece` | capteur posé ailleurs que dans la pièce de son lieu (`[maison] hors_piece`) : sa mesure ne vaut pas pour elle |
| `objets[].page` | `:8092/#/appareils?appareil=<id>`, identifiant encodé ; la page y ajoute son propre hôte |

### `points`

`HR:/api/v1/socle/valeurs#/valeurs`, un élément par point : `v` = `valeur`, `q` = `qualite`, `ts`,
`d` = `disponible`. Pour un point à deux états et à jour, `ts` est l'instant du dernier **changement** vu par
le service (l'amont date le dernier message) ; au démarrage, celui du dernier message. Booléens numériques convertis (§ 1), points de bruit écartés (01 § 6).

### `ruban`

| Champ | Source |
|---|---|
| `passe.*` | `HR:/api/v1/plan/prevision?passe_h=48#/passe/ts`, `pv_reel`, `conso_reel`, `soc` |
| `passe.soleil_prevu_w` | `HR:/api/v1/plan/prevision?passe_h=48#/passe/pv_veille/p50` : prévision faite la veille |
| `futur.ts`, `soleil_w`, `soleil_bas_w`, `soleil_haut_w` | `HR:/api/v1/plan/prevision?passe_h=48#/futur/ts`, `pv.p50`, `pv.p10`, `pv.p90` |
| `futur.maison_w` | `HR:/api/v1/plan/energie#/conso_w` + `HR:/api/v1/plan/energie#/chauffe_w` (`conso_w` ne contient pas le chauffe-eau) |
| `futur.soc_pct` | `HR:/api/v1/plan/energie#/soc_pct`, même `ts` |
| `blocs`, eau, passé | `query_range` de `avg_over_time(tasmota_power_w{id="6"}[900s])`, pas 900 s : quarts ≥ 150 W, réunis s'ils se suivent |
| `blocs`, eau, prévu | quarts de `chauffe_w` > 0, réunis : `[premier ts − 900, dernier ts[` |
| `blocs`, lave-linge, passé | `HR:/api/historique?objet=matter:3&cle=power_w` : au moins 10 W, trous de moins de 10 min réunis, durée de 5 min au moins |
| `blocs`, lave-linge, prévu | première fenêtre de `HR:/api/v1/plan/energie#/lave_linge` qui n'est pas passée |
| `blocs`, clim, prévu | `HR:/api/v1/plan/energie#/shorai` |

**Jour passé** (`GET /api/v1/maison/ruban?jour=`) : mêmes champs, `futur` vide ; `passe` vient de
`avg_over_time` sur 900 s de `solar_total_w` et `house_power_w`, et de `venus_shunt_soc_percent`,
évalués à la fin de chaque quart ; `soleil_prevu_w` du planificateur (`passe_h` jusqu'au jour voulu ;
`null` avant sa mise en service).

`noms` : eau « Eau chaude », « Eau » ; lave-linge passé « Lave-linge », « Linge », prévu
« Lave-linge conseillé », « Lave-linge », « Linge » ; clim « Préchauffage », « Chauffer », « Clim ».

### `alarmes`

`D:/api/v1/alerts/etat#/resume` et `D:/api/v1/alerts/etat#/alarmes`. `gravite` : § 2 ; `depuis` =
`depuis_ms` ; `origine` = `BMS` ou `Mesures`. `mesure` : la valeur dans l'unité de la règle (« 84 mV »),
d'après `D:/api/v1/alerts/rules` (`expr` ou `condition.unit`), relu toutes les 10 min. `sujet` : l'appareil que
les étiquettes désignent (« Batterie 360 Ah »), à défaut les étiquettes ; `objet` : son identifiant. Liste triée :
gravité, puis la plus récente. `resume.revenues` : revenues à la normale sans avoir été vues ; `resume.silences` :
silences actifs ; `valeur` : la mesure brute, montrée quand la règle ne dit pas son unité ; `fois` : nombre de
déclenchements. `instance` est transmise telle quelle : il faut la
rendre à l'identique pour acquitter.

### `batteries`

| Champ | Source |
|---|---|
| `soc_pct`, `tension_v`, `courant_a`, `puissance_w` | `P:victron:smartshunt/soc_pct`, `P:victron:smartshunt/voltage_v`, `P:victron:smartshunt/current_a`, `P:victron:smartshunt/power_w` |
| `autonomie_min` | `P:victron:smartshunt/time_to_go_s` / 60 ; `null` en charge |
| `capacite_wh`, `reserve_pct` | configuration ; contrôlées au démarrage avec `HR:/api/v1/plan/energie#/parametres/capacite_wh` et `HR:/api/v1/plan/energie#/parametres/reserve_pct` (écart : avertissement au journal) |
| `packs[].nom`, `court` | `D:/api/v1/bms/1/status#/Name` ; « 360 Ah » |
| `packs[].capacite_ah`, `reste_ah` | `D:/api/v1/bms/1/status#/InstalledCapacity`, `D:/api/v1/bms/1/status#/Capacity` |
| `packs[].soc_pct`, `soh_pct`, `cycles` | `D:/api/v1/bms/1/status#/Soc`, `D:/api/v1/bms/1/status#/Soh`, `D:/api/v1/bms/1/status#/History/ChargeCycles` |
| `packs[].tension_v`, `courant_a`, `puissance_w` | `D:/api/v1/bms/1/status#/Dc/Voltage`, `D:/api/v1/bms/1/status#/Dc/Current`, `D:/api/v1/bms/1/status#/Dc/Power` |
| `packs[].temp_min_c`, `temp_max_c`, `temp_mos_c` | `D:/api/v1/bms/1/status#/System/MinCellTemperature`, `D:/api/v1/bms/1/status#/System/MaxCellTemperature`, `D:/api/v1/bms/1/status#/System/MOSTemperature` |
| `packs[].cellules_v` | `D:/api/v1/bms/1/status#/Voltages/Cell1` … `Cell16`, **dans l'ordre des numéros** (l'objet JSON est trié en texte : Cell1, Cell10, Cell11…) |
| `packs[].cellule_min`, `cellule_max` | `D:/api/v1/bms/1/status#/System/MinVoltageCellId`, `D:/api/v1/bms/1/status#/System/MaxVoltageCellId` (« C10 » → 10) |
| `packs[].ecart_mv` | (`D:/api/v1/bms/1/status#/System/MaxCellVoltage` − `D:/api/v1/bms/1/status#/System/MinCellVoltage`) × 1 000 |
| `packs[].equilibrage`, `charge_autorisee`, `decharge_autorisee` | `D:/api/v1/bms/1/status#/Balancing`, `D:/api/v1/bms/1/status#/Io/AllowToCharge`, `D:/api/v1/bms/1/status#/Io/AllowToDischarge` |
| `packs[].reste_bms_ah` | reste d'après le BMS ; montré quand il s'écarte du calcul |
| `packs[].cellules_equilibrees` | numéros des cellules en équilibrage |
| `reelle`, `packs[].reelle` | `HR:/api/v1/plan/prevision?passe_h=48#/batteries` : charge recomptée par le planificateur, `marge` en points ; `null` sans elle, si sa marge dépasse 15 points, ou après deux heures sans nouvelle |
| `packs[].usure`, `packs[].faible` | `HR:/api/v1/plan/prevision?passe_h=48#/batteries` : usure depuis les premières mesures (`comparable_des` tant que le recul manque), cellule la plus basse et son écart (mV) |
| `packs[].alertes` | `D:/api/v1/bms/1/status#/AlarmDetails`, `Level` ≥ 1 |
| `packs[].ts` | `D:/api/v1/bms/1/status#/timestamp` ; `perimee` au-delà de 60 s |

### `solaire`

| Champ | Source |
|---|---|
| `total_w`, `mppt_w`, `micro_w` | `P:energie:bilan/solaire_w`, `P:energie:bilan/mppt_w`, `P:energie:bilan/micro_onduleurs_w` |
| `irradiance_wm2`, `bridees`, `jour_kwh` | `P:capteur:irradiance/irradiance_wm2`, `P:victron:mppt/bridees`, `P:energie:bilan/rendement_jour_kwh` |
| `prevu_kwh` | `synthese.energie.soleil_prevu_kwh` |
| `demain` | sommes de P50, P10 et P90 sur les 96 quarts de demain |
| `chargeurs[]` | `D:/api/v1/venus/mppt#/mppts/[instance=273]/power_w`, `yield_today_kwh`, `max_power_today_w`, `pv_voltage_v`, `dc_current_a`, `state` |
| `chargeurs[].nom`, `crete_w`, `azimut`, `inclinaison` | § 6 |

### `reseaux`

| Champ | Source |
|---|---|
| `ac1` | `D:/api/v1/venus/inverter#/inverter/ac_output_power_w`, `ac_output_voltage_v`, `ac_output_current_a`, `ac_out_frequency_hz`, `state` ; `defaut` toujours `null` (non transmis en amont) |
| `ac2` | `D:/api/v1/venus/inverter-rs#/inverter_rs/ac_output_power_w`, mêmes champs ; `defaut` : première alarme non nulle de `D:/api/v1/venus/inverter-rs#/inverter_rs/alarms` |
| `ats.source`, `defaut` | `D:/api/v1/ats/status#/data/active_source`, `D:/api/v1/ats/status#/data/fault` (« None » → `null`) |
| `ats.fermes`, `tensions_v`, `bascules` | `D:/api/v1/ats/status#/data/sw1_closed` et `sw2_closed`, `v1a` et `v2a`, `cnt1` et `cnt2` |
| `compteurs[]` | `D:/api/v1/et112#/et112/[mqtt_index=8]/snapshot/power_w`, `voltage_v`, `current_a`, `energy_import_wh` et `energy_export_wh` / 1 000, `frequence_hz`, `apparente_va` ; `facteur` calculé (§ 11) |
| `departs[]` | `D:/api/v1/tasmota#/tasmota/[id=3]/snapshot/power_w`, `energy_today_kwh`, `power_on`, `tension_v`, `courant_a`, `apparente_va`, `facteur`, `hier_kwh`, `total_kwh` (`null` pour `reste:*`) ; `reseau` d'après `network` |
| `micro.en_service` | `EM:/api/rules-status#/deye/on` |
| `micro.coupee_par` | `on` vrai → `null` ; `mppt_full` → « batterie pleine » ; sinon « fréquence » |
| `micro.frequence_hz`, `seuil_hz` | `EM:/api/rules-status#/deye/freq_hz`, `EM:/api/rules-status#/deye/reglages/en_service/freq_high_hz` |
| `micro.canaux[]` | DEYE-1 : `D:/api/v1/shelly#/shelly/[id=1]/snapshot/channel_1/power_w` ; DEYE-2 : `D:/api/v1/shelly#/shelly/[id=1]/snapshot/channel_0/power_w` ; `ferme` = `output` ; `tension_v`, `courant_a`, `total_kwh` |

### `plan`

`HR:/api/v1/plan/energie`, tableaux de 192 quarts d'heure : `soleil_w` = `pv_w`, `maison_w` =
`conso_w` + `chauffe_w`, `batterie_w`, `soc_pct`, `perdu_w` = `ecrete_w`, `chauffe_w`, `etat` (§ 2).

| Champ | Source |
|---|---|
| `chauffe` | quarts de `chauffe_w` > 0, réunis |
| `lave_linge`, `prechauffage` | `HR:/api/v1/plan/energie#/lave_linge`, `HR:/api/v1/plan/energie#/shorai` ; `economise_wh` = `ecretage_evite_wh` |
| `resume.*` | `HR:/api/v1/plan/energie#/resume/soc_min_pct`, `ecrete_kwh`, `chauffe_kwh`, `cout_eur`, `sous_reserve` ; `eur_kwh` = `HR:/api/v1/plan/energie#/parametres/eur_kwh` ; `soc_min_ts` = premier `ts` où le SOC est au minimum |
| `jours[]` | aujourd'hui (réel puis prévu) et demain ; le surlendemain est incomplet, exclu |

`cout_eur` est un indicateur interne du planificateur (usure et soleil sans emploi) : il ne s'affiche
que dans « Détails », jamais comme une dépense.

### `clim`

Exemple pour Shorai-31, à répéter pour chaque unité.

| Champ | Source |
|---|---|
| `en_ligne` | `D:/api/v1/toshiba#/units/[node=Shorai-31]/availability` vaut `online` |
| `marche`, `mode`, `consigne_c`, `unite_c` | `D:/api/v1/toshiba#/units/[node=Shorai-31]/state/power`, `mode`, `target_temp`, `current_temp` |
| `preset`, `niveau_pct`, `ventilation`, `balayage`, `autonettoyage` | `D:/api/v1/toshiba#/units/[node=Shorai-31]/state/preset`, `pwr_level`, `fan`, `swing`, `self_clean` |
| `piece_c`, `piece_source` | capteur de climat de la même zone (« Temperature-31 ») ; sinon `D:/api/v1/toshiba/rules#/status/units/Shorai-31/room_temp_c` et `room_src` ; `piece_source` nul : la mesure vient de la sonde de l'unité |
| `exterieur_c` | § 5, Dehors |
| `prevues` | `pieces` de la prévision du planificateur, celles qui ont 24 h annoncées |
| `chauffage` | `chauffage` de la prévision du planificateur : puissance de chaque pièce par heure, heures occupées, gains ; nul sans plan |
| `regle.pilotage` | `D:/api/v1/toshiba/rules#/config/units/Shorai-31/mode` : `auto` → `auto`, `observe` → `observation`, `manual` → `manuel` |
| `regle.texte`, `jusqua` | `D:/api/v1/toshiba/rules#/status/units/Shorai-31/decision`, `D:/api/v1/toshiba/rules#/status/units/Shorai-31/until` |
| `regle.suspendue`, `delestee` | `D:/api/v1/toshiba/rules#/status/units/Shorai-31/suspended`, `D:/api/v1/toshiba/rules#/status/units/Shorai-31/shed` |
| `regle.relance_sous_c`, `arret_a_c`, `priorite` | créneau en cours (`slots`, le dernier dont `at` ≤ heure, sinon le dernier de la liste) : `temp_low`, `temp_high` ; `D:/api/v1/toshiba/rules#/config/units/Shorai-31/priority` |
| `budget.puissance_w`, `moyenne_w` | `D:/api/v1/toshiba/rules#/status/power_w`, `D:/api/v1/toshiba/rules#/status/avg15_w` |
| `budget.budget_w`, `depart_sous_w` | `D:/api/v1/toshiba/rules#/config/budget_w`, `D:/api/v1/toshiba/rules#/config/start_below_w` |
| `budget.attente_s`, `decision`, `saison` | `D:/api/v1/toshiba/rules#/status/settle_left_s`, `D:/api/v1/toshiba/rules#/status/budget/decision`, `D:/api/v1/toshiba/rules#/status/season` |

`regle.texte` retire le nom du programme entre parenthèses à la fin (« (shorai-31-programme) »).

### `eau`

| Champ | Source |
|---|---|
| `temperature_c`, `cible_c`, `mode` | `EM:/api/rules-status#/water_heater/current_temp_c`, `target_temp_c`, `mode` |
| `puissance_w`, `jour_kwh`, `relais_ferme` | `P:lg:chauffe-eau/power_w`, `P:lg:chauffe-eau/energie_jour_kwh`, `P:lg:chauffe-eau/relais` |
| `raison` (phrase du § 2, prête à afficher ; `créneau du plan` : « C’est le moment choisi par le plan. »), `repli` | `EM:/api/rules-status#/water_heater/rule/reason` ; `EM:/api/rules-status#/water_heater/rule/fallback` non nul |
| `soc_min_pct`, `irradiance_min_wm2`, `plafond_c` | `EM:/api/rules-status#/water_heater/soc_min_pct`, `EM:/api/rules-status#/water_heater/irradiance_min_wm2`, `EM:/api/rules-status#/water_heater/temp_max_c` |
| `manuel` | `EM:/api/rules-status#/water_heater/rule/manuel` : `mode` et `jusqua` ; `null` sans mode manuel |
| `prochain` | premier créneau de `plan.chauffe` qui n'est pas fini ; `null` si le plan a plus de 2 h |
| `lu_ts` | `EM:/api/rules-status#/water_heater/last_read_ts` |
| `q` | `perimee` si `EM:/api/rules-status#/water_heater/last_read_ts` a plus de 25 min (LG est relu toutes les 10 min) |

### `automatismes`

`HR:/api/automatismes#/automatismes` : `erreur` = `derniere_erreur`, `dernier` = `dernier_ms`,
`brouillon` = `brouillon` non nul et `etat` = `observation`, `objets` = valeurs de l'objet `objets`, `reglages` = `id` dans
`[commandes] reglables`, `pausable` = `id` dans `[commandes] pausables` et jamais un prioritaire. `nom`, `phrase` et
`pause` viennent de `[maison.automatismes]` ; `prochain`, des déclencheurs `heure` s'il est `actif` et non suspendu ; `theme`, du genre des `objets` (ecrans/09-automatismes.md § 1). Les
réglages et le journal sont lus à l'ouverture d'une feuille.

### `musique`

`HR:/musique/api/v1/musique/lecteur` : `etat`, `volume`, `volume_max`, `titre.*` (`pochette` : une
image existe ; `qualite` : « YouTube Music », ou format, bits et fréquence du fichier), `position_ms`, `duree_ms`, `aleatoire`, `repetition`, `piste` (rang dans la file ; `null`
quand la source n'est pas la file), `a_restaurer`. `position_ts` : heure de
`position_ms`, en lecture seulement ; la page affiche `position_ms + maintenant − position_ts` et se
recale à chaque message. `etat` amont « arrêt » et « chargement » : `arret` et `lecture`.

### `acces`

Abonnements `santuario/remootio/garage/state`, `santuario/remootio/garage/availability`,
`santuario/remootio/bridge/availability`. `injoignable` si l'un des deux « availability » n'est pas
`online` ; `inconnu` tant que le boîtier n'a rien dit ; sinon `pret`. `dernier` : `ts` du dernier état reçu.
Un seul boîtier tient la porte et la gâche. La position de la porte n'est pas mesurée : l'écran ne dit jamais « ouverte »
ou « fermée ». `commande` reste faux (05-cameras-portier.md § 6).

### `systeme`

| Champ | Source |
|---|---|
| `pi5.nvme_pct` | `D:/api/v1/monitor/status#/monitor/disks` : entrée `/mnt/nvme` ; nul si le disque n'est pas monté |
| `pi5.cpu_pct`, `cpu_c`, `memoire_pct`, `disque_pct` | `D:/api/v1/monitor/status#/monitor/cpu_percent`, `D:/api/v1/monitor/status#/monitor/cpu_temp_c`, `D:/api/v1/monitor/status#/monitor/memory_percent`, `D:/api/v1/monitor/status#/monitor/disk_percent` |
| `pi5.charge`, `depuis_s` | `D:/api/v1/monitor/status#/monitor/load_avg`, `D:/api/v1/monitor/status#/monitor/uptime_secs` |
| `services[]` | `etat` et `vu_ts`, d'après la preuve de chaque service (ecrans/11-systeme.md § 2) : nos relevés (01 § 6), `D:/api/v1/monitor/status#/monitor/services`, `D:/api/v1/monitor/status#/monitor/network_services`, `HR:/api/v1/plan/energie#/emis_ts`, `HR:/api/v1/socle/evenements?limite=1` |
| `radio[]`, Matter | `D:/api/v1/matter#/gateway/status` ; « 25 appareils sur 30 » : `D:/api/v1/matter#/gateway/stats/available`, `D:/api/v1/matter#/gateway/stats/nodes` |
| `radio[]`, Thread | `D:/api/v1/matter#/otbr` : `name`, `location`, `online`, `last_ok` ; **jamais** `host` ni `ext_address` |
| `radio[]`, Bluetooth | `D:/api/v1/ble#/gateway/status`, `D:/api/v1/ble#/relays` : `name`, `status`, `updated_at`, `wifi_rssi` ; **jamais** `ip` |
| `appareils[]` | `HR:/api/v1/plan/prevision?passe_h=48#/derives` : appareils comparés à leur habitude, ceux qui s'écartent d'abord ; vide après trois jours sans nouvelle (ecrans/11-systeme.md § 5) |
| `sauvegardes` | `null` si `[sauvegardes] copies` est vide ; `monte` ; `liste[]` : `copies[]` (`ts`, `octets`, la plus récente d'abord) d'après les noms des fichiers du NVMe, `garder` et `max`, `en_cours`, `echec` d'après `etat.json` du lanceur, `retard` ; `libre_octets` du NVMe (ecrans/11-systeme.md § 3) |
| `phrase` | ecrans/11-systeme.md § 1 |

### `cameras`

05-cameras-portier.md § 4.

### `meteo`

OpenWeatherMap (ecrans/14-meteo.md § 2) : toujours une estimation, jamais une mesure de la maison. `ciel` vient du code du temps
(2xx orage, 3xx bruine, 5xx pluie, 6xx neige, 7xx brume, 800 clair, 801 et 802 éclaircies, 803 et 804 couvert), `nuit` de la
lettre de l'icône. Vent en km/h (la source donne des m/s).

### `radars`

`R:/api/v1/radars` (contrib/radars/README.md), à deux champs près : `lieu` est la pièce rangée chez
home-rules (`/api/lieux`, table `affectations`, objet `radar:<id>`), et `nom` celui de cet objet s'il le connaît. `presence` et `personnes` valent `null` quand le radar se tait,
et relais muet : tous les radars passent à `muet`, sans cible. Jamais d'adresse IP dans ce document.

---

## 9. Historiques

### Dans la feuille d'un appareil

| Genre | « Aujourd’hui » (bande ou courbe) | Autres périodes |
|---|---|---|
| lampe | `on` : bande, durée totale d'allumage | 7 jours, une bande par jour |
| prise | `power_w` : courbe ; énergie du jour | 7 jours, barres d'énergie |
| présence, mouvement | `occupied` ou `motion` : bande ; nombre de passages | 7 jours |
| climat | `temperature_c`, `humidity_pct` : deux courbes, l'une sous l'autre | 24 h, 3 j, 7 j |
| clim | `temp_piece_c` : courbe ; heures de marche (`power`) en fond ; seuils de la règle | 24 h, 3 j, 7 j |
| eau | `temp_c` : courbe ; chauffe (`power_w` ≥ 150) en fond | 24 h, 3 j, 7 j |
| batterie | `soc_pct` : courbe | 24 h, 3 j, 7 j |
| énergie, solaire | `power_w`, `solaire_w` ou `maison_w` : courbe | 24 h, 3 j, 7 j |
| bouton | liste des derniers gestes (`D:/api/v1/matter#/events`) | — |
| enceinte | bande de lecture ; derniers titres joués | — |

### Profondeur

| Donnée | Profondeur | Au-delà |
|---|---|---|
| Points avec série (`source.serie`), y compris la marche d'un climatiseur (0 ou 1) | 7 jours en brut | agrégats du jour (§ 7) |
| Matter, BLE, température de pièce, enceinte | 14 jours (`/api/historique` de home-rules) | agrégats du jour |
| Événements du socle | 30 jours, depuis le 24/12/2026 | — |
| Journal des automatismes (`HR:/api/journal`) | 30 jours, 1 000 lignes au plus par requête | — |
| Agrégats journaliers du service | sans limite, depuis sa mise en service | — |

### « Pourquoi ? » : deux mémoires complémentaires

| Appareil | Source | Construction de la chaîne |
|---|---|---|
| clim, eau, DEYE | `HR:/api/v1/socle/traces?appareil=toshiba:Shorai-32#/contexte` | décision de home-rules, décision d'energy-manager, commande, relecture (ecrans/06-appareils.md § 5) |
| lampe, prise, enceinte | `HR:/api/historique?objet=matter:2&cle=on&limite=1` (dernier changement), puis `HR:/api/journal?limite=100` borné par `debut` et `fin` autour de lui | la plus proche entrée dont `actions[]` contient l'objet avec `decision = "envoyee"` ; le déclencheur donne la phrase |
| commande depuis ces écrans | table `commande` du service | « Allumée depuis l’écran Chambre 1. » |

Le collecteur n'enregistre **aucun événement pour les lampes et les prises Matter** : sans entrée du
journal ni commande, la réponse est « Allumée à la main ou par un appareil Matter. L’origine n’est pas
enregistrée. », jamais une supposition.

| Déclencheur du journal | Phrase |
|---|---|
| `evenement`, `geste = appui` | « Bouton ch. 1 : un appui. » (nom court de `objet_id`) |
| `double_appui`, `appui_long` | « Molette B2 : double appui. », « Molette B2 : appui long. » |
| `rotation_horaire`, `rotation_antihoraire` | « Molette B2 : tournée. » |
| `etat`, `cle = occupied`, `valeur` vrai / faux | « Quelqu’un est entré : Bain 2. » / « Plus personne : Bain 2. » |
| `etat`, autre `cle` | « Frigo 3 ne répond plus. », « Bouton ch. 1 : pile faible. », « Batterie à 38 %. », « Chambre 2 : 14,2 °C. », « Lave-linge : 210 W. » |
| `heure`, `soleil` | « Heure prévue : 23:30. », « Coucher du soleil. » |
| `programme`, `table`, `decision`, `consigne` | « Le programme « {nom} » l’a demandé. », sans déclencheur ; dans les derniers déclenchements, la raison d'une décision, le nom et la valeur d'un réglage changé |
| autre | après la phrase du déclencheur : « L’automatisme « {nom} » l’a demandé. » |

---

## 10. Seuils d'affichage

Ces seuils changent l'aspect ou le texte. **Ils ne déclenchent rien** : les alarmes viennent toutes
d'`alerts/etat`.

| Donnée | Normal | Attention (texte, repère) | Fort (couleur d'alarme) |
|---|---|---|---|
| Batterie de la maison | ≥ 40 % | 20 à 40 % : « à économiser » | < 20 % (réserve) |
| Écart de cellules | ≤ 30 mV | 30 à 80 mV | > 80 mV |
| Température d'un pack | 5 à 40 °C | 0 à 5 ou 40 à 50 °C | < 0 ou > 50 °C |
| Budget de la climatisation | moyenne ≤ budget | au-dessus | — |
| Chargeur solaire | selon l'état | bridé (`bridees` ≥ 1) : « Soleil sans emploi » | état `Fault` |
| Pile d'un capteur | ≥ 15 % | < 15 % | < 5 % |
| Fréquence AC | 49 à 51 Hz | au-delà du seuil DEYE | — |
| Processeur du Pi5 | < 70 °C | 70 à 80 °C | > 80 °C |
| Disque du Pi5 | < 80 % | 80 à 90 % | > 90 % |
| Humidité d'une pièce | 40 à 70 % | > 70 % ou < 30 % | — |

---

## 11. Pièges connus

- **`venus_shunt_energy_out_kwh`** et `energy_in_kwh` ne sont pas des énergies du jour : utiliser les
  requêtes du § 7.
- **PromQL choisit sa table selon la fenêtre de la fonction** : au plus 7 jours, données brutes ; de 7
  à 90 jours, moyennes horaires ; au-delà, moyennes journalières. Une fenêtre longue sur une donnée
  récente peut donc rendre moins de choses qu'une fenêtre courte.
- **Compteur du Shelly avant le 01/01/2027** : l'historique y retombe à 0, relais « ouvert », à chaque
  démarrage de daly-bms-server (voie pas encore lue). `increase()` compte alors l'énergie plusieurs fois
  (122 kWh pour un jour à 0) : sur ces dates, utiliser la moyenne de `shelly_power_w`.
- **Tension du Shelly** : il annonce 0 V relais fermé quand il n'a pas de tension sur ses bornes de mesure.
  daly-bms-server rend alors `voltage_v: null` (sous 50 V), et l'écran dit « tension non mesurée ».
- **Cellules d'un BMS** : l'ordre du JSON est alphabétique. Trier par numéro.
- **`matter:19` et `matter:29`** existent sans aucun point : tuile « Jamais vue », pas d'erreur.
- **Lampe éteinte** : `brightness_pct` garde la dernière luminosité. Afficher « Éteinte », pas « 82 % ».
- **`color_temp_k` d'une lampe éteinte** : la commande est acceptée et s'applique à l'allumage.
- **Couleur** : l'application ne la règle que sur la Nanoleaf (`matter:26`), reconnue à son point `hue_deg`.
  Les KAJPLATS sont des lampes à blancs variables (modèle « WS ») : elles annoncent un mode `xy`, mais ne
  rendent pas de couleur. L'application y règle les blancs, de 2 200 à 6 500 K. Les `color_x` et `color_y` de la Nanoleaf restent à 0 : sa couleur réelle est dans
  `hue_deg` et `saturation_pct`, ou `color_temp_k` quand `color_mode = ct`.
- **`toshiba:*/temp_piece_c`** n'existe pas pour Shorai-33 : sa cuisine n'a pas de capteur. La sonde
  d'une unité n'est pas la température de la pièce (dans les chambres 1 et 2, elle lit environ 1,5 °C
  de moins que le capteur), d'où la qualité `estimee`.
- **Thingy:53** : il chauffe un peu au-dessus de l'air et changera de pièce. Il compte comme
  « Entrée », jamais comme la température de la chambre 1.
- **Lacet (`yaw`) des capteurs BLE** : valeur sans signification, écartée.
- **Capteurs de porte** : ils mesurent un mouvement, pas une position. Écrire « a bougé à 11:42 »,
  jamais « ouverte ».
- **`P:deye:relais/regle`** est `perimee` hors changement : c'est son fonctionnement normal. Lire l'état
  dans `EM:/api/rules-status#/deye/on`.
- **Bande P10–P90 du soleil** : très large tant que le planificateur a peu de jours (exemple : 2 à 28 kWh
  autour de 24 attendus). La montrer telle quelle, avec le mot « fourchette probable » ; ne jamais
  annoncer P90 comme attendu.
- **Mode manuel du chauffe-eau** : tenu par energy-manager pour la durée choisie, devant toute la logique ;
  une chauffe s'arrête avant si la batterie passe sous le minimum de la chauffe garantie.
- **Facteur de puissance des ET112** : l'application calcule le sien, W ÷ VA, 1 au plus ; l'API donne celui
  du compteur, du signe de la puissance. L'historique d'avant le 01/01/2027 (`et112_power_factor`) est faux.
  L'énergie est prise en valeur absolue.
- **`cnt1`, `cnt2` de l'ATS** : nombres de bascules depuis l'installation, pas du jour.
