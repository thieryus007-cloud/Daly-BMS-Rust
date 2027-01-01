# Écran Présence

**Question** : qui est dans la pièce, et où ?

| | |
|---|---|
| Routes | `/presence` (tous les radars) ; `/presence/<id>` (en direct), `/passages`, `/reglages` |
| Entrées | menu « Présence » ; carte « Présence » d'une pièce (titrée du nom du radar quand la pièce en a plusieurs) ; feuille d'un radar, « Voir le plan en direct » |
| Sujets | `radars`, `registre` |
| Lot | 14 |
| Source | `santuario-radars` (`contrib/radars`), seul à parler aux cartes des radars |

Un radar par pièce, de deux modèles : **HLK-LD6001A** et **HLK-LD6001B**. Les deux ont le même écran ; seuls leurs
réglages et leurs zones diffèrent. Aucun micrologiciel n'est changé.

---

## 1. Ce que l'écran ne dit jamais

- **Un silence n'est pas une absence.** Radar muet depuis 20 s, ou carte qui répond sans mesurer depuis 30 s :
  « Ne répond plus depuis 09:12. On ne sait pas s'il y a quelqu'un. » Le plan s'éteint, plus personne n'y est
  dessiné, et les automatismes voient un capteur indisponible.
- **Une cible derrière un mur n'est pas comptée.** Elle est dessinée en creux, avec « derrière un mur, non comptée ».
- **Pas de posture ni d'identité.** Le radar donne une position, une hauteur et une vitesse, rien d'autre. Un numéro
  désigne une place dans la liste du moment, pas une personne.

---

## 2. Tous les radars

Une carte par radar : plan réduit en direct, nom, pièce, et « 2 personnes », « Personne depuis 09:12 » ou « Muet depuis
09:12 ». Phrase de tête : le total des radars qui répondent, puis ceux qui se taisent. Deux radars dans
une même pièce voient les mêmes personnes : la pièce compte pour le plus grand des deux nombres.

**Ajouter un radar** :

1. L'utilisateur donne **l'adresse IP**, rien d'autre.
2. L'écran dit le modèle trouvé, les personnes vues à cet instant et les dimensions réglées dans la carte.
3. Il choisit la pièce, garde ou change le nom proposé, et valide. Le radar s'affiche aussitôt.

Rien n'est écrit dans la carte. Une adresse hors de la maison, muette, déjà prise ou qui n'est pas un radar est
expliquée en une phrase. Le radar devient un capteur de présence de home-rules (`radar:<id>`) : Pièces, Sécurité,
journal, écrans muraux et automatismes le voient comme les autres.

---

## 3. Un radar

| Onglet | Contenu |
|---|---|
| Direct | **Plan** vu de dessus (murs, radar, portée, personnes, traînée des 24 dernières places, sens de la marche) ou **Volume** (la pièce se tourne au doigt, à la souris ou aux flèches ; chaque personne à la hauteur mesurée). « Points mesurés » ajoute le nuage brut. À côté : une ligne par personne, et l'état du radar |
| Passages | **Où l'on se tient** : temps passé par carré de 25 cm, sur 24 h, 7 ou 30 jours, une seule teinte ; historique de la présence, jour ou semaine |
| Réglages | voir § 4 |

- Le plan suit les personnes à la seconde ; un déplacement glisse d'une place à l'autre.
- Hachuré : ce que le radar ignore. Le 6001A a une zone **surveillée** (tout le reste est ignoré), le 6001B six zones
  **ignorées**.
- Repère : `u` vers la droite, `v` vers le bas depuis le coin en haut à gauche, `h` au-dessus du sol. Ces axes ont été
  vérifiés sur place : ne pas les changer. « Sens du plan » ne tourne que le dessin.

---

## 4. Réglages

| Carte | Écrit dans | Contenu |
|---|---|---|
| Général | l'application | nom, pièce de la maison, sens du plan, délai avant « pièce vide », adresse IP |
| Pièce | la carte du radar | pose (plafond ou mur), largeur, longueur, hauteur ; au mur, hauteur du radar et distance du mur de gauche. 5 m de côté et 3 m de haut au plus |
| Mesure | la carte du radar | les réglages du modèle, avec ses bornes ; les moins utiles sous « Réglages avancés » |
| Zones | la carte du radar | tracées sur le plan ou au clavier, au plafond seulement |
| Entretien | — | relancer la mesure ; retirer le radar (la carte garde tout) |

- Une valeur part au relâcher et est relue dans la carte. Si elle ne l'a pas prise, l'écran le dit.
- Quand le radar applique autre chose que ce que sa carte garde, la valeur appliquée est écrite sous le réglage.
- Commandes hors service (`[commandes] actives = false`) : tout se lit, rien ne se change.

---

## 5. Fini quand

`scripts/maison-bench/essais/presence.mjs` : deux fausses cartes, le vrai relais, le vrai service.

1. Un radar s'ajoute par sa seule adresse, sans rien écrire dans la carte ; sa pièce est rangée chez home-rules.
2. Le plan bouge avec la personne ; les deux modèles donnent le même écran.
3. Carte muette ou mesure arrêtée : dit en moins de 25 s, jamais « personne » ; tout revient seul.
4. Portée, zone, dimensions, sens et nom : écrits une fois, relus, et l'autre radar n'a rien reçu.
5. Retrait confirmé, carte intacte, pièce libérée. Aucune adresse n'est envoyée aux pages hors des réglages.
6. Aucun défilement de côté à 390 px.
