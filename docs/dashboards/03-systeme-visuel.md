# 03 — Système visuel

Ce document fixe l'aspect commun à tous les écrans : idée directrice, couleurs, typographie,
grille, mouvement, accessibilité, mots. La référence visuelle est
[maquette/maquette.html](maquette/maquette.html) : l'ouvrir dans un navigateur, les
[captures](maquette/captures) montrent l'attendu. **Le CSS de la maquette se reprend tel quel**, avec
ses noms de classes ; ce document explique les choix et dit ce qui ne se négocie pas.

---

## 1. Idée directrice : « Lumière du jour »

La maison vit au rythme du soleil. L'écran aussi : calme, clair, avec de la lumière là où il s'en
passe.

1. **Calme par défaut.** Quand tout va bien, l'écran est presque neutre : fond gris clair, encre
   sombre, beaucoup d'air. Un coup d'œil de trois secondes suffit : le titre le dit en une phrase.
2. **L'encre pleine veut dire « en marche ».** Une icône sur fond d'encre est active, sur fond pâle
   elle est arrêtée. Pas de vert « tout va bien ».
3. **La couleur dit quelque chose ou n'est pas là.** Une lampe allumée montre sa vraie couleur ; le
   soleil, la batterie et la maison gardent la leur partout ; le chaud et le froid ont la leur.
4. **Les couleurs d'alarme sont réservées aux alarmes** (règle ISA-101 du socle). Un bouton, un
   graphique ou une décoration n'est jamais rouge ni orange d'alarme.
5. **Le temps est une matière.** Passé en trait plein, présent en trait vertical, avenir en
   pointillé : la même règle dans tous les dessins.
6. **La maison est une coupe.** Les étages sont empilés comme en vrai, jardins et escaliers à
   droite. On y voit où il fait clair, où il fait chaud, où il y a quelqu'un.

**Ce que l'écran doit faire ressentir** : la maison va bien, et je comprends pourquoi.

---

## 2. Couleurs

Deux familles. Les jetons `--s-*` viennent du socle, servis par `/socle/design-tokens.css` : ne pas les
recopier. Les jetons `--m-*` sont propres à ces écrans, dans `styles/jetons.css`.

### Neutres et texte (socle)

| Jeton | Rôle | Clair | Sombre | Contraste du texte |
|---|---|---|---|---|
| `--s-fond` | fond de page | `#eef1f4` | `#12161c` | |
| `--s-surface` | carte, tuile, barre | `#ffffff` | `#1a2028` | |
| `--s-surface-2` | case, champ, disque d'icône | `#f6f8fa` | `#212833` | |
| `--s-bordure` | filet, contour, grille | `#d4dae1` | `#313a47` | |
| `--s-texte` | texte, valeurs | `#1c2430` | `#e3e8ee` | 15,6 et 13,3 |
| `--s-texte-attenue` | sous-titres, axes, unités | `#5d6878` | `#929dad` | 5,7 et 6,0 |
| `--s-accent` | focus, liaison, commande en cours | `#2a5fb8` | `#7fb0ff` | 6,1 et 7,5 |

### Marche et arrêt

| Jeton | Rôle | Clair | Sombre |
|---|---|---|---|
| `--m-marche-fond` / `--m-marche-encre` | icône active, interrupteur, onglet, bouton principal | `#1c2430` / `#ffffff` | `#e3e8ee` / `#12161c` |
| `--m-lueur` (triplet RVB) | halo d'une lampe allumée | `255 188 92` | `255 176 72` |

Une lampe dont on connaît la couleur remplace `--m-lueur` par la sienne (`--l`, triplet RVB) :
fonction `couleurLampe(point)` du § 6.

### Énergie : une couleur par entité

L'ordre est fixe et ne se recycle jamais : un filtre qui retire une série ne repeint pas les autres.

