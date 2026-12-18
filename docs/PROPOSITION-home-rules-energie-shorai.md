# Proposition — énergie, chauffe-eau et climatiseurs Shorai dans home-rules (observation)

État au 18/12/2026. Contexte : [TRANSITION-home-rules.md](TRANSITION-home-rules.md),
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (§ 0 règles, § 5 étapes 6 à 8).

But : faire tourner **en parallèle d'`energy-manager`, sans aucune commande**, les règles du
chauffe-eau LG et des climatiseurs Shorai écrites en graphes GoRules, avec les mêmes entrées,
pour décider ensuite, sur des mesures, s'il est opportun de les piloter par GoRules ou
autrement. `energy-manager` reste le seul pilote de ces appareils : leurs sorties sont
réservées (PLAN § 3.6) et home-rules ne sait commander que des objets Matter.

## 1. Objets ajoutés au catalogue (lecture seule)

Décrits dans `/etc/home-rules/config.toml` (`[[objets_mqtt]]`, `[mppt]`, modèle dans
`contrib/home-rules/config.example.toml`), sans code propre à chaque appareil.

| Objet | Genre | Valeurs principales | Source MQTT |
|---|---|---|---|
| `victron:smartshunt` | batterie | `soc_pct`, `power_w`, `current_a`, `voltage_v`, `time_to_go_s`, `power_w_moy_60s`, `power_w_moy_300s` | Venus, batterie 274 |
| `victron:multiplus` | énergie | `ignore_ac_in` (0 = réseau connecté) | Venus, VE.Bus 276 |
| `capteur:irradiance` | irradiance | `irradiance_wm2`, `irradiance_wm2_moy_300s` | `santuario/irradiance/raw` (PRALRAN) |
| `lg:chauffe-eau` | chauffe-eau | `mode` (0 VACATION, 1 HEAT_PUMP, 2 TURBO), `temp_c`, `cible_c`, `power_w`, `relais`, `energie_jour_kwh` | `santuario/em/water_heater/*` (relu par `energy-manager`), Tongou « LG » |
| `victron:mppt` (« MPPT global ») | solaire | `pv_w`, `rendement_jour_kwh`, `nb`, `nb_frais`, `bridees`, `suivi_mpp`, `pleins`, `chargeurs[]`, `pv_w_moy_300s` | Venus, chargeurs 273 et 288 à 292 |
| `toshiba:Shorai-31`, `-32`, `-33` | climat | état de l'unité (`power`, `mode`, `preset`, `target_temp`, `current_temp`…), `regle` (statut de la règle d'hiver), `reglage` (créneaux, priorité, mode), `temp_piece_c` | `santuario/toshiba/<unité>/*`, `santuario/toshiba_rules/*` |
| `toshiba:budget` | énergie | `power_w` (unité extérieure), `power_w_moy_900s`, `moy15_regle_w`, `budget_w`, `demarrage_sous_w`, `saison`, `hiver_debut`, `hiver_fin`… | Tongou « Climatisation », `santuario/toshiba_rules/*` |

`bridees` reprend la « production bridée » d'`energy-manager` : chargeurs frais (moins de
90 s) en `MppOperationMode` 1 et dans l'état 4, 5, 6 ou 252. Les moyennes sont pondérées
par le temps et restent nulles tant que leur fenêtre n'est pas couverte à 90 %.

## 2. Chauffe-eau : `chauffe-eau-observation` (prêt, en observation)

Fichier `contrib/home-rules/exemples/chauffe-eau-observation.json`, 9 cas de test.

