# Écran Confort

**Question** : fait-il bon, et pourquoi la maison chauffe-t-elle ainsi ?

| | |
|---|---|
| Route | `/confort` |
| Sujets | `clim`, `eau`, `plan`, `synthese`, `registre`, `points` |
| Lots | 3 (`CarteClim` et sa feuille), 4 (écran, eau, budget, températures, aérer), 5 (« Pourquoi ? ») |
| Maquette | `#confort` ; capture `confort-1440-sombre` |

---

## 1. En-tête et disposition

`h1` « Confort » ; à droite la température et l'humidité du dehors. Phrase : fonction
`phraseConfort(clim)`, jusqu'à deux phrases.

| Condition | Phrase |
|---|---|
| des unités en Chaud | « Une pièce est chauffée. », « Deux pièces sont chauffées. » |
| des unités en Froid ou Sec | « Une pièce est rafraîchie. » |
| aucune en marche | « Aucun climatiseur en marche. » |
| une unité suspendue | « Shorai-32 est en manuel jusqu’à 00:00. » |
| `moyenne_w` > `budget_w` | « L’unité extérieure dépasse son budget. » |
| sinon, au moins une en marche | « L’unité extérieure reste sous son budget. » |

| Carte | Largeur |
|---|---|
| Une unité (3 cartes, dans l'ordre des étages puis du nom) | 4 chacune |
| Eau chaude | 6 |
| Budget de l’unité extérieure | 6 |
| Plan de chauffage (simulation) | 12 |
| Toutes les pièces mesurées | 12 |

---

## 2. `CarteClim`

| Partie | Contenu |
|---|---|
| Titre | nom court de la pièce ; « Étage 3 · Shorai-31 » |
| Nombre | `piece_c` en `.geant`. Si `piece_source` n'est pas un capteur de la pièce : puce « Sonde de l’unité » |
| Dans l'écran de la pièce | titre « Climatisation », sous-titre « Shorai-31 » |
| État | « Chauffe · Éco 50 % » (verbe du mode, préréglage, niveau) ; « Arrêtée jusqu’à 00:00 » |
| Dessin | `RegleThermique` (04 § 4) : pièce, consigne, seuils de la règle |
| Situation | une puce au plus : « Manuel jusqu’à 00:00 » ; « En attente : budget » (`delestee`) ; « Nettoyage » (`autonettoyage`) ; « Injoignable » |
| Boutons | « Régler » (feuille, § 3), « Pourquoi ? » (lot 5) ; en manuel, « Reprendre l’automatique » à la place de « Pourquoi ? » |

- Sans seuils (`relance_sous_c` nul), pas de crochet « règle » dans le dessin.
- La consigne se glisse directement sur le dessin. Le premier geste sur une unité pilotée affiche la
  mention du § 3 pendant 6 s.

---

## 3. Feuille d'une unité

`?appareil=toshiba:Shorai-32`. Chaque geste s'ajoute au même envoi :
`useCommande('toshiba:Shorai-32', 'reglage', 700)`, clés de
[reference/commandes.rs](../reference/commandes.rs).

| Rubrique | Commandes | Clé et valeurs |
|---|---|---|
| Marche | « Arrêt », « Chaud », « Froid », « Sec », « Ventilation », « Auto » | `{power: false}` ou `{power: true, mode}` |
| Consigne | `RegleThermique` et deux boutons − et + de 48 px | `target_temp` 17 à 30, au degré |
| Puissance | « Éco », « Standard », « Fort » ; 50, 75, 100 % | `preset`, `pwr_level` |
| Air | ventilation (7 valeurs), balayage (Fixe, Vertical, Horizontal, Les deux) | `fan`, `swing` |
| Plus de réglages (replié) | préréglages rares, positions 1 à 5 | `preset`, `swing` |
| Historique | courbe de la pièce (24 h, 3 j, 7 j), heures de marche en fond, seuils en repères | — |
| Créneaux | « Changer les créneaux » vers la page du programme (`:8092/programmes?id=toshiba-reglages-programme`) | — |
| Détails techniques | sonde de l'unité, dehors, `autonettoyage`, lien vers la fiche | — |

**Mention, avant le premier envoi**, selon la règle :

| Règle | Mention |
|---|---|
| `pilotage = auto`, non suspendue | « Ce réglage tient jusqu’à 00:00 (prochain créneau). L’automatique reprend ensuite. » |
| déjà en manuel | « En manuel jusqu’à 00:00. » et « Reprendre l’automatique » |
| `observation` ou `manuel`, ou hors saison (`saison` faux) | « Cette unité n’est pas pilotée : le réglage reste. » |
| `delestee` | « En attente : l’unité extérieure est à son budget. Un réglage manuel passe outre. » |

- « Reprendre l’automatique » : `suspension` = `none`.
- Allumer une unité arrêtée en choisissant un mode envoie le mode et la consigne affichée.
- « Hors gel 8 °C » n'est proposé qu'en Chaud ; il masque la consigne.
- Le mode Ventilation grise la consigne.
- Unité arrêtée : la consigne choisie reste à l'écran (« à la mise en marche ») et part avec le mode ; rien
  n'est envoyé avant, l'automatique n'est donc pas suspendu pour rien.
- La confirmation relit les champs envoyés ; une Shorai répond en général en moins de 2 s.
- **Ne rien annoncer** sur deux pièces en modes opposés (chaud et froid) : le comportement de l'unité
  extérieure n'est pas vérifié sur cette installation.

---

## 4. Eau chaude (`CarteEau`)

| Partie | Contenu |
|---|---|
| Dessin | `Cuve` (04 § 6) : `temperature_c`, repère `cible_c` |
| Titre | libellé du mode (02 § 2) : « Pompe à chaleur en marche », « En veille » |
| Dessous | « Cible 60 °C · 438 W · 0,5 kWh aujourd’hui » |
| Raison | phrase du § 2 du document de données ; **c'est l'information principale quand l'eau ne chauffe pas** |
| Prochain créneau | « 12:45 – 14:15 » (`prochain`) ; en cours « jusqu’à 14:15 » ; le lendemain « demain 13:00 – 14:00 » ; aucun « Aucun prévu » |
| Au plus chaud cette semaine | « 61 °C, vendredi 14:20 » : maximum de `lg:chauffe-eau/temp_c` sur 7 jours (`/historique`) |
| Boutons | « Régler » (réglages de `chauffe-eau-programme`, ecrans/09-automatismes.md § 4), « Pourquoi ? » |

- `repli` vrai : puce « Règle de secours » et « energy-manager décide seul : le programme ne répond
  pas. »
- **Mode manuel**, dans la feuille seulement : une durée (1 h à 12 h), puis « Pompe à chaleur », « Turbo » ou
  « Arrêt » (`lg:chauffe-eau`, `manuel`). Il part aussitôt ; pendant qu'il dure, « Turbo jusqu’à 16:30 » et le
  bouton « Revenir à l’automatique ».
- Température relue toutes les 10 min : l'âge s'affiche dès 15 min.
- Téléphone et feuille : la cuve et la raison côte à côte, la liste dessous sur toute la largeur.
- La même carte sert à l'écran de la salle de bain de l'étage 4 et à la feuille du chauffe-eau, qui ajoute la
  courbe de la cuve et de sa cible (24 h, 3 j, 7 j).

---

## 5. Budget de l'unité extérieure

- « 519 W sur 900 W, moyenne de 15 min » ; `Jauge` avec repère à `depart_sous_w` ; dessous « Au-dessus
  de 750 W, aucune unité ne démarre. »
- Décision en mots : `budget.decision` sans le nom du programme entre parenthèses, première lettre en
  capitale. `attente_s` > 0 : « Prochain changement possible dans 12 min. »
- `saison` faux : « Hors saison : les règles d’hiver sont en pause. »
- « Régler le budget » : réglages de `toshiba-reglages-programme`. « Changer les créneaux » : page du
  programme.
- Courbe du jour repliable : `toshiba:budget/power_w`, budget en repère.

---

## 6. Plan de chauffage, en simulation (`PlanChauffage`)

« Chauffer moins, aussi chaud » : le plan des 24 heures à venir, pièce par pièce (`chauffage` du sujet `clim`). Carte
absente quand il n'y a pas de plan : chauffage arrêté, ou prévision trop vieille.

- Première phrase : ce que le chauffage prendrait par jour au lieu de ce qu'il prend, et la part de la batterie.
- Par pièce : le gain et sa fourchette (« −0,8 kWh par jour (0,3 à 1,5) ») ou « Pas d’économie » ; une barre par heure, le
  trait du bas en violet aux heures occupées ; d'où vient la présence, et sur combien de jours ; l'écart de température
  quand elle est vide, ou au plus froid si elle est occupée jour et nuit ; les kWh par jour que vaut un degré.
- Puce « Simulation », et « rien n’est commandé ».

---

## 7. Toutes les pièces mesurées, et le conseil « aérer »

**Cases** : étage, pièce, température, humidité ; dehors en dernier. Segments « Maintenant », « 24 h »,
« 7 j » : chaque case montre alors sa petite courbe, avec son minimum et son maximum. Capteurs :
`matter:31` (chambre 1), `matter:30` (chambre 2), `matter:35` (cuisine de l'étage 2), sonde de Shorai-33 (cuisine, « Sonde de l’unité »),
`matter:20` (« Capteur mobile », jamais rattaché à une pièce), puis « Dehors, Terrasse » (`matter:34`, zone extérieure) et « Dehors, Terrain » (`dehors/temperature_c`). Une pièce à plus de 70 % ou à moins de 30 % d'humidité l'écrit
en toutes lettres : « Humide », « Air sec ».

Segment « À venir » : les pièces que le planificateur sait prévoir (`prevues` du sujet `clim`), avec leur courbe des
24 prochaines heures, le plus froid et le plus chaud dans l'ordre où ils viennent, et l'erreur habituelle.

**Aérer** : fonction de référence `conseil_aerer` ([reference_calculs.py](../outils/reference_calculs.py)),
calculée par le service.

- Humidité absolue, en g/m³ : `216,7 × (RH/100 × 6,112 × e^(17,62 × T / (243,12 + T))) / (273,15 + T)`.
- Conditions : de 8 h à 20 h ; pièce (jamais un extérieur) à 70 % ou plus ; dehors à 2 °C ou plus ; écart d'au moins
  1 g/m³ ; mesures de moins d'une heure.
- Titre : « Aérer assécherait la chambre 1 ». Détail : « 78 % d’humidité dedans. L’air du dehors contient
  5,0 g d’eau de moins par m³ : ouvrez en grand quelques minutes. »
- `pourquoi` : « Dedans : 15,6 °C et 78 %, soit 10,4 g d’eau par m³. », « Dehors : 9,4 °C et 59 %, soit
  5,3 g. » ; si l'unité de la pièce chauffe : « Le chauffage de la pièce est en marche : ne laissez pas
  ouvert longtemps. »
- `fin_ts` : 20 h. Fermé d'un geste, il ne revient que le lendemain.
- L'écran Confort montre le même conseil, sous les cases.

---

## 8. À vérifier

1. `phraseConfort` : un test par ligne du § 1.
2. « + + + » sur la consigne : une seule commande, précédée d'une seule suspension quand la règle est en
   service (journal du faux amont).
3. « Reprendre l’automatique » : la puce « Manuel » disparaît à la relecture, pas avant.
4. Unité hors ligne : carte lisible, boutons grisés, dernière valeur et son âge.
5. Raison de l'eau : chaque ligne du tableau de 02 § 2, plus une raison inconnue.
6. `conseil_aerer` : mêmes cas que la référence Python.
7. La sonde d'une unité n'est jamais présentée comme la température de la pièce sans sa puce.