| Entité | Jeton | Clair | Sombre | Contraste sur la carte |
|---|---|---|---|---|
| Soleil | `--m-solaire` | `#f2a600` | `#d28e05` | 2,1 / 5,9 |
| Batterie | `--m-batterie` | `#00b894` | `#00a888` | 2,5 / 5,4 |
| Maison | `--m-maison` | `#257de0` | `#338ced` | 4,1 / 4,8 |
| Réseau | `--m-reseau` | `#8a2f8f` | `#c878cf` | 7,3 / 5,5 |
| Eau chaude | `--m-eau` | `#f47230` | `#e76624` | 2,9 / 4,9 |
| Climatisation | `--m-clim` | `#6a4ce2` | `#9887ef` | 5,6 / 5,5 |
| Électroménager | `--m-electro` | `#ee7fac` | `#e24d8b` | 2,5 / 4,4 |
| Froid | `--m-froid` | `#008a17` | `#0aac23` | 4,5 / 5,4 |
| Autres | `--m-autres` | `#8a94a3` | `#6f7a89` | 3,1 / 3,8 |
| Chaleur | `--m-chaud` | comme eau chaude | | |
| Fraîcheur | `--m-frais` | comme maison | | |

Palette vérifiée pour les daltonismes, en clair et en sombre, dans l'ordre d'empilement
eau, clim, électroménager, froid, autres, puis soleil, batterie, réseau. **En clair, quatre couleurs sont sous 3 : 1** (soleil,
batterie, eau, électroménager) : une série n'est donc jamais reconnaissable à sa seule couleur. Elle
porte une étiquette ou une légende, et chaque graphique a sa vue « Tableau ».

### Alarmes et qualité (socle)

| Sens | Jeton | Usage |
|---|---|---|
| Critique, haute, moyenne, basse | `--s-alarme-*` | barre gauche de « À traiter », icône, pastille |
| En sommeil | `--s-alarme-sommeil` | icône `bell-off` |
| Texte posé sur une couleur d'alarme | `--m-sur-alarme` `#231a08`, `--m-sur-critique` blanc puis `#12161c` | pastille, bouton destructif |
| Estimée, prévue, périmée | `--s-qualite-*` | contour des puces, hachures |

**Règles**
- Le texte est toujours en `--s-texte` ou `--s-texte-attenue`, jamais dans la couleur d'une série.
- Une couleur est toujours doublée d'un mot, d'une icône ou d'une forme.
- Pas de couleur écrite dans un composant : seulement des jetons.
- Pas de dégradé décoratif. Trois dégradés existent, et disent quelque chose : la lueur d'une lampe,
  la cuve d'eau (chaud en haut), le jour derrière le ruban.

---

## 3. Typographie

Inter, servie par le Pi5 (`/socle/inter.woff2`), graisses 400 à 700. Chiffres tabulaires (`.tab`)
pour toute valeur qui change.

| Rôle | Classe | Taille / ligne | Graisse | Téléphone |
|---|---|---|---|---|
| Titre d'écran | `h1` | 34 / 40 | 640, −0,022 em | 27 / 32 |
| Très grand nombre | `.geant` | 40 / 46 | 600 | idem |
| Nombre | `.val`, `.grand` | 30 / 38 | 620 | 21 / 28 dans `.chiffre` |
| Titre de carte | `h2` | 15 / 20 | 650 | idem |
| Texte | `body` | 15 / 22 | 400 | idem |
| Nom de tuile | `.nom` | 14 / 19 | 600 | idem |
| Secondaire | `.petit` | 13 / 18 | 400 | 12 / 16 dans `.chiffre` |
| Mineur, axes | `.mini` | 12 / 16 | 400 | idem |
| Barre de navigation | | 11 / 14 | 500, active 650 | idem |

Aucun texte sous 11 px. Pas de capitales sur un mot entier. L'unité est plus petite et atténuée
(`4,82` puis `kW`). Un nom trop long se coupe par « … » avec le nom complet en `title`.

---

## 4. Grille, espaces, ruptures

| Mesure | Valeur |
|---|---|
| Largeur utile maximale | 1 560 px, centrée |
| Marge d'écran | 28 px ; tablette 20 ; téléphone 16 |
| Colonnes | 12, gouttière 20 (14 sur téléphone) |
| Carte | rayon 20, intérieur 18 / 20 / 20 |
| Tuile | rayon 16, hauteur minimale 72 (64 sur téléphone), écart 12 |
| Feuille et fenêtre | rayon 28 |
| Pas d'espacement | 4, 6, 8, 10, 12, 14, 18, 20, 26 |

| Rupture | Disposition |
|---|---|
| ≥ 1 200 px | rail à gauche (88 px), deux colonnes (8 + 4, ou 7 + 5) |
| 768 à 1 199 px | rail, une colonne ; l'ordre suit `order` |
| < 768 px | barre en bas (5 entrées), une colonne, tuiles sur deux colonnes, disque = bouton |

