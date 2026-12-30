# 04 — Composants et dessins

Les pièces dont sont faits tous les écrans. **La maquette
([maquette/maquette.html](maquette/maquette.html)) est le code de départ** : ses classes CSS, ses
fonctions de dessin et sa géométrie se portent telles quelles en composants React, en remplaçant les
données d'exemple. Ce document dit ce que chaque pièce reçoit, comment elle se comporte et ce qui
diffère de la maquette.

---

## 1. Règles

- Un composant par fichier, dans `ui/src/composants/` ; un dessin par fichier, dans `ui/src/dessins/`.
- Un composant qui affiche un point le lit lui-même (`usePoint`) : le parent donne l'identifiant, pas
  la valeur.
- Aucun style en ligne, sauf les variables CSS (`--c`, `--p`, `--l`, `--g`, `--r`, `--h`, `--v`).
- Aucun calcul métier : si une déduction manque, elle s'ajoute au service (01 § 1).
- Les fonctions pures d'un dessin (échelles, chemins, choix d'un libellé) sont exportées et testées
  avec vitest ; le rendu se contrôle par captures (07 § 5).

---

## 2. Structure

| Composant | Propriétés | Comportement |
|---|---|---|
| `Cadre` | `children` | `.app` : rail, `main`, barre du bas. `aria-current="page"` sur l'écran actif. Pastille d'alarmes = `alarmes.resume.a_traiter`. Bandeaux « Liaison coupée » et « Nouvelle version : recharger » au-dessus de `main` |
| `Entete` | `titre`, `phrase`, `droite`, `surtitre` | un seul `h1` par écran |
| `Carte` | `titre`, `lien`, `plus`, `ton`, `plate` | barrière d'erreur intégrée ; `plate` = sans fond |
| `Segments` | `valeurs`, `actif`, `surChoix`, `libelle` | onglets Radix ; flèches gauche et droite ; mémorise le choix si `cle` est donnée (`localStorage`) |
| `Onglets` | `liste` (adresse, texte), `actif`, `libelle` | onglets d'un écran : de vrais liens ; trop large, la rangée défile et l'onglet actif vient au centre |
| `Feuille` | `titre`, `surtitre`, `large`, `surFermeture` | dialogue Radix ; 440 px à droite (660 si `large`, pour un tableau), plein bas sur téléphone ; Échap, le fond et la croix la ferment, le focus revient où il était ; ouverte par l'adresse (`?appareil=`, `?reglages=`, `?champ=`, `?feuille=`). Glisser vers le bas pour la fermer : au lot 3a |
| `Fenetre` | `titre`, `texte`, `action`, `danger` | confirmation ; le focus va sur l'action sans danger |
| `Liste`, `Rang` | `icone`, `titre`, `sous`, `droite`, `vers` | rang entier cliquable s'il mène quelque part ; hauteur 52 |
| `Vide` | `icone`, `texte`, `action` | quand une liste est vide : une phrase, jamais un cadre blanc |
| `Silhouette` | `forme` | avant le premier instantané ; gris fixe, sans animation |

### Navigation

| Rail (≥ 768 px) | Route | Icône | Barre du bas (< 768 px) |
|---|---|---|---|
| Accueil | `/` | `house` | oui |
| Énergie | `/energie` | `zap` | oui |
| Pièces | `/pieces` | `layers` | oui |
| Confort | `/confort` | `thermometer` | dans Plus |
| Lumières | `/lumieres` | `lightbulb` | dans Plus |
| Sécurité | `/securite` | `shield` | oui |
| Présence | `/presence` | `radar` | dans Plus |
| Musique | `/musique` | `music-2` | dans Plus |
| Alarmes (en bas) | `/alarmes` | `bell` | pastille sur Plus |
| Plus (en bas) | `/plus` | `ellipsis` | oui |

Automatismes (`/automatismes`), Appareils (`/appareils`), Système (`/systeme`) et Écrans muraux
(`/kiosque`) sont dans Plus et dans la recherche.

---

## 3. Tuile

La pièce la plus vue : un appareil, son état en deux mots, une action.

```tsx
<Tuile objet="matter:2" />                  // tout vient du registre et des points
<Tuile objet="matter:2" taille="large" />   // écran Lumières : curseur visible, ligne entière
```

`Tuile` choisit son contenu d'après `objet.genre`, son état d'après la qualité des points et la
commande en cours (03 § 7), et son nom court d'après le contexte : dans l'écran d'une pièce, le nom de
la pièce est superflu (« Lampe », « Shorai-32 », « Climat ») : l'écran le lui donne (`nom`).

