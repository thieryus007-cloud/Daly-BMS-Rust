# Écran Appareils, feuille d'un appareil et « Pourquoi ? »

**Question** : où est cet appareil, marche-t-il, et pourquoi a-t-il fait cela ?

| | |
|---|---|
| Route | `/appareils?vue=&genre=&etage=&q=` ; feuille : `?appareil=<objet>` sur n'importe quel écran |
| Sujets | `registre`, `points`, `automatismes`, `synthese` ; ceux du genre ouvert |
| Lots | 3 (liste et feuille), 5 (« Pourquoi ? »), 8 (nom court, favori, masquer) |
| Maquette | `#feuille` |

---

## 1. Liste

- `h1` « Appareils » ; phrase : « 65 appareils, 3 ne répondent pas. »
- Champ de recherche (nom, pièce, étage, genre, identifiant), sans accents ni majuscules ; filtre à chaque
  frappe. Tous les mots comptent ; « sdb » vaut « salle de bain » ; un chiffre seul est un nombre entier.
- Vues (`Segments`) : « Tous », « Injoignables », « Piles », « Masqués » (s'il y en a). Filtres : genre et
  étage, en menus ; tout est dans l'adresse, donc partageable.
- ≥ 768 px : tableau ; en dessous : liste de rangs.

| Colonne | Contenu |
|---|---|
| Appareil | icône du genre, nom, identifiant en petit (`matter:15` ; un capteur BLE montre son nom seul) |
| Pièce | nom long, étage |
| État | même texte que la tuile (04 § 3) |
| Dernier changement | heure du point principal : le flux n'envoie pas un message pour une valeur inchangée |
| Pile | « 86 % », vide sans pile |

Regroupement par étage, dans l'ordre des pièces du registre ; « Sans lieu » en dernier. Appui sur une ligne : la feuille.

**Injoignables** : tout objet dont le point principal est `d = false` (comme sa tuile), plus les objets sans
aucun point (« Jamais vue »). Les intermittents y figurent, avec « Habituel » ; le bouton « Ne plus considérer
comme habituel » retire de la préférence `intermittents`, jamais de la configuration du service.

**Piles** : objets ayant `battery_pct` ou `battery`, de la plus basse à la plus haute, avec `Jauge` ;
sous 15 %, en tête et en gras. Pas de date de fin estimée.

---

## 2. Feuille : structure commune

| Ordre | Partie | Quand |
|---|---|---|
| 1 | icône, nom, « Étage 3, Chambre 1 · allumée depuis 12:58 », bouton Fermer | toujours |
| 2 | commandes | genres commandables ; grisées si injoignable |
| 3 | valeurs principales | selon le genre (§ 3) |
| 4 | « Aujourd’hui » | selon 02 § 9 |
| 5 | « Pourquoi ? » | lot 5, genres du § 5 |
| 6 | « Automatismes liés » | s'il y en a |
| 7 | « Dernières commandes » (repliée) | `GET /commandes?objet=` : heure, geste, résultat, délai |
| 8 | « Détails techniques » (repliée) | tous les points du registre : nom, valeur, unité, qualité, âge ; lien « Fiche complète » (`objet.page`) |
| 9 | « Cet appareil sur les écrans » (repliée, lot 8) | nom court, favori, masquer, « C’est habituel » |

- La feuille s'ouvre par l'adresse (`?appareil=matter:2`), par-dessus n'importe quel écran.
- « Depuis » : `ts` du point principal (`on`, `power`, `occupied`), l'heure du changement et non du dernier message.
  Les départs du tableau répètent leur état à chaque relevé : ni « depuis », ni « Dernier changement ».
- « Aujourd’hui » d'un état s'appelle « Historique », avec le choix « Aujourd’hui » ou « 7 jours ».
- Un objet inconnu : « Cet appareil n’est plus dans la maison. »
- La feuille se ferme par la croix, Échap, l'appui à côté, le geste vers le bas et « retour ».

---

## 3. Feuille : valeurs principales par genre

| Genre | Contenu |
|---|---|
| lampe | ecrans/05-lumieres.md § 4 |
| prise | puissance en grand, énergie du jour, courant, tension ; courbe ; lave-linge : « Dernier cycle : 20:10, 1 h 20 » (dernier bloc du ruban) et le prochain départ conseillé ; bouilloire : réglages du programme |
| prise protégée | mêmes valeurs ; « Reste toujours alimenté : se coupe à la prise elle-même. » |
| départ du tableau (Tongou, Shelly des DEYE) | puissance, énergie du jour, d'hier et depuis la pose, tension, courant, puissance apparente, facteur de puissance ; un interrupteur par relais que home-rules pilote. Couper ouvre toujours une fenêtre : puissance en ce moment, ce qui s’arrête, et le bouton du tableau si le Pi5 ou la box en dépend ; remettre en marche part aussitôt. Deux voies pour les DEYE ; quand la règle les tient coupés, l’écran le dit. Pas de bascule depuis une tuile. Sans propriétaire home-rules : « Se commande au tableau électrique. » |
| présence | « Quelqu’un », depuis ; bandes 7 jours ; éclairement ; pile |
| climat | température, humidité, pression ; deux courbes |
| mouvement | dernier mouvement ; bande ; température du boîtier dans les détails ; pile |
| bouton | pile, automatismes liés ; derniers gestes au lot 5 |
| clim | ecrans/04-confort.md § 3 |
| eau | ecrans/04-confort.md § 4, mode choisi à la main, courbe de la cuve |
| enceinte | ecrans/08-musique.md § 2 |
| batterie, solaire, énergie | huit mesures au plus, les plus lues d'abord ; courbe 24 h ; lien vers l'onglet Énergie |

---

## 4. Réglages d'affichage

Section « Affichage », repliée en bas de la feuille d'un appareil. Chaque réglage vaut pour tous les écrans de la
maison ; ce que la configuration du service impose (appareil masqué, absence habituelle) y est montré, sans pouvoir s'y
défaire.

| Geste | Préférence |
|---|---|
| Nom court (14 caractères) | `courts` ; vide = nom d'origine |
| Ajouter aux favoris | `favoris` ; refusé à 8 : « 8 favoris au plus : retirez-en un d’abord. » |
| Masquer des écrans | `masques` : reste dans Appareils › Masqués ; ses alarmes et ses piles restent signalées |
| Absence habituelle | `intermittents` (aussi « C’est habituel » dans « À traiter ») |

Le vrai nom et la pièce se changent dans la page Appareils existante (« Changer le nom ou la pièce »,
`:8092/#/appareils/lieux`) : ces écrans ne tiennent pas un second registre.

---

## 5. « Pourquoi ? »

`GET /api/v1/maison/pourquoi?objet=&instant=` (`Pourquoi`, [types.ts](../reference/types.ts)). Fichier
`src/pourquoi.rs` : une fonction pure par famille, « documents amont → étapes ». Une étape sans donnée ne
s'écrit pas ; rien ne se devine.

### Climatiseurs et eau chaude

Source : `HR:/api/v1/socle/traces?appareil=toshiba:Shorai-32#/contexte`.

| Étape | Donnée | Phrase |
|---|---|---|
| mesure | `decision_regle.donnees.room_temp_c` | « La pièce était à 15,0 °C. » |
| décision | `decision_home_rules.donnees.raison` | « L’automatisme a décidé : créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C. » |
| demande | `decision_home_rules.donnees.valeur` | « Demandé : chauffage Éco 50 %, 20 °C. » |
| budget | `decision_regle.donnees.avg15_w`, `budget_w` | « Unité extérieure : 493 W en moyenne, pour 900 W permis. » |
| délestage | `shed` vrai dans le plus récent de `etat_regle` et `decision_regle` | « Mise en attente : le budget était atteint. » |
| suspension | `suspended`, `until`, même source | « Réglage manuel en cours, jusqu’au créneau de 00:00. » ; `manual` : « …, sans fin prévue. » |
| commande | `commande.donnees.charge` | « Commande envoyée : consigne 20 °C. » |
| relecture | `relecture.donnees.conforme`, `delai_ms` | « Le climatiseur a confirmé en 0,6 s. » ; « Le climatiseur n’a pas confirmé. » |
| changement | `changement` de moins de 24 h | « Réglage changé depuis la page Toshiba : créneau 00:00 : consigne : 19 → 20. » |

- Étapes triées par heure ; heure de chacune à droite. Contexte demandé à un instant (`instant`, une minute de
  marge) : il rend ce qui valait alors.
- `raison` amont : retirer « (nom-du-programme) » et les mots `on`, `off`, `en relance`, garder le reste.
- Eau chaude : la raison passe par la table du § 2 de 02-donnees.md. Contexte vide après un redémarrage :
  une seule étape, tirée de `eau.raison`.
- DEYE (`deye:relais`) : contexte souvent vide ; étape tirée de `reseaux.micro` : « Coupés : fréquence
  trop haute (51,1 Hz, seuil 51,0). », « Remis en marche. »

### Lampes, prises, enceinte

1. Le dernier changement d'état avant l'instant : `HR:/api/historique?objet=matter:2&cle=on&limite=1`, avec `fin`
   (`lecture` pour l'enceinte).
2. Autour de ce changement, de 10 s avant à 2 s après : les commandes de ces écrans (table `commande`, sauf
   refusées) et les entrées de `HR:/api/journal` dont `actions[]` contient l'objet avec
   `decision = "envoyee"`.
3. La plus récente des deux est la cause (phrases : tableau de 02 § 9), puis « La lampe a répondu en 0,4 s. »
   Sinon : « Allumée à la main ou par un appareil Matter. L’origine n’est pas enregistrée. » (`note`).

### À l'écran

- `question` accordée au genre et à l'état : « Pourquoi chauffe-t-elle ? », « Pourquoi est-elle
  arrêtée ? », « Pourquoi l’eau ne chauffe-t-elle pas ? », « Pourquoi est-elle allumée ? ».
- Composant `Pourquoi` (04 § 5) dans les feuilles des climatiseurs, de l'eau, des lampes, des prises, de
  l'enceinte et de `deye:relais` ; `note` en dernier, atténuée.
- Un moment passé : « Pourquoi était-elle arrêtée à 03:00 ? », « … à 03:00 le 24/12 ? ». Rien de gardé : « La
  maison n’a pas gardé de trace pour ce moment. »
- « À un autre moment » : champ date et heure (30 jours en arrière) ; répond à « Pourquoi Shorai-32
  était-elle arrêtée à 03:00 ? ».
- Lien « Voir la trace complète » vers la chronologie existante de l'appareil (`objet.page`).

---

## 6. À vérifier

1. Les 65 objets s'ouvrent, y compris `matter:19` et `matter:29` (sans point) et les trois capteurs BLE.
2. Recherche « sdb » et « salle de bain » : mêmes lampes et capteurs attendus.
3. « Pourquoi ? » sur trois contextes enregistrés (chauffe, délestage, manuel) et sur un contexte vide.
4. Une lampe allumée par une molette, par une présence, par la page, et à la main : quatre réponses
   justes, dont « L’origine n’est pas enregistrée. »
5. Un identifiant de capteur BLE n'apparaît ni à l'écran, ni dans une capture (il reste dans l'adresse
   `?appareil=`, sur le réseau local).