- **Aucun défilement horizontal**, à aucune largeur de 360 à 3 840 px. Un groupe de segments trop
  large défile dans son propre cadre.
- La barre du bas respecte `env(safe-area-inset-bottom)` ; `main` garde 100 px libres en dessous.
- **Densité** : à 1 440 × 900, l'Accueil montre sans défiler le titre, les 4 chiffres, le ruban, les
  favoris et « À traiter ».

---

## 5. Mouvement

Le mouvement explique, il ne décore pas.

| Objet | Mouvement |
|---|---|
| Interrupteur | 180 ms, fond et pouce |
| Commande en cours | barre de 3 px au bas de la tuile, va-et-vient de 1,1 s, jusqu'à la confirmation |
| Flux d'énergie | points le long du lien, 0,9 à 6 s selon la puissance (04 § 6) |
| Feuille | entre par la droite (par le bas sur téléphone) en 220 ms, sort en 160 ms, `cubic-bezier(.2,.8,.2,1)` |
| Changement d'écran, valeur qui change | aucun |

Avec `prefers-reduced-motion` : plus aucune animation ; les points du flux deviennent des chevrons
immobiles orientés, la barre de commande devient un trait plein.

Rien ne bouge en dehors de l'écran visible : les animations s'arrêtent quand l'onglet est caché ou
que le dessin sort de la vue (`IntersectionObserver`).

---

## 6. Fonctions visuelles communes

`couleurLampe(point)` donne le triplet `--l` :

| Cas | Couleur |
|---|---|
| `color_mode = ct` ou lampe blanche | interpolation : 2 200 K `255 168 74`, 2 700 K `255 188 92`, 3 500 K `255 214 150`, 4 500 K `236 236 240`, 5 500 K `190 210 255`, 6 500 K `150 184 255` |
| `color_mode = hs` | teinte et saturation, luminosité HSL fixée à 66 % |
| inconnu | `--m-lueur` |

`epaisseur(w)` = `clamp(1,5 ; 1,5 + 6 × √(w / 3000) ; 8)` px ; `duree(w)` =
`clamp(0,9 ; 6 − 5 × min(w / 3000 ; 1) ; 6)` s ; un lien sous 15 W est un filet neutre immobile.

`palier(max)` : plus petit de 2, 4, 6, 8, 10, 12, 15 kW qui contient la plus grande valeur affichée,
fourchette comprise.

---

## 7. États d'une donnée et d'une tuile

Treize états, dessinés dans la maquette (`#composants`). Aucun ne repose sur la couleur seule.

| État | Classe | Signe |
|---|---|---|
| Arrêt | — | disque pâle, « Éteinte » |
| Marche | `marche` | disque plein ; lampe : `lampe marche` et halo |
| Couleur réelle | `--l` | halo de la couleur de la lampe |
| Commande envoyée | `demande` | barre animée, texte « Allumage… » |
| Sans confirmation | `echec` | contour épais, « Pas de réponse », bouton « Réessayer » |
| Périmée | `perime` | hachures, âge, icône `clock-3` |
| Jamais reçue | `absent` | contour vide, « — » |
| Injoignable | `absent` | contour vide, « Injoignable depuis… », icône `cloud-off` |
| Protégé | `marche` | icône `lock` à la place de l'interrupteur, « toujours alimenté » |
| Manuel | `marche` | puce « Manuel » et heure de fin |
| Calculée | — | puce « Calcul » |
| Prévue | — | puce à contour pointillé « Prévu » |
| En alarme | `marche`, `--c` d'alarme | icône d'alerte, texte de l'alarme |

**Intermittente** (lampe coupée à l'interrupteur) : `absent`, « Coupée à l’interrupteur », sans icône
d'erreur, sans âge.

---

## 8. Accessibilité

- **Contraste** : texte ≥ 4,5 : 1, texte de 24 px ou plus et éléments utiles ≥ 3 : 1 (WCAG 2.2 AA).
- **Cibles** : 44 × 44 px sur téléphone et tablette, 24 × 24 px au moins ailleurs.
- **Clavier** : tout est atteignable dans l'ordre de lecture ; focus visible de 3 px ; lien « Aller au
  contenu » en premier ; Échap ferme feuille et fenêtre ; le focus revient à l'élément d'origine.
- **Composants natifs ou Radix** : `button`, `a`, `dialog` (Radix), curseur (Radix), onglets (Radix).
  Interrupteur : `role="switch"` et `aria-checked`.
- **Dessins** : `role="img"` et une phrase `aria-label` qui dit l'essentiel (« Le soleil donne 4,82
  kilowatts : 3,38 vers la batterie, 1,24 vers la maison ») ; vue « Tableau » pour tout graphique.