| Genre | État affiché | Action à droite | Curseur | Appui sur la tuile |
|---|---|---|---|---|
| lampe | « 82 % · 2 700 K » ; « Éteinte » | interrupteur | luminosité | feuille |
| prise | puissance ; « Coupée » ; lave-linge « En marche · 420 W », « Prêt » ; bouilloire « Prête » | interrupteur ; `lock` si protégée ; rien pour tasmota et shelly | — | feuille |
| présence | « Quelqu’un », « Personne depuis 13:18 » | — | — | feuille |
| climat | « 14,8 °C · 70 % » | — | — | feuille |
| mouvement | « Bouge », « Calme depuis 11:42 » | — | — | feuille |
| bouton | « Pile 97 % » ; « Dernier geste 18:07 » au lot 5 | — | — | feuille |
| clim | « Chauffe · 20 °C », « Arrêtée » ; « Manuel jusqu’à 00:00 » se lit sur `CarteClim` et la feuille | — | — | feuille |
| eau | « Chauffe · 52 °C », « 32 °C » | — | — | feuille |
| enceinte | titre, « En pause » ou « Rien ne joue » | lire ou mettre en pause, si un titre est choisi | — | feuille |
| batterie, solaire, énergie | valeur principale | — | — | feuille |

- **Le corps de la tuile est un lien** vers la feuille ; l'action est un bouton à part, au-dessus
  (`position: relative; z-index: 1`). Jamais un bouton dans un bouton.
- **Téléphone, tuiles sur deux colonnes** : l'interrupteur disparaît, le disque devient le bouton
  (`aria-label` « Éteindre Chambre 1 »). Le curseur prend toute la largeur.
- **Lampe allumée** : `lampe marche` et `--l` = `couleurLampe` (03 § 6).
- **Clim** : `--c` = `--m-chaud` en Chaud, `--m-frais` en Froid et Sec, `--s-proc-marche` en
  Ventilation ; eau : `--m-eau`.
- **Lave-linge** : couper pendant un cycle (puissance ≥ 10 W) ouvre `Fenetre`.
- **Protégé** : pas d'interrupteur, `lock`, et dans la feuille « Reste toujours alimenté ».
- **Valeur trop vieille** : classe `perime`, texte « Éteinte, vue il y a 34 min » ; l'action reste
  possible si l'appareil est joignable.

**Tests** (vitest, sur une fonction pure `presenter(objet, valeurs, commande, maintenant)` qui rend
`{classes, icone, nom, etat, action}`) : une ligne par état du § 7 de 03 et par genre ci-dessus.

---

## 4. Commandes

### `Interrupteur`

`role="switch"`. Affiche la valeur **voulue** pendant la demande, la valeur relue sinon. Envoie un état
explicite. Désactivé quand la liaison est coupée ou l'appareil injoignable.

### `Glisse` (luminosité, volume, position)

| Point | Règle |
|---|---|
| Géométrie | hauteur 40 (56 dans la feuille) ; remplissage `--p`, poignée blanche de 3 px |
| Geste | toute la surface répond ; la valeur suit le doigt ; **l'envoi part au relâcher** |
| Pas | 1 % ; flèches 5 %, Page 10 %, Début 1 %, Fin 100 % ; envoi 300 ms après la dernière touche |
| Zéro | la luminosité ne descend pas sous 1 % ; éteindre se fait par l'interrupteur |
| Défilement | `touch-action: pan-y` : un geste vertical fait défiler la page, un geste horizontal de plus de 6 px prend le curseur |
| Accessibilité | `role="slider"`, `aria-valuetext` « 82 pour cent » |
| Pourquoi pas Radix Slider | il prend le curseur au premier contact : un geste vertical réglerait la lampe |
| Lampe éteinte | curseur gris à 0 ; le glisser l'allume à la valeur choisie |
| `relatif` | réglage d'un programme : la barre part de `min`, les flèches avancent d'un `pas`, Page de cinq |
| `fin` | position dans un titre : trait de 6 px et poignée ronde, 28 px de haut pour le doigt |

### `Teinte`

