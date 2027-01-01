# Écran Pièces

**Question** : comment va cette pièce, et que puis-je y régler ?

| | |
|---|---|
| Routes | `/pieces`, `/pieces/<zone>` (« /pieces/etage-3-chambre-2 ») ; `/pieces/maquette` et `/pieces/plans` : 16-maquette.md |
| Sujets | `registre`, `synthese`, `points` ; puis, selon la pièce, `clim`, `eau`, `batteries`, `reseaux`, `solaire` |
| Lots | 3 ; carte Eau chaude au lot 4, « Pourquoi ? » au lot 5, caméra au lot 9 |
| Maquette | `#piece` ; capture `piece-1440-clair` |

---

## 1. La maison (`/pieces`)

- `h1` « Pièces », phrase `phraseMaison(registre, pieces)` : « Quelqu’un : cuisine 3 et chambre 2. », sinon
  « Personne en ce moment. Dernier passage à 13:18, cuisine 3. »
- Dessin `Coupe` (04 § 6) sur toute la largeur ; ≥ 1 200 px, cases de 96 px de haut, avec une ligne de
  plus : température et humidité, ou nombre d'appareils.
- Téléphone : même liste par étage que l'Accueil.
- Si le Pi5 a une maquette, trois onglets sous la phrase : « En coupe », « Maquette 3D », « Plans » (16-maquette.md).

---

## 2. Une pièce (`/pieces/<zone>`)

**En-tête** : étage en surtitre ; `h1` = nom de la zone ; phrase ; à droite `temperature_c` en grand et
« 70 % d’humidité ». Dessous, les pièces du même étage en `Segments` (liens), la courante active. Sur
téléphone, la rangée défile dans son cadre.

**Phrase** : fonction pure `phrasePiece(piece, clim, lampes, maintenant)`, les deux premières qui
s'appliquent.

| Condition | Phrase |
|---|---|
| clim en Chaud, règle connue | « Chauffage en marche. La règle relance sous 16 °C et s’arrête à 18 °C. » |
| clim en marche, réglée à la main | « Chauffage en marche. Réglage manuel jusqu’à 00:00. » |
| clim en marche, autre | « Climatisation en marche, consigne 20 °C. » |
| clim arrêtée, règle automatique | « Chauffage arrêté jusqu’à 00:00. » (`jusqua`) |
| `presence` vrai | « Quelqu’un est là. » |
| une lampe allumée | « La lampe est allumée. », « Deux lampes sont allumées. » |
| `presence` faux, `dernier_passage` connu | « Personne depuis 13:18. » |
| zone sans appareil | « Aucun appareil dans cette pièce. » |
| rien de tout cela (prises seules) | pas de phrase |

**Cartes**, composées selon les genres présents dans la zone ; un genre absent ne laisse aucun vide.

| Ordre | Genre | Colonne | Contenu |
|---|---|---|---|
| 1 | clim | gauche (7) | `CarteClim` (ecrans/04-confort.md § 2) |
| 2 | eau | gauche | `CarteEau` (ecrans/04-confort.md § 4) ; avant le lot 4, une tuile |
| 3 | climat | gauche | « Température » : courbe, segments 24 h, 3 j, 7 j ; humidité en second dessin ; seuils de la règle en repères |
| 4 | batterie, solaire, énergie | gauche | résumé (§ 3) et lien vers l'écran Énergie |
| 5 | lampe | droite (5) | « Lumière » : tuiles larges ; « Tout éteindre » dès deux lampes allumées |
| 6 | prise | droite | « Prises » : tuiles |
| 7 | clim ou lampe en marche | droite | « Pourquoi ? » (ecrans/06-appareils.md § 5), lot 5 |
| 8 | présence, mouvement, climat, bouton | droite | « Capteurs » : tuiles sur deux colonnes |
| 9 | caméra | droite | dernière image et « En direct » |