- Déclencheurs : toutes les 5 min (comme le cycle d'`energy-manager`) et à chaque changement
  du mode relu.
- Graphe : Mesures → Conditions (seuils d'`energy-manager` : SOC 90 %, irradiance 200 W/m²,
  cuve 60 °C, décharge −50 W, TURBO au-dessus de 95 % et maintenu jusqu'à 92 %, production
  bridée à 98 %) → **table de décision** « première ligne » (même ordre que
  `rules::evaluate`) → Comparaison avec le mode relu.
- Sortie : `voulu`, `raison`, `ecart` et une note « identique : TURBO voulu (batterie
  pleine), relu TURBO » ou « écart : … ». Aucune action, aucune variable.

Simplifications, qui expliquent d'avance une partie des écarts :

| `energy-manager` | Version GoRules |
|---|---|
| Cuve ≥ 60 °C **tenue 10 min** | Cuve ≥ 60 °C au moment de l'évaluation |
| Délai de 15 min entre deux changements, décision appliquée au cycle suivant | Décision instantanée : un écart pendant ce délai est attendu |
| Tolérance de démarrage (5 min, 40 Wh) et coupure rapide toutes les 30 s | Absentes |
| Verrou de 30 min sur le mode quitté après une décharge | Absent |
| Moyenne batterie du cycle (échantillons) | `power_w_moy_300s` (pondérée par le temps) |

Mesure proposée : sur 3 à 7 jours, part des évaluations « identique », et chaque « écart »
expliqué par une ligne de ce tableau ou non. Un écart non expliqué est soit une erreur du
graphe, soit un comportement d'`energy-manager` à éclaircir.

## 3. Shorai : une règle par unité, en observation

En service depuis le 18/12 11:09 : `shorai-31-observation`, `shorai-32-observation`,
`shorai-33-observation` (fichiers dans `contrib/home-rules/exemples/`), dupliqués d'un même
graphe : seuls les rôles changent.

### 3.1 Graphe

- Rôles : `clim` (l'unité), `autre1` et `autre2` (les deux autres unités : priorité et
  marche, pour le délestage), `budget` (`toshiba:budget`).
- Déclencheurs : toutes les 5 min, et au changement de `power` de l'unité ou de
  `regle.action`.
- Nœuds :
  1. **Heure et saison**, **Début du créneau courant**, **Créneau** (expressions) : date du
     jour entre `hiver_debut` et `hiver_fin` ; créneau de `reglage.slots` commencé le plus
     tard avant l'heure courante, sinon le dernier de la liste (celui de la veille) ;
  2. **Température de régulation**, **Seuils**, **Comparaison aux seuils** (expressions) :
     capteur selon `reg_sensor` (`room` : pièce, sinon unité ; `unit` ; `max` : le plus chaud
     des deux), régulation seulement si le créneau a `preset_below`, `temp_low` et
     `temp_high` ;
  3. **Régulation** (table) : sous `temp_low` → relance ; à `temp_high` ou au-dessus →
     préréglage du créneau ; entre les deux → état précédent, gardé dans la variable
     `relance` de l'automatisme ;
  4. **Ce que fait la règle** (table) : hors saison, mode manuel, suspendue, `off` (arrêtée
     ou arrêt à envoyer), `free`, `on`/`eco50` (en marche ou démarrage en attente) ;
  5. **Délestage** (expressions) : moyenne 15 min (`power_w_moy_900s` de home-rules, sinon
     celle publiée par `energy-manager`) au-dessus de `budget_w`, au moins deux unités en
     marche, et celle-ci la moins prioritaire d'entre elles → `delester` ;
  6. **Comparaison** : `ecart` = action du créneau différente de `regle.action`, ou relance
     différente de celle d'`energy-manager` (« (relance) » dans `regle.text`) ; note
     « identique : … » ou « écart : … », avec « à délester » à titre indicatif.
- Sortie : `action`, `consigne`, `relance`, `preset_voulu`, `delester`, `ecart`, `note`.
  Aucune commande : home-rules ne pilote que Matter.

### 3.2 Source des créneaux : option A, retenue par l'utilisateur

Le graphe lit les créneaux dans `santuario/toshiba_rules/config`, la même configuration
qu'`energy-manager` (page Toshiba) : la comparaison porte sur la logique, pas sur des
réglages recopiés. L'option B (créneaux dans une table du graphe, modifiés dans l'éditeur)
n'aurait de sens que si GoRules devenait le pilote : la page Toshiba cesserait alors de
régler l'unité (une seule source).

### 3.3 Ce qui reste dans `energy-manager`

Ce qu'un graphe par unité ne porte pas, et qui demanderait des variables partagées
(`maison`) et des minuteries :

- l'enchaînement réglages puis mise en marche (60 s), et 60 s entre deux commandes ;
- les démarrages **échelonnés entre unités** (une à la fois, 15 min de stabilisation, sous
  750 W) : décision transversale, dépendante de l'ordre d'évaluation des trois graphes ;
- la durée minimale de 20 min entre deux bascules de régulation, 30 min d'arrêt après un
  délestage ;
- les gardes de fraîcheur (unité 5 min, capteur de pièce 20 min, puissance 5 min).

La comparaison porte donc sur **l'action du créneau et la relance**, pas sur l'instant
exact des commandes ; le délestage n'est qu'indiqué dans la note.

### 3.4 Écarts attendus (expliqués)

| Situation | Écart |
|---|---|
| Seuil franchi moins de 20 min après la bascule précédente, unité en marche | `energy-manager` attend (durée minimale), le graphe bascule tout de suite : écart de relance jusqu'à 20 min |
| Capteur de pièce muet depuis plus de 20 min | `energy-manager` garde la relance en cours, le graphe calcule sur la dernière valeur reçue |
| Changement de créneau entre deux évaluations | écart d'une évaluation, levé par le déclencheur sur `regle.action` dès qu'`energy-manager` publie |
| Redémarrage de home-rules | `relance` perdue si elle n'a pas encore été enregistrée ; moyenne 15 min nulle pendant 15 min (celle d'`energy-manager` prend le relais) |

Tout autre écart est une erreur du graphe ou un comportement d'`energy-manager` à éclaircir.

Volume : 3 × 288 évaluations par jour au pas de 5 min, plus les changements ; avec le
chauffe-eau, environ 1 200 lignes par jour dans le journal (gardé 30 jours).

## 4. Pour décider ensuite « GoRules ou autre »

Relevés à faire après quelques jours d'observation :

| Critère | Mesure |
|---|---|
| Fidélité | Part d'« identique », écarts expliqués ou non (chauffe-eau, chaque Shorai) |
| Lisibilité | Une table de décision lisible et modifiable dans l'éditeur, ou des expressions difficiles à suivre |
| Ce qui manque au moteur | Nombre d'états à porter par variables et minuteries (verrous, délais, enchaînements) |
| Coût | Durée d'évaluation (µs), volume du journal |

Options : (1) laisser ces règles en Rust dans `energy-manager` (en service, testées) et
garder les graphes comme vue lisible ; (2) migrer la **décision** dans GoRules et garder en
Rust l'exécution à état (délais, enchaînements, renvois LG) ; (3) migrer entièrement, ce
qui demande une famille d'actions non Matter (Toshiba, LG) et un test de parité sur toutes
les combinaisons avant toute bascule (PLAN § 5, étape 8). Composants à ajouter pour chaque
option, avantages, inconvénients et recommandation :
[ETUDE-bascule-gorules-chauffe-eau-shorai.md](ETUDE-bascule-gorules-chauffe-eau-shorai.md).
