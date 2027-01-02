# Écran Énergie

**Question** : d'où vient l'énergie, où va-t-elle, et en aurai-je assez ?

| | |
|---|---|
| Routes | `/energie`, `/energie/jour`, `/energie/historique`, `/energie/batteries`, `/energie/solaire`, `/energie/usages`, `/energie/synoptique`, `/energie/et-si` |
| Sujets | `synthese`, `ruban`, `plan`, `batteries`, `solaire`, `reseaux`, `points` ; chaque onglet ne suit que les siens |
| Lots | 2 ; mois et année au lot 12 |
| Maquette | `#energie`, `#historique` ; captures `energie-*`, `historique-*` |

Sept onglets (`Onglets`, liens réels, un écran par fichier). Sur téléphone, la rangée défile dans son
cadre et l'onglet actif est amené au centre. **Écran en lecture seule** ; une feuille ouverte
ici garde ses commandes (départs, prises, chauffe-eau).

Les feuilles s'ouvrent par l'adresse, et « Retour » les ferme : `/energie?feuille=plan`,
`/energie/solaire?champ=273`, `/energie/usages?appareil=matter:8`.

---

## 1. En-tête

`h1` « Énergie » et une phrase : fonction pure `phraseEnergie(energie, bridees)`, première ligne vraie.

| Condition | Phrase |
|---|---|
| une des quatre mesures est `null` | « Une mesure manque : dernières valeurs connues. » |
| `soleil_w` < 100 | « La maison vit sur la batterie : 706 W. » (`−batterie_w`) |
| `batterie_w` < −100 | « Le soleil couvre 62 % de la maison, la batterie fournit le reste. » (`soleil_maison / maison_w`) |
| `bridees` ≥ 1 | « La batterie est pleine : une partie du soleil reste sans emploi. » |
| `batterie_w` > 100 | « Le soleil couvre toute la maison et remplit la batterie. » |
| sinon | « Le soleil couvre toute la maison. » |

---

## 2. Maintenant (`/energie`)

| Carte | Largeur | Contenu |
|---|---|---|
| Où va l’énergie | 12 | dessin `Flux` (04 § 6) ; lien « Synoptique détaillé » |
| Batteries | 7 | les 3 packs en petit : nom court, SOC, jauge, `Cellules`, « Écart 1 mV · 11 °C · 65 cycles » ; lien « Détail » |
| Les prochaines 48 heures | 7 | liste ci-dessous, puce « Prévision » ; lien « Plan complet » |
| Où est partie l’énergie | 5 | `maison_jour_kwh` « kWh depuis minuit », `Empile`, les 5 usages en kWh et en part ; lien « Usages » |

**Les prochaines 48 heures**, dans cet ordre, une ligne absente si sa donnée manque :

| Icône | Titre | Dessous |
|---|---|---|
| `battery-charging` | « Batterie pleine vers 14:30 » (`pleine_ts`) ; sinon « La batterie n’atteindra pas 100 % aujourd’hui », et « demain » quand il ne reste plus de soleil aujourd’hui | « puis environ 2,9 kWh de soleil sans emploi » (somme de `perdu_w` jusqu'à minuit, si ≥ 0,2) ; sinon « au plus haut 94 % vers 15:45 » |
| `moon` | « Au plus bas : 78 % » (`bas`) | « demain vers 09:45, » puis « loin de la réserve de 20 % » (≥ 40), « la réserve est à 20 % » (20 à 40), « sous la réserve de 20 % » (< 20) |
| `sun` | « Demain : 19 kWh de soleil » (`solaire.demain`) | « entre 13 et 24 kWh selon les nuages » |
| `droplets` | « Eau chaude : 12:30 – 14:00 » (premier `plan.chauffe` non fini) | « créneau choisi par le plan » ; aucun créneau : « Eau chaude : aucune chauffe prévue » |
| `washing-machine` | « Lave-linge : départ conseillé à 11:15 » (`plan.lave_linge[0]`) | « 96 % solaire, 0,7 kWh de soleil récupéré » |
| `flame` | « Préchauffage : 14:30 – 17:00 » (`plan.prechauffage[0]`) | « avec le soleil en trop » |

« Plan complet » ouvre une feuille : le tableau des 192 quarts d'heure par heure (heure, soleil,
maison, batterie, SOC, état en mots), et « Calculé à 18:33 » (`emis_ts`). Une heure = la moyenne de ses
quarts, le SOC de la fin de l'heure.

