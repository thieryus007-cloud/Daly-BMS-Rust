# Écran Musique

**Question** : qu'est-ce qui joue, et puis-je lancer de la musique en deux gestes ?

La page complète existe (`:8092/musique/`) et reste la page de référence : bibliothèque, listes, paroles,
imports. Cet écran est sa **télécommande** : rapide, dans la même navigation que la maison.

| | |
|---|---|
| Route | `/musique` |
| Sujets | `musique` ; routes `/musique/{listes,albums,historique,pochette}` du service |
| Lots | 3 (tuile et feuille de l'enceinte), 6 (écran) |

**Toujours sombre**, comme la page existante, menu compris : le thème choisi pour les autres écrans est gardé
et revient en quittant celui-ci. Le bouton de thème n'y figure pas.

---

## 1. Disposition

| Bloc | ≥ 1 200 px | Contenu |
|---|---|---|
| Lecteur | gauche (5) | § 2 |
| Lancer | droite (7) | § 3 |
| Écoutés récemment | droite | 6 derniers titres, chacun une fois ; appui pour rejouer |
| Page complète | en-tête | bouton « Ouvrir la bibliothèque » (icône seule sur téléphone) |

---

## 2. Lecteur

Pochette carrée (320 px, `/api/v1/maison/musique/pochette/<id>`), titre, artiste, album, barre de
position, commandes, volume.

| Commande | Envoi |
|---|---|
| Lecture, pause | `musique:enceinte`, `lecture`, `true` ou `false` |
| Précédent, suivant | `piste` = `precedent`, `suivant` |
| Volume | `volume`, 0 à `volume_max` ; `Glisse`, envoi au relâcher |

- Dans la feuille : pochette de 88 px, mêmes commandes, lien « Lancer une liste ou un album » vers cet écran.
- Sur la tuile : lire et mettre en pause, quand un titre est choisi.
- La position avance seule entre deux messages et se recale à chacun ; **elle ne se déplace pas d'ici**
  (la page complète le permet).
- `etat = absente` : « L’enceinte n’est pas connectée. », commandes grisées. `arret` : « Rien ne joue. » et
  le bloc « Lancer ».
- Volume : affiché en nombre (« 6 sur 15 »), jamais en pour cent, pour garder l'échelle de l'enceinte.
- Titre long : une ligne, coupé ; le nom entier en `title`. Aucun défilement automatique du texte.

---

## 3. Lancer

| Groupe | Source | Commande |
|---|---|---|
| Listes du moment | `listes#/auto` : `cle`, `nom`, `contenu`, `titres` | `jouer`, `{"auto": "<cle>"}` |
| Mes listes | `listes#/listes` : `id`, `nom`, `titres` | `jouer`, `{"liste": <id>}` |
| Albums | `albums` (8, les derniers écoutés d'abord) : `id`, `album`, `artiste`, `pochette_de` | `jouer`, `{"album": <id>}` |
| Écoutés récemment | `historique` : `titre_id`, `titre`, `artiste`, `debut_ts` | `jouer`, `{"titres": [<id>]}` |

Appui : la musique remplace la file. Bouton « … » : « Lire ensuite », « Ajouter à la file » (`ensuite`,
`ajouter`, même contenu). Une liste vide est grisée ; « Mes listes » disparaît s'il n'y en a pas.

---

## 4. Routes du service

| Route | Amont | Rendu |
|---|---|---|
| `/musique/listes` | `HR:/musique/api/v1/musique/listes` | `ListesMusique` : `auto`, `listes` |
| `/musique/albums` | `HR:/musique/api/v1/musique/albums` et `HR:/musique/api/v1/musique/historique?limite=200` | `Album[]`, 8 : l'amont trie par nom, le service met les derniers écoutés d'abord |
| `/musique/historique` | `HR:/musique/api/v1/musique/historique?limite=60` | `TitreEcoute[]`, 6 titres distincts ; `debut_ts` en millisecondes |
| `/musique/pochette/{id}` | `…/titres/{id}/pochette` | octets de l'image, type d'origine, gardée une heure par le navigateur ; 4 Mo au plus |

`id` est un entier, contrôlé avant l'appel ; aucune adresse ne vient de la page.

---

## 5. Règles

- **Aucun son ne part sans un geste** : ni à l'ouverture, ni à la reconnexion, ni pendant un essai. Le
  banc utilise le faux amont.
- Pas de second état du lecteur : tout vient du sujet `musique`.
- Service musique muet : chaque bloc le dit, le reste de la maison fonctionne.
- Les annonces parlées et le réveil sont des automatismes : ils se règlent dans l'écran Automatismes.

---

## 6. À vérifier

1. Lecture, pause, suivant, volume : états « demande » puis confirmés par le flux.
2. Changement de titre depuis la page existante : l'écran suit en moins de 2 s.
3. Service musique arrêté (faux amont) : « L’enceinte n’est pas connectée. », le reste de la maison
   fonctionne.
4. Un titre sans pochette : disque dessiné, pas d'image cassée.
