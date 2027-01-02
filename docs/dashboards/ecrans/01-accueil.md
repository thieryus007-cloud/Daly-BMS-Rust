# Écran Accueil

**Question** : est-ce que tout va bien, et ai-je quelque chose à faire ? Réponse en trois secondes.

| | |
|---|---|
| Route | `/` |
| Sujets | `synthese`, `ruban`, `registre`, `points` ; préférence `favoris` |
| Lots | 1 (lecture), 3 (commandes des favoris), 5 (actions de « À traiter »), 8 (choix des favoris) |
| Maquette | `#accueil`, `#accueil` avec `?cas=alarme` ; captures `accueil-*` |

---

## 1. Disposition

| Bloc | ≥ 1 200 px | Une colonne (`order`) |
|---|---|---|
| À traiter (absent s'il est vide) | droite (4), premier | 1 |
| Chiffres | gauche (8), premier | 2 |
| Favoris | droite | 3 |
| Mode de la maison (absent tant que `maison:mode` n'est pas publié) | droite | 3 |
| Conseil (absent s'il n'y en a pas) | droite | 4 |
| Ruban du jour | gauche | 5 |
| Résumés | droite | 6 |
| La maison | gauche | 7 |

Sur téléphone, le bloc « Énergie disponible » disparaît : la phrase du haut le dit déjà.

### Mode de la maison

Un choix parmi quatre (`Présent`, `Absent`, `Nuit`, `Vacances`) ; dessous, ce que le mode entraîne, puis depuis quand et
par qui il a été choisi. Commande `maison:mode`, `mode`, valeur `present|absent|nuit|vacances`, confirmée par le point
`maison:mode/mode`. Ce n'est pas un appareil : il n'est pas dans le registre de l'application.

---

## 2. En-tête

- `h1` = `synthese.titre`, phrase = `synthese.phrase`. Rien d'autre n'est calculé par la page.
- `ton = critique` : icône `octagon-alert` devant le titre, en couleur d'alarme. Le texte reste noir.
- À droite : `dehors.temperature_c` en grand, « dehors · 13:20 » dessous (heure du Pi5, à la minute).
  `q = estimee` : « dehors, estimé ». Appui : l'écran Confort.

---

## 3. À traiter

Carte à barre gauche, d'après `synthese.a_traiter` déjà trié. **3 éléments au plus**, puis « Et 2
autres » vers `/alarmes`. Vide : la carte n'existe pas (le titre « Tout va bien. » suffit).

Une ligne : icône et barre de la gravité (02 § 2), titre, détail, âge (« depuis 47 min »), actions.

| Action | Bouton | Commande |
|---|---|---|
| `acquitter` | « J’ai vu » | `alarme:<id>`, `acquitter`, `{regle, instance}` |
| `sommeil` | « Plus tard » : 1 h, 8 h, 24 h | `alarme:<id>`, `sommeil`, `{regle, instance, duree_s}` |
| `reprendre` | « Reprendre l’automatique » | unité Shorai : `suspension` = `none` ; automatisme : `automatisme:<id>`, `etat` = `actif` |
| `normal` | « C’est habituel » | préférence `intermittents`, objet ajouté |
| (toujours) | « Voir » | `lien` |

- `ATraiter.id` porte l'objet : `alarme:<regle>:<instance>`, `pause:<automatisme ou objet>`,
  `injoignable:<objet>`, `pile:<objet>`, `source:<nom>`. La commande d'une alarme prend cet identifiant
  pour `objet` : chaque ligne garde ainsi son propre état d'envoi.
- « Voir » ouvre la feuille de l'appareil (`objet`), à défaut `lien`. Pour une alarme, le titre de la carte
  mène déjà à l'écran Alarmes : jamais plus de deux boutons par ligne.
- « Plus tard » : les trois durées s'affichent à sa place, sur la ligne. Un refus se dit sur la ligne.
- « J’ai vu » n'arrête pas l'alarme : la ligne quitte la carte, l'alarme reste dans l'écran Alarmes
  tant qu'elle est active.
- Élément `critique` : bouton « J’ai vu » plein ; ailleurs, contour.

---

## 4. Chiffres

| Bloc | Nombre | Dessous | Jauge | Appui |
|---|---|---|---|---|
| Soleil | `energie.soleil_w` | « 10,6 kWh sur 20 prévus » ; sans plan « 10,6 kWh aujourd’hui » | jour / prévu | `/energie/solaire` |
| Maison | `energie.maison_w` | « 7,9 kWh aujourd’hui » | — | `/energie/usages` |
| Batterie | `energie.soc_pct` | « +3,38 kW », « −440 W », « au repos » sous 15 W | SOC, repère à la réserve | `/energie/batteries` |
| Énergie disponible | libellé de `niveau` | `niveau_detail` | — | `/energie` |

`niveau = null` : « — » et « Prévision indisponible ». Le prévu s'arrondit à l'entier dès 10 kWh.

---

## 5. Favoris

- Tuiles (04 § 3) de la préférence `favoris`, dans l'ordre, 8 au plus.
- Un favori absent du registre ne s'affiche pas ; un favori injoignable garde sa place.
- **« Modifier »** ouvre la feuille « Favoris » (`?favoris=liste`, aussi depuis Plus et la recherche) : la liste avec « Monter », « Descendre »,
  « Retirer », puis une recherche pour ajouter, sauf à huit. L'enregistrement part à chaque geste ; en cas de conflit
  (409), la page reprend la liste en place et dit « La liste a changé sur un autre écran. »

---

## 6. Conseil

`synthese.conseil` : titre avec l'icône `washing-machine` (ou `wind` pour « aérer »), détail, puce
« Prévision ». « Pourquoi ? » déplie les phrases de `pourquoi` sur place. La croix ferme : la page garde
`fin_ts` dans `localStorage["maison.conseil.<genre>"]` et n'affiche plus ce genre de conseil avant cette
heure.

---

## 7. Ruban du jour

Dessin `Ruban` (04 § 6), segments « Aujourd’hui » et « 48 h ». Légende sous le dessin. Le titre de la
carte mène à `/energie/jour`.

---

## 8. Résumés

Quatre rangs : Sécurité, Confort, Lumières, Automatismes, texte de `synthese.resumes`. Un rang dont
l'écran n'est pas encore livré s'affiche sans chevron et ne se clique pas.

---

## 9. La maison

Dessin `Coupe` (04 § 6), segments « Tout », « Température », « Lumières » (choix gardé dans le
navigateur). Appui sur une case : `/pieces/<zone>`. Avant le lot 3, les cases ne se cliquent pas.

---

## 10. États

| Situation | Ce qui se voit |
|---|---|
| Premier chargement | silhouettes de la forme finale |
| Source home-rules muette | « À traiter » le dit ; tuiles et cases en `perime` ; énergie inchangée |
| Source daly-bms-server muette | « Maison », « Soleil », « Batterie » hachurés avec leur âge |
| Pas de plan récent | bloc 4 et avenir du ruban absents, « Prévision indisponible » |
| Commandes désactivées (`etat.commandes` faux) | tuiles sans interrupteur, aucune mention |

---

## 11. À vérifier

1. Mêmes titres, phrases et nombres que `reference_calculs.py` sur les documents enregistrés « calme »,
   « nuit » et « alarme ».
2. Une alarme ajoutée au faux amont apparaît dans « À traiter » et sur la pastille en moins de 7 s ;
   « J’ai vu » la retire de la carte, elle reste dans `/alarmes`.
3. À 1 440 × 900, titre, chiffres, ruban, favoris et « À traiter » tiennent sans défiler.
4. De 360 à 1 920 px, aucun débordement ; ordre des blocs du § 1.
5. L'écran seul pèse moins de 120 Ko compressés.
6. Dix minutes ouvert, onglet visible : pas de fuite (mémoire du tas stable à 5 Mo près), 1 connexion.