---

## 3. Aujourd'hui (`/energie/jour?jour=2026-12-26`)

En-tête de période : ‹ « Samedi 26 décembre » › ; pas de jour futur ; 7 jours en arrière au plus
(« Au-delà, l’historique garde les totaux. », lien vers § 4).

| Carte | Largeur | Contenu |
|---|---|---|
| La journée | 12 | `Ruban` avec l'option `veille`, hauteur 300 ; le jour en cours vient du sujet `ruban`, un jour passé de `GET /ruban?jour=` |
| Bilan | 4 | liste : Production, Consommation, Autonomie solaire, Soleil sans emploi, Batterie (« 72 à 97 % »), Pointe, Consommation de fond, Dehors (« 5,2 à 14,7 °C ») |
| Ce qui s’est passé | 4 | chronologie (ci-dessous) |
| La prévision de la veille | 4 | « 18,2 kWh annoncés, 19,6 produits », sur `note_quarts` quarts comparables ; jauge ; « Comparé seulement aux heures sans bridage. » |

**Ce qui s'est passé** : blocs passés du ruban et instants remarquables, par heure.

| Événement | Phrase |
|---|---|
| bloc eau | « Eau chaude, 47 min » |
| bloc lave-linge | « Lave-linge, 1 h 20 » |
| SOC ≥ 99 % la première fois | « Batterie pleine » |
| minimum du SOC | « Batterie au plus bas : 72 % » |
| maximum de `maison_w` (quart) | « Pointe de la maison : 3,10 kW » |
| premier et dernier quart de soleil > 50 W | « Premier soleil », « Dernier soleil » |
| coupure et reprise des DEYE (lot 5, `evenements`) | « Micro-onduleurs coupés : fréquence » |

---

## 4. Historique (`/energie/historique?periode=semaine&debut=2026-12-21`)

- Segments « Semaine », « Mois », « Année » (`?periode=annee`, année civile), « 12 mois » (`?periode=12mois`, les
  douze mois qui finissent par le mois regardé, celui en cours à défaut : « janv. – déc. 2026 », « déc. 2025 –
  nov. 2026 ») ; « Jour » mène au § 3. Semaine du lundi au dimanche. Changer de durée garde la date regardée.
- Un appui sur une barre ouvre ce jour ; sur une année ou douze mois, il ouvre ce mois.
- Sur douze mois, les flèches avancent d'un mois (« Un mois plus tôt », « Un mois plus tard »).
- Navigation ‹ période › ; la suivante est désactivée sur la période en cours.
- Bascule « Graphique » / « Tableau » ; bouton « Télécharger (CSV) ».