- Une seule colonne sous 1 200 px, dans l'ordre 5, 1, 2, 6, 7, 3, 4, 8, 9 : ce qui se commande d'abord.
- Si une seule colonne est remplie, elle prend toute la largeur, tuiles sur trois colonnes.
- Zone inconnue : « Cette pièce n’existe pas. » et le lien vers `/pieces`.
- La carte Température prend le premier capteur de la pièce qui n'est pas `hors_piece` (02 § 8).

---

## 3. Ce que contient chaque pièce

Affectations relevées sur la maison ; elles viennent toujours du registre, jamais du code.

| Zone | Appareils | Cartes attendues |
|---|---|---|
| Cantina, séjour | matter 3, 12 | Prises (lave-linge), Capteurs |
| Étage 1, séjour | matter 13, 36, capteur A6F1 | Lumière, Capteurs |
| Étage 2, cuisine | matter 10, 19, 25, 32, 35 | Lumière (« Jamais vue »), Prises (P3 protégé, plaque), Température, Capteurs |
| Étage 2, salle de bain | matter 7, 11, 28 | Lumière, Capteurs |
| Étage 2, chambre | matter 9, 26 | Lumière (Nanoleaf), Capteurs |
| Étage 3, cuisine | matter 8, 15, 21, 33, toshiba:Shorai-33 | Climatisation, Prises, Capteurs |
| Étage 3, salle de bain | matter 16, 18 | Lumière, Capteurs |
| Étage 3, chambre 1 | matter 2, 5, 20, 27, 31, toshiba:Shorai-31, capteur E818 | Climatisation, Température, Lumière, Capteurs |
| Étage 3, chambre 2 | matter 6, 29, 30, toshiba:Shorai-32, capteur 499C | Climatisation, Température, Lumière, Capteurs |
| Étage 4, salle de bain | lg:chauffe-eau | Eau chaude |
| Étage 4, chambre 2 | matter 24 | Prises |
| Terrasse (extérieur, étage 4) | matter 22, 34, tasmota 2 | Prises, Température |
| Étage 4, technique | bms 1 à 3, victron:*, et112:*, energie:bilan, ats:chint, shelly:1, deye:relais, matter 23, tasmota 3, 4, 5, 7 à 10 | Batteries, Énergie, Prises |
| Jardin 4 | capteur:irradiance, toshiba:budget | Ensoleillement, Unité extérieure |
| Escaliers 1, 2, 3 | matter 14, 4, 17 | Capteurs |
| Étage 1 salle de bain, étage 3 couloir, étage 4 cuisine et chambre 1, jardins 2 et 3 | — | « Aucun appareil dans cette pièce. » |

**Résumé Batteries** (technique) : SOC, puissance, les trois packs en jauges ; « Détail » vers
`/energie/batteries`. **Résumé Énergie** : Soleil, Maison, source du commutateur, état des DEYE ;
« Détail » vers `/energie`. **Ensoleillement** : `irradiance_wm2` et courbe du jour. **Unité
extérieure** : puissance et budget (ecrans/04-confort.md § 5).

---

## 4. Capteurs

| Genre | Tuile | Détail |
|---|---|---|
| présence | « Quelqu’un », « Personne depuis 13:18 » | bande du jour dans la feuille |
| climat | « 14,8 °C · 70 % » | pile dans la feuille |
| mouvement | « Bouge », « Calme depuis 11:42 » | jamais « ouverte » |
| bouton | « Pile 97 % » ; « Dernier geste 18:07 » au lot 5 ; sans relevé « Jamais vue » | automatismes liés dans la feuille |

---

## 5. À vérifier

1. Les 23 zones s'ouvrent ; les cartes sont celles du § 3 (test sur le registre enregistré : la fonction
   pure `composer(zone, registre)` rend la liste ordonnée des cartes).
2. Un objet déplacé de zone change de page au relevé suivant du registre (5 min au plus), sans recharger.
3. `phrasePiece` : une ligne du tableau par cas.
4. Chambre 2 : la lampe intermittente dit « Coupée à l’interrupteur », sans signe d'erreur.
5. Téléphone : la première chose visible est la lampe ou la clim de la pièce.
