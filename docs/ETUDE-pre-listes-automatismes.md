# Étude — pré-listes d'automatismes et de tables de décision

Demande de l'utilisateur (25/12) : « Analyser ce que nous avons implémenté comme automatismes et
tables de décision. Analyser les besoins possibles à partir de l'ensemble des appareils en place
et dans l'onglet Automatismes, faire les deux pré-listes et proposer, en plus de la création d'un
nouvel automatisme ou d'une table de décision, la possibilité de choisir parmi ces pré-listes. »

Statut : décisions de l'utilisateur prises le 25/12 (§ 6) ; réalisé (39a1221), en production depuis le 25/12 13:38 UTC (§ 5). Ensuite : réveil progressif, veille (modèles à écrire), portes à la fin de l'essai des capteurs ; modèles Passage et Maison vide et outils MCP `lister_besoins` et `lire_modele` faits.

## 1. Ce qui est en place

24 automatismes dans home-rules : 18 graphes (dont 4 tables de décision évaluées par un
programme) et 6 programmes Logic-Mesh. La fenêtre « Nouveau » de l'onglet Automatismes propose
déjà des modèles (`ui/src/modeles.ts`) : graphes « Vide », « Bouton → marche/arrêt »,
« Molette → lampe », « Présence → lampe » ; programmes « Vide », « Présence → lampe » (curseurs,
depuis `exemples/modele-presence-lampe.json`). Les objets se choisissent par rôle, filtrés par
genre. « Dupliquer » copie un automatisme sans changer ses objets.