| Carte | Largeur | Contenu |
|---|---|---|
| Production et consommation | 8 | `BarresJour` (04 § 7) ; mois : un groupe par jour, étiquettes tous les 5 jours ; année et 12 mois : un groupe par mois, « janv. » ou « J » à l'étroit |
| D'où vient la consommation | 8, sous la précédente | `BarresOrigine` : direct du soleil, par la batterie, réseau s'il a servi, empilés par jour ou par mois ; part de chacun dans la légende (« Direct du soleil 41 % »). Calcul : 02-donnees.md § 7 |
| La période | 4 | Production, Consommation, Autonomie solaire, Soleil sans emploi, Équivalent sur le réseau (« 48 €, à 0,40 €/kWh »), Batterie au plus bas (« 61 %, le 24 », « 47 %, en janvier »). Mois : « Le meilleur jour » (« 30,0 kWh, le 23 »), « Le jour le plus gourmand ». Mois et année : « Relevé », « 18 jours sur 31 », s'il en manque. Année et 12 mois : « Production par mois » et « Consommation par mois », en moyenne ; « Le meilleur mois », « Le mois le plus gourmand ». « Pris sur le réseau » s'il a servi. « Soleil sans emploi » disparaît si la période a des jours repris : il n'est estimé que depuis le 22/12/2026 |
| Ce qui a changé | 4, sous la période | 3 phrases au plus (ci-dessous) |
| Batterie | 6 | par jour, segment du minimum au maximum du SOC, réserve en repère |
| Dehors et chauffage | 6 | deux dessins l'un sous l'autre : segment min–max dehors ; barres `clim_kwh` |