- **Annonces** : une seule zone `aria-live="polite"`, pour le résultat d'une commande et une nouvelle
  alarme. Jamais pour une valeur qui bouge.
- **Zoom à 200 %** et texte agrandi : rien ne se chevauche, rien n'est coupé.
- **Langue** : `<html lang="fr">`.

---

## 9. Thème

**Sur chaque page, un bouton bascule entre clair et sombre** (`BoutonTheme`) : en bas du menu sur
ordinateur et tablette, dans l'en-tête sur téléphone. Il dit ce qu'il fera : « Sombre » avec une lune,
« Clair » avec un soleil. Seuls Musique et Kiosque n'en ont pas : ils sont toujours sombres.

| Règle | Détail |
|---|---|
| Trois états | Automatique (celui de l'appareil), Clair, Sombre ; choix complet dans « Plus » |
| Un appui | l'autre aspect ; s'il est celui de l'appareil, le choix redevient Automatique : la page suivra de nouveau le jour et la nuit |
| Portée | toutes les pages de la maison dans ce navigateur, `:8080` et `:8092` comprises ; un autre onglet suit dès qu'il revient au premier plan |
| Mémoire | cookie `santuario_theme` (il vaut pour tous les ports ; `crates/socle/interface/theme.js` lit et écrit le même) ; `?theme=clair` ou `?theme=sombre` l'impose sans le garder (captures, écrans muraux) |
| Pages existantes | même menu, mêmes jetons, même bouton (`crates/socle/interface/`) ; la bibliothèque musicale est toujours sombre |

Le thème sombre se pose par `<html data-theme="sombre">`, comme dans home-rules.

`index.html` n'a pas de script en ligne : `main.tsx` pose l'attribut avant le premier rendu, et
`<meta name="color-scheme" content="light dark">` évite l'éclair blanc.

Le thème sombre est **choisi**, pas inversé : ses couleurs sont dans les tables du § 2. Musique et
Kiosque sont toujours sombres.

---

## 10. Mots

Un écran se lit comme on parle.

| On écrit | On n'écrit pas |
|---|---|
| Tout va bien. | Système nominal, 0 alarme |
| Batterie 85 % | SOC 85 % |
| Soleil sans emploi | Écrêtage, puissance écrêtée |
| Chargeur solaire Est-sud-est | MPPT 273 (gardé dans « Détails techniques ») |
| Au plus bas : 72 %, demain vers 10:00 | SOC min prévu 72 % @ 10:00 |
| Coupée à l’interrupteur | Offline, indisponible |
| Pas de réponse | Timeout, erreur 502 |
| Manuel jusqu’à 00:00 | Override actif (next_slot) |
| Pourquoi ? | Trace de décision |

- Phrases courtes, présent, voix active. Un point à la fin d'une phrase, aucun à la fin d'un
  libellé.
- Un bouton dit ce qu'il fait : « Allumer », « Reprendre l’automatique », jamais « OK » ni
  « Valider ».
- Une confirmation dit la conséquence : « Le lave-linge tourne (420 W). Couper le courant
  l’arrête. » avec « Couper » et « Laisser tourner ».
- Une erreur dit quoi faire ensuite.
- Une prévision se dit au futur ou avec « prévu », jamais comme un fait.
- Pas d'exclamation, pas d'emoji.

---

## 11. À ne pas faire

- Un mur de jauges rondes ; un graphique à deux échelles verticales ; un camembert.
- Mettre une carte dans une carte, ou un titre au-dessus d'un seul élément évident.
- Une icône de couleur « pour faire joli » ; des ombres fortes ; du verre dépoli ; du néon.
- Montrer tout ce qui est mesuré : une valeur affichée répond à une question de la page.
- Faire clignoter. Seul un appel au portier attire l'œil par un mouvement lent.
- Remplacer une valeur inconnue par 0, ou par la dernière sans le dire.
- Une notification (« toast ») pour une réussite : l'élément lui-même le montre.