| Famille | Automatismes et tables | Motif réutilisable |
|---|---|---|
| Boutons et molettes | `bouton-chambre`, `molette-b1-canal1`, `molette-b2-canal1` (brouillon) | appui → marche/arrêt ; touche 2 → éteindre la pièce (action de groupe `zone`) ; rotation → luminosité |
| Éclairage | `presence-sdb2`, `presence-sdb3` (brouillon), `veilleuse-nanoleaf` (brouillon) | présence et luminosité → allumer, absence tenue → éteindre ; coucher du soleil / heure fixe |
| Appareils sur prise | `bouilloire-programme` (et l'ancien graphe `bouilloire-arret`), `lave-linge-fin`, `lave-linge-programme` + table `lave-linge-conseil` | puissance tenue → coupure puis réarmement ; fin de cycle (au-dessus puis sous un seuil) → message ; conseil de départ d'après le plan du planificateur |
| Surveillance | `surveillance-froid`, `piles-faibles` (brouillon), `chambre2-froid-nuit` (brouillon) | injoignable ou à l'arrêt tenu → message ; seuil de batterie → message, un par jour ; seuil de température la nuit → message, un en 12 h |
| Règles reprises d'`energy-manager` (prioritaires) | `chauffe-eau-programme` + table `chauffe-eau-observation` ; `shorai-31/32/33-programme` + table `shorai-decision` ; anciens graphes inactifs | décision publiée appliquée par `energy-manager` ; propre à chaque appareil |

## 2. Appareils en place, par pièce

| Pièce | Détecteurs de présence | Lampes | Boutons | Prises | Climat et capteurs |
|---|---|---|---|---|---|
| Escaliers 1, 2, 3 | 3 (`matter:14`, `4`, `17`) | — | — | — | — |
| Cantina-séjour | `matter:12` | — | — | lave-linge `matter:3` | — |
| Séjour étage 1 | `matter:13` | Séjour-1 `matter:36` | — | — | capteur de porte BLE |
| Chambre étage 2 | `matter:9` | Nanoleaf L1 `matter:26` | — | — | — |
| Cuisine étage 2 | `matter:10` | KAJPLATS `matter:19` | — | P3 congélateur `matter:25` (protégée), plaque `matter:32` | TempCuisine2 `matter:35` |
| Salle de bain étage 2 | `matter:11` | Éclairage SDB2 `matter:7` | B2 vert `matter:28` | — | — |
| Chambre 1 étage 3 | — | Lumière Thiery `matter:2` | BILRESA `matter:5`, B1 `matter:27` | — | Shorai-31, Temperature-31 `matter:31`, Thingy:53 `matter:20`, capteur BTHome |
| Chambre 2 étage 3 | — | Lumière Viviana `matter:6` | B3 rouge `matter:29` | — | Shorai-32, Temperature-32 `matter:30`, capteur de porte BLE |
| Cuisine étage 3 | `matter:15` | — | — | bouilloire `matter:21`, cuiseur vapeur `matter:33`, Frigo 3 `matter:8` (protégée) | Shorai-33 |
| Salle de bain étage 3 | `matter:16` | Lumière SDB3 `matter:18` | — | — | — |
| Étage 4 (chambre 2, terrasse, technique) | — | — | — | P1 `matter:22`, P2 `matter:23`, P4 `matter:24` ; départs Tasmota et Shelly | Temperature-ext `matter:34` (terrasse) ; chauffe-eau LG ; batteries, MPPT, MultiPlus, ET112, ATS (local technique) |

Les capteurs de porte BLE publient un mouvement (`activity`, `motion`, `vibration`, `tamper`),
un bouton et une orientation (`pitch`, `roll`, `yaw`), pas d'état ouvert/fermé.

## 3. Pré-liste 1 — reprendre ce qui est en place

Un modèle = un automatisme en place dont on relie les rôles à d'autres objets. Les cas de test
parlent des rôles, pas des objets : ils restent valables ; seuls les seuils et les textes sont
à revoir.

| N° | Modèle | Source | Rôles à relier (genre) | Réglages | Dans la page aujourd'hui |
|---|---|---|---|---|---|
| M1 | Bouton → marche/arrêt, touche 2 → éteindre la pièce | `bouton-chambre` | bouton, lampe | touches | en partie (« Bouton → marche/arrêt » sans la touche « pièce ») |
| M2 | Molette → luminosité | `molette-b1-canal1` | molette (canal), lampe | pas par cran | oui |
| M3 | Présence → lampe | `presence-sdb2`, `modele-presence-lampe` | présence, lampe ou prise | seuil en lx, délai d'extinction | oui |
| M4 | Veilleuse : allumer au coucher du soleil, éteindre à heure fixe | `veilleuse-nanoleaf` | lampe | luminosité, décalage, heure | non |
| M5 | Fin de cycle d'un appareil → message | `lave-linge-fin` | prise avec puissance | seuils de marche et de fin, durée | non |
| M6 | Coupure de sécurité après une durée de marche, puis réarmement | `bouilloire-programme` | prise commandable | seuil, délai, impulsion (curseurs) | non |
| M7 | Appareil critique injoignable ou à l'arrêt → message | `surveillance-froid` | 1 à n objets | durées, seuil | non |
| M8 | Pile faible → message, un par capteur et par jour | `piles-faibles` | n capteurs à batterie | seuil | non |
| M9 | Seuil de température dans une plage horaire → message | `chambre2-froid-nuit` | sonde | seuil, plage, intervalle | non |
| M10 | Conseil de départ d'après le plan du planificateur (programme + table) | `lave-linge-programme`, `lave-linge-conseil` | appareil avec un profil dans le planificateur | intervalle des messages | non (profil du planificateur nécessaire) |

Tables de décision réutilisables : `lave-linge-conseil` (entrées `plan.*` et `cycle.en_cours` →
situation, message ; pour M10) et `shorai-decision` (rôles `clim`, `autre1`, `autre2`,
`budget` ; seulement pour une unité Toshiba de plus). `chauffe-eau-observation` et
`shorai-32-regulation` sont propres à leur appareil : pas des modèles.

## 4. Pré-liste 2 — besoins possibles d'après les appareils

État : **possible** (tout est là), **à préciser** (une décision ou un réglage manque),
**bloqué** (une information manque).

| Famille | Besoin | Appareils | Modèle | État |
|---|---|---|---|---|
| Éclairage | Présence → lampe, chambre étage 2 | `matter:9` → Nanoleaf L1 | M3 | possible |
| Éclairage | Présence → lampe, cuisine étage 2 | `matter:10` → KAJPLATS | M3 | possible |
| Éclairage | Présence → lampe, salle de bain étage 3 | `matter:16` → Lumière SDB3 | M3 | brouillon `presence-sdb3` |
| Éclairage | Extinction générale à heure fixe (un étage ou toute la maison) | lampes (action de groupe `genre`) | nouveau (heure + groupe) | possible |
| Éclairage | Réveil progressif dans une chambre | Lumière Thiery, Lumière Viviana | nouveau (heure + paliers par minuterie) | à préciser (heures, paliers) |
| Boutons | B2 vert → Éclairage SDB2 (même pièce) | `matter:28` → `matter:7` | M2 | brouillon `molette-b2-canal1` |
| Boutons | B3 rouge → Lumière Viviana (même pièce) | `matter:29` → `matter:6` | M2 | brouillon `molette-b3-canal1` |
| Boutons | B1 canaux 2 et 3, autres touches du BILRESA : scènes (éteindre l'étage, mode nuit) | `matter:27`, `matter:5` | M1, M2 | à préciser (scènes voulues) |
| Confort | Trop froid la nuit, chambre 1 | Temperature-31 | M9 | possible |
| Confort | Humidité élevée → « aérer » | Temperature-31, Temperature-32 (`humidity_pct`) | M9 (variante humidité) | à préciser (seuil) |
| Confort | Porte ouverte pendant le chauffage, chambres 1 et 2 étage 3 | capteur de porte + Shorai de la pièce | nouveau | en essai (porte ouverte déduite de l'orientation, angle porte fermée de chaque porte ; capteurs encore en essai) |
| Appareils | Fin de cycle des appareils sur P1, P2, P4 | `matter:22`, `23`, `24` | M5 | à préciser (appareil branché) |
| Appareils | Délestage la nuit sous un SOC | prises non essentielles (P1, P2, P4) | nouveau | possible |
| Appareils | Marche sur surplus solaire | prises non essentielles (P1, P2, P4) | nouveau (le chauffe-eau d'`energy-manager` reste prioritaire) | possible |
| Appareils | Veille anormale ou coupure de veille | prises non essentielles (P1, P2, P4) | nouveau | à préciser (seuil de veille selon l'appareil branché) |
| Surveillance | Appareil Matter injoignable plus de 30 min (lampes, détecteurs, boutons) | tous les objets Matter non protégés | M7 | possible (plusieurs lampes peuvent rester injoignables des heures sans signalement) |
| Surveillance | Pile faible des boutons, sondes et du Thingy | `matter:5`, `27`, `28`, `30`, `31`, `20` (`battery_pct`) | M8 | possible |
| Surveillance | Capteur BLE muet plus d'une heure | 3 capteurs BLE (`disponible`, `age_s`) | M7 | possible |
| Présence | Maison vide depuis N heures → message ou mode éco | 10 détecteurs | nouveau | à préciser (durée, effet) |
| Éclairage | Passage éclairé dans les escaliers (Escalier 1 ↔ 2, 2 ↔ 3) : deux lampes allumées dès qu'un des deux détecteurs voit quelqu'un, en montant comme en descendant | `matter:14`, `matter:4`, `matter:17` | Passage (deux détecteurs → deux lampes) | à préciser (aucune lampe affectée aux escaliers) |
| Énergie | Bascule de l'ATS, défaut d'onduleur, écart de SOC, production faible | ATS, MultiPlus, RS, BMS, MPPT | règles d'alerte (page Alertes), pas automatismes | 4 brouillons d'alerte en observation ; bascule ATS et défaut MultiPlus à rédiger |

## 5. Proposition pour l'onglet Automatismes

La fenêtre « Nouveau » propose trois départs :

1. **Vide** (comme aujourd'hui).
2. **Reprendre un automatisme en place** (pré-liste 1) : modèles M1 à M10 rangés par famille ;
   au choix, un sélecteur par rôle (filtré par le genre de l'objet d'origine, pré-rempli par un
   objet de la même pièce quand il y en a un) et les réglages principaux en champs ; création
   en observation, cas de test exécutés.
3. **Besoin proposé** (pré-liste 2) : besoins calculés à partir des appareils et des pièces
   (même pièce, genre attendu, pas déjà relié par un automatisme), chacun avec sa raison
   (« présence et lampe dans la cuisine étage 2, sans automatisme ») ; un clic ouvre la fenêtre
   du modèle pré-remplie. Les besoins « à préciser » et « bloqués » restent visibles, grisés,
   avec ce qui manque.

Même principe pour **Nouvelle table de décision** : « Vide », « Conseil sur plan »
(`lave-linge-conseil`), « Décision d'une unité Toshiba » (`shorai-decision`).

Réalisation :

- **Prises non essentielles** : ensemble `non_essentiels` de `lieux.json`, case « Non
  essentielle » de la fiche d'une prise (page Appareils) ; une nouvelle prise cochée entre
  dans les besoins de délestage et de surplus sans changer la configuration.
- **Modèles** : nouveaux modèles de graphe dans `exemples/modele-*.json`, vérifiés par les
  tests du service comme `modele-presence-lampe.json` (veilleuse, fin de cycle, injoignable,
  pile faible, seuil de température, extinction à heure fixe, délestage, surplus) ; les
  modèles à plusieurs objets (injoignable, pile faible, délestage, surplus) reçoivent leurs
  rôles du besoin.
- **Pré-liste 1** (« Reprendre un automatisme en place ») : calculée dans la page à partir des
  automatismes et des tables en service, rangés par famille ; chaque rôle se relie à un objet
  du même genre ; création en observation, cas de test exécutés.
- **Pré-liste 2** (« Besoin proposé ») : calculée en direct par home-rules
  (`GET /api/besoins` : catalogue, lieux, prises non essentielles, automatismes en place),
  avec la raison, l'état (possible, à préciser, en essai) et le modèle pré-rempli.
- **Alertes** : mêmes pré-listes dans la page Alertes de daly-bms-server (« Reprendre une
  règle en place », « Besoin proposé » calculé à partir des métriques présentes et des règles
  en place, `GET /api/v1/alerts/besoins`) ; une règle créée ainsi part en observation.
- Ensuite : outil MCP `lister_besoins` (un brouillon de l'IA peut partir d'un besoin).

## 6. Décisions de l'utilisateur (25/12)

1. Pré-liste des besoins **calculée en direct** à partir des appareils.
2. Portes : « ouverte » déduite de l'orientation, **plus tard** : les capteurs sont encore en
   essai.
3. P1, P2, P4 : **non essentielles** (appareils branchés non précisés) ; cochées le 25/12.
4. Boutons : **B2 vert → Éclairage SDB2**, **B3 rouge → Lumière Viviana** (brouillons
   `molette-b2-canal1` et `molette-b3-canal1`).
5. **Alertes incluses** dans les pré-listes.
6. Une lampe ou un groupe de lampes qui suit deux détecteurs est un cas normal : essai dans
   la SDB2, et escalier (lampes du premier et du second allumées dès qu'une présence est vue,
   en montant comme en descendant). Modèle « Passage ».