**Ce qui a changé** : fonction pure `comparer(periode, precedente)` ; muette si moins de la moitié des
jours de la période précédente existe, « Pas encore de période à comparer. » Une année se compare à la
précédente (« … que l'année précédente »), entre mois entiers de même rang, sans la phrase de température : le
plus froid et le plus chaud d'un mois ne disent pas sa moyenne. Douze mois se comparent aux mêmes mois un an plus
tôt. Un usage ne se compare qu'entre jours ou mois où tous les usages ont leur mesure (`sans_detail_kwh` absent).

| Règle | Phrase |
|---|---|
| usage qui a le plus varié, ≥ 1 kWh et ≥ 10 % | « La climatisation a pris 12 % de plus que la semaine précédente. » |
| production, ≥ 10 % | « Le soleil a donné 18 % de moins. » |
| moyenne de (min + max) / 2 dehors, ≥ 1 °C | « Il a fait 3 °C de moins dehors. » |

**Jours absents** : barre hachurée, « Pas de relevé ». L'historique commence au premier jour gardé par le
service : « L’historique commence le 17 décembre 2025. »

**Jours repris** (02-donnees.md § 7 bis), deux notes sous le graphique :
- « Non détaillé », en bleu Maison au sommet de la barre : « Avant le 22 décembre 2026, seules l’eau chaude et la
  climatisation ont leur propre mesure. »
- « Consommation reprise de Victron VRM de janvier à avril 2026 : elle compte aussi les pertes des convertisseurs. »
  Un mois est nommé quand la moitié de ses jours au moins en vient ; entre jours : « pour 2 jours ».

**Tableau** : jour, production, consommation, les 5 usages (et « Non détaillé »), les origines, soleil sans emploi, batterie min et max,
dehors min et max ; ligne de total ; chiffres alignés à droite. Année et 12 mois : une ligne par mois, avec « Jours
relevés » (« 9 sur 31 »).

---

## 5. Batteries (`/energie/batteries`)

| Carte | Largeur | Contenu |
|---|---|---|
| La batterie | 12 | SOC en `.geant`, jauge avec la réserve, « 53,1 V · −13,3 A · −706 W » ; en décharge « environ 3 jours à ce rythme » (`autonomie_min`) ; en charge « pleine vers 14:30 » |
| Évolution | 12 | segments 24 h, 3 j, 7 j ; deux courbes l'une sous l'autre : SOC, puissance (charge au-dessus de 0, décharge au-dessous) |
| Un pack (3 cartes) | 4 | ci-dessous |
| Partage du courant | 12 | par pack : part de la capacité, part du courant, deux barres ; « Un pack qui prend beaucoup plus que sa part mérite un regard. » |

**Carte d'un pack** : nom (`nom`), SOC et jauge ; « 353 Ah sur 360 » ; tension, courant, puissance ;
cycles, usure, cellule la plus basse ; températures (« 10 à 11 °C, électronique 12 °C ») ; `Cellules` et « Écart
1 mV · C8 3,322 V · C16 3,321 V » ; les seize tensions en chiffres, la plus haute, la plus basse et les cellules
en équilibrage repérées ; charge et décharge (« Permises », sinon laquelle est bloquée) ; « Reste d’après le BMS »
s'il s'écarte d'1 Ah du calcul ; puce « Équilibrage » s'il est en cours.

- **Charge ou décharge non permise** : puce à contour d'alarme « Charge bloquée par le BMS ». Quand tout
  est permis, rien n'est écrit.
- **Alertes propres au BMS** (`alertes`) : liste sous le pack, « Température de charge basse · niveau 1 ».
  Ce sont des informations du BMS, pas des alarmes de la maison : elles n'ont ni pastille ni bouton. En
  hiver, « Température de charge basse » apparaît vers 10 °C : c'est normal, et c'est écrit dessous
  (« Le BMS charge plus doucement quand il fait froid. »).
- **Pied de carte** : « Fiche complète » vers `:8080/dashboard/bms/<id>` ; les réglages des BMS restent
  là-bas.

- **Charge recomptée** (`reelle`) : l'affichage d'un BMS ou du SmartShunt dérive entre deux pleines charges. Quand la charge
  recomptée s'en éloigne de plus de sa marge et trois points, la carte « La batterie » le dit en une phrase ; chaque pack porte
  toujours la sienne.
- **Usure** (`usure`) : capacité perdue depuis les premières mesures. Elle se mesure entre une pleine charge et la marche de
  tension qui suit : « connue dès mai 2027 » tant que six mois ne séparent pas deux mesures, puis « aucune, à 2 points près » ou
  « 10 % perdus, à 2 points près », et « À remplacer : vers 2041, pas avant 2037 » (30 % de capacité perdus). Aucune date n'est
  annoncée avant. La santé que donne le BMS (`soh_pct`, toujours 100 %) n'est pas affichée : il ne la calcule pas.
- **Cellule la plus basse** (`faible`) : son numéro et son écart aux autres, sur ses dix derniers jours mesurés.

---

## 6. Solaire (`/energie/solaire`)

| Carte | Largeur | Contenu |
|---|---|---|
| Le soleil | 8 | `total_w` ; « 10,6 kWh sur 20 prévus » et jauge ; courbe de minuit à minuit (produit, prévu la veille, puis prévu) |
| Demain | 4 | « 19 kWh », « entre 13 et 24 kWh » ; ensoleillement actuel (`irradiance_wm2`) |
| Un champ (5 cartes, `Etincelle` pour la petite courbe) | 4 | nom, boussole (cercle de 28 px et trait orienté selon `azimut`), « 1,92 kW », barre `puissance_w / crete_w` ; « 7,8 kWh aujourd’hui · au plus 4,31 kW » ; petite courbe du jour (`champ:<id>/power_w`) ; état en mots |
| Micro-onduleurs | 4 | `micro_w`, les 2 canaux, et l'état : « En service », ou « Coupés : batterie pleine », « Coupés : fréquence trop haute (51,1 Hz) » |

- **Bridage** : `bridees` ≥ 1 : bandeau dans « Le soleil » : « 2 chargeurs se retiennent : la batterie est
  presque pleine. C’est le moment d’utiliser de l’énergie. »
- Nuit : les cartes restent, « 0 W », et la courbe du jour. Aucune mention d'erreur.
- Les petites courbes sont toutes de la couleur du soleil : le nom du champ les distingue.
- L'identifiant du chargeur (273…) n'apparaît que dans la feuille d'un champ, sous « Détails
  techniques ».

---

## 7. Usages (`/energie/usages`)

| Carte | Largeur | Contenu |
|---|---|---|
| Les usages | 5 | les 5 usages : maintenant (W), aujourd'hui (kWh), part ; `Empile` |
| Par appareil | 7 | tout ce qui se mesure, trié par énergie du jour : nom, pièce, barre, kWh, W ; appui : feuille |
| Consommation de fond | 5 | `talon_w` de la veille : « 320 W en permanence, soit 7,7 kWh par jour » ; 7 derniers jours en barres |
| Réseaux et départs | 7 | deux colonnes, AC-1 et AC-2 : puissance, tension, fréquence, état ; départs triés, « Non mesuré » en dernier ; compteurs ET112 ; micro-onduleurs, voie par voie ; commutateur : « Source : MultiPlus (AC-1) » |

- **Par appareil** : prises Matter 3, 8, 21 à 25, 32, 33 (agrégats `obj:*` du jour en cours, `GET
  /energie/jours`), eau chaude, climatisation. Les départs (tasmota) sont dans « Réseaux et départs » : ils
  contiennent déjà ces appareils, les deux listes ne s'additionnent pas. Une phrase le dit :
  « Les départs mesurent les mêmes watts, au tableau électrique. »
- **Un départ, un compteur ou une voie des DEYE ouvre sa feuille** : énergie d'hier et depuis la pose (importée et
  exportée pour un compteur), tension, courant, puissance apparente, facteur de puissance, fréquence pour un compteur ;
  courbe ; commande d'un départ (06-appareils.md § 3).