Bande de 2 200 à 6 500 K, bornée par la lampe (`min` et `max` du point `color_temp_k`), au pas de 100 K,
comme la valeur écrite sur la tuile.
Raccourcis : Chaud 2 700, Neutre 4 000, Froid 6 000. « Couleur » n'apparaît que si le registre a un
point `hue_deg` : douze pastilles (30° d'écart, saturation 80 %) et « Blanc ».

### `RegleThermique` (climatiseur)

Une réglette de 10 à 30 °C où se lisent ensemble la pièce, la consigne et la règle.

| Élément | Dessin |
|---|---|
| Échelle | `X(t) = 14 + (L − 28) × (t − 10) / 20` ; graduations 10, 15, 20, 25, 30 |
| Pièce | point plein, « pièce 14,8° » au-dessus |
| Consigne | poignée carrée de 34 px, nombre entier ; se glisse de 17 à 30 |
| Écart à combler | barre `--m-chaud` (ou `--m-frais`) entre la pièce et la consigne, seulement en marche |
| Règle | crochet sous la barre de `relance_sous_c` à `arret_a_c`, « règle 16–18° » |

- `role="slider"`, bornes 17 et 30, `aria-valuetext` « 20 degrés, pièce à 14,8 degrés ».
- Flèches : 1 °C. Gestes regroupés 700 ms, puis une seule commande `reglage` ; la valeur choisie se voit
  tout de suite. Un réglage encore sans preuve repart avec le nouveau : la relecture porte sur tout.
- Au doigt, la poignée se prend après 6 px de côté ; un geste vertical fait défiler la page.
- Si la pièce et la consigne sont à moins de 40 px, l'étiquette de la pièce passe du côté libre.
- Pièce hors de l'échelle : la valeur reste écrite, le point se cale au bord avec un chevron.

### `Verrou` (gâche, plus tard)

« Glisser pour ouvrir » : la poignée doit parcourir 85 % de la largeur en un geste ; elle revient
sinon. Au clavier : Entrée ouvre une `Fenetre` de confirmation. Après l'envoi : « Envoyé », grisé
5 s.

---

## 5. Petites pièces

| Composant | Rôle |
|---|---|
| `Valeur` | un point, son unité, son format (02 § 1) ; `null` → « — » ; périmée → atténuée et âge en `title` |
| `Chiffre` | bloc de l'Accueil : nom et pastille de couleur, nombre, sous-ligne, jauge facultative |
| `Jauge` | barre horizontale `--p`, repère facultatif `--r` ; jamais ronde |
| `Puce` | état court : « Prévision », « Calcul », « Manuel », « Brouillon » |
| `Age` | « il y a 34 min », mis à jour toutes les 10 s par `useMaintenant(10000)` |
| `Pourquoi` | liste chronologique : icône, phrase, heure (écran Confort et feuilles) |
| `AvecTableau` | un graphique, « Voir le tableau » dessous, et retour |
| `Tableau` | nombres à droite, titre de ligne, total facultatif, bouton « Copier » ; défile dans son cadre |
| `Nombre` | chiffres tabulaires, unité atténuée |

`Jauge` porte `role="meter"` avec `aria-valuenow`, `aria-valuemin`, `aria-valuemax`.

---

## 6. Dessins SVG

Communs : `viewBox` à la taille réelle (`useTaille`), donc textes nets et jamais déformés ;
redessinés au changement de largeur ; couleurs par jetons ; identifiants de dégradé uniques
(`useId`). Un dessin sans donnée garde sa place et dit « Pas encore de relevé ».

### `Ruban` (Accueil, Énergie, Kiosque) — fonction `ruban` de la maquette

La journée d'un coup d'œil : soleil et maison en haut, batterie au milieu, usages en bas.

| Partie | Géométrie |
|---|---|
| Hauteur | 262 ; gouttière gauche 36, droite 14 |
| Puissance | y de 12 (haut) à 134 (zéro) ; `palier` (03 § 6) ; 3 ou 4 lignes de grille, l'unité sur la plus haute |
| Batterie | y de 156 à 192, échelle fixe de 40 à 100 % ; sous 40 %, l'échelle passe à 0–100 |
| Blocs d'usage | y 208, hauteur 20, rayon 6 ; plein = passé ou en cours, contour pointillé = prévu |
| Axe | toutes les 3 h ; 6 h sous 560 px ; une étiquette à moins de 40 px de « maintenant » disparaît |
| Maintenant | trait plein, trois points (soleil, maison, batterie), pastille avec l'heure |
| Lumière du jour | dégradé doré très léger entre les premiers et derniers quarts où le soleil prévu dépasse 20 W |

Différences avec la maquette :
- **Aujourd'hui** : domaine de minuit à minuit ; **48 h** : de maintenant − 12 h à maintenant + 36 h,
  avec un filet à chaque minuit : « demain » au prochain, « 0 h » aux autres.
- Les puissances se dessinent à `ts − 7 min 30`, le SOC à `ts` (02 § 1). Le trait passé rejoint la valeur
  directe (`synthese.energie`) à « maintenant », et le trait prévu en repart.
- Une valeur `null` coupe le trait. Un trou ne se relie jamais.
- Option `veille` (page Aujourd’hui seulement) : `passe.soleil_prevu_w`, trait pointillé fin à 55 %, légende
  « Prévu la veille ».
- Le soleil ne se dessine que là où il dépasse 5 W : pas de trait posé sur le zéro la nuit.
- Étiquettes : minimum passé de la batterie, et sa valeur prévue à minuit ; elles s'écartent de 40 px
  de « maintenant » et l'une de l'autre, sinon la moins utile disparaît (le minimum reste).
- Blocs qui se chevauchent : deuxième rangée à y 232, hauteur totale 286.
- Libellé d'un bloc : le plus long de `noms` qui tient (`6,5 px` par lettre + 14), sinon aucun, avec
  `<title>` complet.
- **Sous 560 px**, les blocs en cours et à venir s'écrivent en puces sous le dessin (`.avenir`, 2 au
  plus) : « Eau chaude jusqu’à 14:15 », « Préchauffage 14:30 » (contour pointillé si c'est prévu).

**Lecture** : le pointeur ou le doigt déplace une croix ; bulle de 164 px avec l'heure, « Prévu » si
c'est l'avenir, soleil, maison, batterie. Au clavier : flèches de 15 min quand le ruban a le focus.
Sur téléphone, la bulle reste en haut du dessin, jamais sous le doigt.

**Phrase `aria-label`** : « Aujourd'hui : 10,6 kWh de soleil, batterie entre 82 et 94 %, pleine vers
14:30. »

### `Flux` (Énergie) — fonction `flux`

| Point | Règle |
|---|---|
| Nœuds | soleil, batterie (anneau = SOC), maison ; usages à droite, toujours les cinq, ordre fixe |
| Liens | `flux.soleil_maison`, `soleil_batterie`, `batterie_maison`, puis chaque usage |
| Épaisseur, vitesse | `epaisseur(w)`, `duree(w)` (03 § 6) ; 3 points par lien, décalés d'un tiers |
| Sous 15 W | filet neutre, immobile |
| ≥ 860 px | une seule scène de 392 px de haut |
| 560 à 860 px | scène à gauche, liste des usages à droite |
| < 560 px | scène de 352 px, puis liste des usages |
| Étiquettes | puissance sur chaque lien actif ; énergie du jour au-dessus du soleil et de la maison ; « pleine vers 14:30 » ou « 72 % au plus bas » près de la batterie ; pertes si ≥ 50 W |

Les points avancent toujours dans le sens réel : la batterie se vide vers la maison, jamais
l'inverse. Une valeur `null` : nœud « — », liens neutres. Survol ou focus d'un usage : son lien
s'accentue, les autres s'estompent à 30 %. Appui : la page des usages.

Particules par `offset-path` et animation CSS (plus sobre que `animateMotion` pour le processeur) ;
40 au plus à l'écran.

### `Coupe` (Accueil, Pièces) — fonction `coupe`

Une grille par étage, du 4ᵉ à la Cantina ; extérieurs à droite en pointillé ; trait de sol.

| Case (`Piece`) | Règle |
|---|---|
| Fond | lampe allumée : `eclairee`, `eclairee froide` ; sinon neutre |
| Présence | point plein et anneau en haut à droite, `title` « Quelqu’un » |
| Bas de case | température et icône `flame` ou `snowflake` si la clim marche ; sinon `icone` et `texte` de la synthèse |
| Vide | filigrane ; absente sur téléphone |
| Appui | `/pieces/<zone>` |
| Écran Pièces (`grande`) | 96 px de haut ; une ligne de plus en vue « Tout » : humidité, sinon nombre d'appareils |

Segments « Tout », « Température », « Lumières » :
- **Température** : chaque case prend une teinte de `--m-frais` (≤ 14 °C) à `--m-chaud` (≥ 24 °C), neutre
  à 19 °C, à 22 % d'opacité ; le nombre reste écrit ; sans mesure, case neutre et « — ».
- **Lumières** : seules les lampes comptent ; appuyer sur l'icône d'une case allume ou éteint les
  lampes de la pièce, appuyer ailleurs ouvre la pièce.

### `Bandes` — fonction `passages`

Une ligne par capteur (ou par jour dans une feuille), rectangles aux moments « vrai ». Largeur
minimale 4 px. Deux passages séparés de moins de 2 min se rejoignent. Une présence en cours est en
encre pleine jusqu'à « maintenant ». Au survol : « Cuisine 3, 13:06 à 13:20 ».

### `Cellules` (Batteries)

16 barres. Échelle **resserrée** : de `min − 5 mV` à `max + 5 mV`, avec au moins 20 mV d'étendue, et la
mention « échelle resserrée ». La plus haute et la plus basse se distinguent (`c-max`, `c-min`) et
s'écrivent : « C8 3,322 V · C16 3,310 V ». Survol : numéro et tension.

### `Empile` et `Cuve`

`Empile` : une barre horizontale en parts, écart de 2 px, part minimale 3 px, légende en liste à côté.
`Etincelle` : la petite courbe d'une carte, en SVG (sans ECharts), sans axe, de minuit à minuit ou de `de` à
`jusqua` ; le nombre est écrit dans la carte. Sans `min`, elle part de zéro et se remplit (puissance) ; avec, un
simple trait (température).
`Cuve` : dégradé chaud en haut, température au centre, encoche blanche à droite pour la consigne ; de 20 à
70 °C.
`FeuilleReglages` : les réglages d'un programme ([ecrans/09-automatismes.md](ecrans/09-automatismes.md) § 4).

---

## 7. Graphiques ECharts

Pour les courbes longues et les barres (feuilles, Énergie). Chargé à la demande :
`const { creer } = await import('../dessins/echarts')`, avec seulement `LineChart`, `BarChart`,
`GridComponent`, `TooltipComponent`, `MarkAreaComponent`, `MarkLineComponent`, `DataZoomComponent`,
`AriaComponent` et `CanvasRenderer`.

| Option | Valeur |
|---|---|
| Couleurs | lues une fois par thème dans les variables CSS ; graphique recréé au changement de thème |
| Trait | 2 px, `showSymbol: false`, `sampling: 'lttb'`, `connectNulls: false` |
| Prévision | même couleur, `lineStyle.type: 'dotted'`, bande P10–P90 en aire à 14 % |
| Barres | 24 px au plus, rayon 4 en haut, écart de 2 px entre segments empilés |
| Grille | lignes horizontales seules, 3 à 5 ; axe des heures sans trait |
| Axe Y | un seul ; `scale: true` pour une température ; commence à 0 pour une puissance ou une énergie |
| Bulle | `trigger: 'axis'`, fond `--s-surface`, valeurs formatées par `format.ts`, qualité si différente de mesurée |
| Zoom | molette et pincement seulement avec Ctrl ou deux doigts : la page doit pouvoir défiler |
| Animation | `animation: false` |
| Hauteur | 172 dans une carte étroite, 260 en pleine largeur |

**`Courbe`** `{points, heures, fond?, reperes?}` : `useHistorique`, une couleur par point, `fond` =
périodes ombrées (« chauffe »), `reperes` = lignes horizontales nommées (« relance sous 16° »). `Courbes`
dessine de même des valeurs déjà lues (soleil mesuré et prévu).

**`BarresJour`** `{jours, series}` : production à gauche, consommation empilée à droite, par jour, ou par
mois dans une année ; période en cours à 62 % d'opacité ; valeurs au-dessus si le pas dépasse 62 px ; appui sur
un jour ou un mois : sa page. Un
jour passé sans relevé est tramé, « Pas de relevé ». Dans le même fichier : `MinMax` (segment du plus bas au
plus haut, par jour) et `Barres` (une seule série).

**Vue « Tableau »** : une ligne par instant (au plus 96) ou par jour, mêmes colonnes, chiffres
alignés à droite, bouton « Copier ». C'est elle que lisent les lecteurs d'écran.

---

## 8. Contrôles d'un composant

1. Les treize états (03 § 7) sur la page interne `/composants` (hors navigation, dans le produit : elle
   sert de banc visuel).
2. Clair et sombre, 390, 820 et 1 440 px, sans débordement (`outils/captures.mjs`).
3. Noms longs : « Climatisation : unité extérieure et budget » dans une tuile de 168 px.
4. Valeurs extrêmes : 0 ; 14,8 kW ; −13,3 A ; `null`.
5. Clavier seul, puis `prefers-reduced-motion`.
