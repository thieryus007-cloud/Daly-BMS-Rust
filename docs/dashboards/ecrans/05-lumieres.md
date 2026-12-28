# Écran Lumières

**Question** : qu'est-ce qui est allumé, et puis-je tout éteindre d'un geste ?

| | |
|---|---|
| Route | `/lumieres` |
| Sujets | `registre`, `points`, `automatismes`, `synthese` |
| Lot | 3 |
| Maquette | `#lumieres`, `#feuille` ; capture `feuille-1440-clair` |

---

## 1. Disposition

- `h1` « Lumières » ; phrase `phraseLumieres(lampes)` : « Deux lampes allumées. », « Toutes les lampes sont
  éteintes. » ; puis, s'il y a lieu, « Une lampe ne répond pas. » (hors intermittentes).
- À droite, « Tout éteindre », seulement si une lampe est allumée.
- Une section par étage qui a des lampes, du plus haut au plus bas ; tuiles larges, 3 par ligne, 2 en
  tablette, 1 sur téléphone. Dans une section, ordre des zones puis du nom.
- Section avec deux lampes allumées ou plus : « Éteindre l’étage ».

---

## 2. Tuile d'une lampe

| Situation | Texte | Commandes |
|---|---|---|
| Allumée | « 82 % · 2 700 K » ; Nanoleaf en couleur : « 30 % · bleu » | interrupteur, curseur |
| Éteinte | « Éteinte » ; pilotée : « Éteinte · automatique » | interrupteur, curseur à 0 |
| Injoignable | « Injoignable depuis 17:33 » | aucune |
| Intermittente et absente | « Coupée à l’interrupteur » | aucune |
| Jamais vue (`matter:19`) | « Jamais vue » | aucune |

- **« automatique »** : un automatisme `actif` dont `objets` contient à la fois cette lampe et un capteur
  de présence ou une heure de déclenchement.
- Sur la tuile, un blanc s'écrit en kelvins, à la centaine ; son nom est dans la feuille.
- **Noms des blancs** : au-dessous de 3 300 K « blanc chaud », de 3 300 à 5 000 K « blanc neutre », au-delà
  « blanc froid ».
- **Nom d'une couleur** (`hue_deg`, saturation ≥ 20 %) : rouge 345–15, orange 15–45, jaune 45–70, vert
  70–160, turquoise 160–190, bleu 190–255, violet 255–290, rose 290–345.
- Régler la luminosité d'une lampe éteinte l'allume (c'est la commande Matter) ; régler sa teinte ne
  l'allume pas, la teinte s'appliquera à l'allumage.

---

## 3. Tout éteindre

1. Un appui, sans confirmation : c'est réversible. Bandeau aussitôt : « Extinction de 3 lampes… ».
2. Une commande `on = false` par lampe allumée, quatre en parallèle au plus.
3. Bandeau : « 3 lampes éteintes. » avec « Annuler » pendant 10 s : `on = true` sur les mêmes lampes
   (elles retrouvent leur luminosité).
4. Une lampe qui n'a pas confirmé : « 2 lampes éteintes, Chambre 1 ne répond pas. »

Le bouton ne touche ni aux prises, ni aux automatismes : une lampe pilotée par un capteur se rallumera à
la prochaine présence.

---

## 4. Feuille d'une lampe

Dans l'ordre : interrupteur ; `Glisse` haute (luminosité) ; `Teinte` (si `color_temp_k` se commande) ;
« Couleur » (si le point `hue_deg` existe) ; « Aujourd’hui » (bande d'allumage et « allumée 1 h 24 ») ;
« Pourquoi est-elle allumée ? » (lot 5) ; « Automatismes liés » ; « Détails techniques ».

**Automatismes liés** : ceux dont `objets` contient la lampe. Une phrase par automatisme (son nom), et
un interrupteur de pause pour ceux de `[commandes] pausables`, avec la mention « En pause, le capteur
n’allume plus cette lampe. »

---

## 5. À vérifier

1. Les 6 lampes, dans leurs six situations (§ 2), en clair et en sombre.
2. « Tout éteindre » avec une lampe muette : le bandeau dit laquelle ; « Annuler » ne rallume que les
   lampes éteintes par le geste.
3. Glisser verticalement sur un curseur fait défiler la page, sans changer la lampe.
4. Une lampe allumée par un bouton mural change à l'écran en moins de 700 ms (faux amont).
5. Au clavier : Tab, flèches, Entrée ; le lecteur d'écran dit « Chambre 1, luminosité, 82 pour cent ».