- Un onduleur en défaut (`defaut` non nul) : ligne en couleur d'alarme avec le texte du défaut.

---

## 8. Synoptique (`/energie/synoptique`)

- **≥ 1 200 px** : `<iframe src="http://<hôte>:8080/dashboard/visualization" title="Synoptique de
  l’installation" loading="lazy" sandbox="allow-scripts allow-same-origin allow-popups">`, hauteur `calc(100vh − 190px)`,
  sans bordure, coins arrondis ; lien « Ouvrir dans un onglet ».
- **En dessous** : une carte : « Le synoptique demande un grand écran. » et le lien.
- La page existante n'est pas modifiée ; elle garde son aspect et ses commandes. Sous HTTPS (lot 10),
  l'iframe serait bloquée : l'onglet ne montre alors que le lien.

---

## 9. Et si (`/energie/et-si`)

Une année refaite avec le ciel des douze derniers mois : la maison d'aujourd'hui, et la même avec un changement
(`GET /api/v1/maison/energie/et-si`, calcul du planificateur). Lecture seule : rien n'est changé dans la maison.

- **Ce que l'on change** : panneaux en plus (0, 3,5, 7 ou 10 kWc à 28° plein sud), batterie en plus (0, 628 ou
  1 256 Ah), consommation (−20 à +50 %), heure de la chauffe de l'eau.
- **Sur une année** : une phrase (« Aujourd'hui, 20 jours de l'année manquent d'énergie. Avec cet essai : plus
  aucun. »), et l'énergie manquante de chaque mois, aujourd'hui et avec l'essai.
- **Le bilan**, **Mois par mois**, **Comment c'est calculé** (ciel, panneaux, consommation, jour à court).
- Un jour est « à court » quand il manque au moins 0,5 kWh, la batterie étant à sa réserve.

## 10. À vérifier

1. `phraseEnergie` : un test par ligne du § 1 ; `comparer` : hausse, baisse, période trop courte.
2. Flux : nuit (soleil 0), plein soleil bridé, `null` sur la maison ; la somme des usages égale la
   maison à 1 W près.
3. Agrégats des 24 et 26/12 : écart ≤ 1 % avec 02 § 7.
4. Un jour de changement d'heure (29/03/2026 dans le faux amont) : 23 h, aucun trou ni doublon.
5. Cellules dans l'ordre 1 à 16 ; échelle resserrée dite.
6. CSV ouvert dans un tableur français : colonnes et virgules correctes.
7. Synoptique : visible à 1 440 px, aucune erreur dans la console, lien seul à 820 px.
