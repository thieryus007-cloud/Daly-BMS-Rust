# Écran Musique

**Question** : qu'est-ce qui joue, et puis-je lancer de la musique en deux gestes ?

La page complète existe (`:8092/musique/`) et reste la page de référence : bibliothèque, listes, imports.
Cet écran est sa **télécommande**, dans la même navigation que la maison : le lecteur y a les mêmes
commandes que la carte de lecture de la page complète.

| | |
|---|---|
| Route | `/musique` |
| Sujets | `musique` ; routes `/musique/…` du service (§ 4) |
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

- **Badge** sur la pochette, `titre.qualite` : « YouTube Music », ou le format du fichier (« FLAC 16/44,1 »).
- **Pochettes voisines** : le titre d'avant et celui d'après dépassent derrière la pochette ; un appui sur l'une
  lance ce titre (`aller`). Absentes en lecture aléatoire, car l'enceinte ne dit pas quel titre vient ensuite, et
  quand la source n'est pas la file.

| Commande | Envoi |
|---|---|
| Lecture, pause | `musique:enceinte`, `lecture`, `true` ou `false` |
| Précédent, suivant | `piste` = `precedent`, `suivant` |
| Volume | `volume`, 0 à `volume_max` ; `Glisse`, envoi au relâcher |
| Couper le son | `volume` = 0 ; second appui : le volume d'avant (3 s'il n'est pas connu) |
| Position dans le titre | `position`, en millisecondes ; `Glisse` fin, envoi au relâcher, flèches 5 s, page 30 s |
| Lecture aléatoire, répétition | `mode`, `{"aleatoire": bool, "repetition": "non" \| "tout" \| "titre"}` ; la répétition tourne non → toute la file → ce titre |
| Favori | `favori`, `{"titre": <id>, "favori": bool}` |
| Ajouter à une liste | `POST /musique/ranger` : une de mes listes, ou une nouvelle ; un titre déjà présent n'est pas mis deux fois |
| Supprimer le morceau | `POST /musique/supprimer/{id}`, après confirmation ; puis « Remettre » pendant 10 s |
| Remettre la lecture d'avant | `restaurer`, `true` ; bouton présent seulement si `a_restaurer` |
| File d'attente : choisir, monter, retirer | `aller`, `retirer` : `{"piste", "adresse"}` ; `deplacer` : la même chose et `devant` |

`adresse` accompagne toujours le rang : si la file a changé entre-temps, le service musique refuse au lieu
d'agir sur un autre titre.

**Paroles** et **file d'attente** s'ouvrent à la place de la pochette, un volet à la fois.

- Paroles : cherchées seulement à l'ouverture du volet. La ligne en cours est en gras et reste au milieu ;
  un défilement à la main est respecté 5 s. « Plus tôt », « Plus tard » : 0,5 s par appui, 30 s au plus,
  gardé avec le titre. L'enceinte donne sa position à la seconde près : la page la relit au moment où la
  seconde change et retombe à environ 0,1 s (`ecrans/musique/calage.ts`), puis une lecture toutes les 30 s.
- File : à partir du titre qui précède celui en cours, 100 titres au plus ; relue après chaque geste et à
  chaque changement de titre.
- Supprimer : la fenêtre dit d'abord ce qui part (« Ses 2 fichiers partent à la corbeille… 48 Mo »). Les fichiers vont
  dans la corbeille du service de musique, gardée 30 jours ; le titre quitte les listes et la file. Un titre
  YouTube Music est seulement retiré de la bibliothèque. La corbeille se consulte et se vide dans la page complète.
- Position, ordre de lecture : grisés quand la source n'est pas la file (radio, téléphone, télévision).
  Favori, liste, suppression : grisés quand le titre n'est pas dans la bibliothèque.

- Dans la feuille : pochette de 88 px, mêmes commandes, lien « Lancer une liste ou un album » vers cet écran.
- Sur la tuile : lire et mettre en pause, quand un titre est choisi.
- La position avance seule entre deux messages et se recale à chacun. Dans la feuille elle ne se déplace
  pas : cet écran le permet.
- `etat = absente` : « L’enceinte n’est pas connectée. », commandes grisées. `arret` : « Rien ne joue. » et
  le bloc « Lancer ».
- Volume : affiché en nombre (« 11 sur 100 »), jamais en pour cent, pour garder l'échelle de l'enceinte.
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
| `/musique/file` | `…/lecteur/file` | liste de `piste`, `adresse`, `titre`, `artiste`, `duree_ms` |
| `/musique/voisins` | `…/lecteur/file` et `…/lecteur` | `avant`, `apres` : `piste`, `adresse`, `titre`, `id` (pochette) ; `null` au bord de la file |
| `/musique/copies/{id}` | `…/titres/{id}/copies` | ce que la suppression emporte : `titre`, `jours`, `copies` (`source`, `fichier`, `octets`) ; aucun chemin |
| `POST /musique/supprimer/{id}` | `…/titres/{id}/supprimer` | `titre`, `corbeille` (numéro à donner pour remettre) |
| `POST /musique/remettre/{id}` | `…/corbeille/{id}/remettre` | `remis` |
| `/musique/position` | `…/lecteur` | `titre` (id), `lecture`, `position_ms`, lus à l'instant ; volet Paroles seulement |
| `/musique/paroles/{id}` | `…/titres/{id}/paroles` | `etat` (`synchro`, `texte`, `instrumental`, `absentes`, `inconnu`), `texte`, `lignes` (`ms`, `texte`), `decalage_ms` ; `POST` `{"decalage_ms"}` garde le décalage |
| `POST /musique/ranger` | `…/listes/{id}` ou `…/listes` | `{"titre", "liste"}` ou `{"titre", "nom"}` → `ajoutes` (0 : déjà dans la liste) |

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
5. Suppression : rien ne part sans confirmation ; « Remettre » rend le titre ; un refus du service est montré tel quel.
6. Chaque commande du § 2 : un seul envoi, avec la valeur annoncée ; rien sans un geste
   (`essais/lecteur.mjs`, ordinateur et téléphone).
