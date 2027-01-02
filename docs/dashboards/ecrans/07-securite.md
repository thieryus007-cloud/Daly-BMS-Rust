# Écran Sécurité

**Question** : y a-t-il quelqu'un, est-il passé quelqu'un, tout est-il fermé et alimenté ?

| | |
|---|---|
| Routes | `/securite`, `/securite/journal` |
| Sujets | `registre`, `points`, `synthese`, `acces`, `cameras`, `alarmes` |
| Lots | 5 ; caméras au lot 9, portier au lot 11 |
| Maquette | `#securite`, `#appel` ; captures `securite-1440-clair`, `appel-390-sombre` |

Cet écran informe. Il n'est pas un système d'alarme : pas d'armement, pas de code, pas de sirène.

---

## 1. En-tête

`h1` « Sécurité » ; phrase `phraseSecurite(alertes, presences, maintenant)`.

| Condition | Phrase |
|---|---|
| éléments « À traiter » de cet écran | « Un point à regarder : Frigo 3 ne répond plus. » |
| présence en cours | « Rien à signaler. Quelqu’un en cuisine 3. » |
| sinon | « Rien à signaler. Dernier passage à 13:18, cuisine 3. » |

Éléments de cet écran : dangers (fumée, monoxyde de carbone, fuite, gel), froid (`matter:8`,
`matter:25`), détecteurs, capteurs de présence, de porte et d'accès, caméras.

---

## 2. Disposition

| Carte | ≥ 1 200 px | Une colonne | Lot |
|---|---|---|---|
| Caméras | gauche (7) | 1 | 9 |
| Passages | droite (5) ; avant le lot 9, gauche (7) | 2 | 5 |
| Fumée et fuites (dès qu'un détecteur existe) | droite | 3 | 5 |
| Portes et accès | droite | 3 | 5 |
| Cette nuit | droite | 4 | 5 |
| Toujours alimentés | droite | 5 | 5 |
| Ce qui s’est passé | 12 | 6 | 5 |

Avant le lot 9, la carte Caméras n'existe pas : aucun cadre vide, aucun « bientôt ».

---

## 3. Passages

- Dessin `Bandes` (04 § 6), une ligne par capteur de présence, groupées par étage : Escalier 3, Cuisine 3,
  Bain 3 ; Escalier 2, Cuisine 2, Bain 2, Chambre ét. 2 ; Escalier 1, Séjour 1 ; Cantina.
- Segments « Aujourd’hui » et « 7 jours ». Sept jours : une ligne par jour pour le capteur choisi
  (menu ; par défaut Escalier 1).
- Données : `GET /historique?points=matter:15/occupied,…`, 6 points par requête, donc deux requêtes ;
  relues quand un point `occupied` change, au plus toutes les 10 s.
- Total au bout de la ligne : « 12 passages ». Deux moments séparés de moins de 2 min comptent pour un.
- Le mouvement du Thingy:53 (`matter:20/occupied`) n'est pas un passage : écarté.

---

## 4. Portes et accès

| Tuile | Texte |
|---|---|
| Capteurs de porte (séjour 1, chambre 2) | « Calme depuis 09:12 », « A bougé à 11:42 ». Le capteur mesure un mouvement, pas une position |
| Capteur E818 | même règle |
| Garage et gâche | un seul boîtier : muet, une seule tuile, « Boîtier injoignable depuis le 15/07 » ; `pret` : deux tuiles, « Prêt · position non mesurée » |

Aucune commande de porte tant que le préalable de `05-cameras-portier.md` § 6 n'est pas rempli
(`acces.commande` faux). Ensuite : `Verrou` (04 § 4), jamais un simple bouton.

### Fumée et fuites

Une tuile par détecteur (genres `fumee` et `fuite`) : « Rien à signaler », « Au sec », « Fumée détectée
depuis 14:02 ». La carte n'existe pas sans détecteur. Sous les tuiles : les détecteurs sonnent seuls,
même si le réseau ou le Pi5 est arrêté ; l'application ajoute le message et l'affichage, elle ne
remplace pas la sirène. Un danger passe devant tout le reste dans « À traiter » et part en notification
« Danger » vers cet écran ; le bouton d'essai du détecteur envoie une notification « Essai » par le même
chemin, sans rien ajouter à « À traiter » ; une pile faible, une panne ou un détecteur muet restent signalés sans limite
de durée.

---

## 5. Cette nuit

De 23:00 à 06:30, visible de 05:00 à 12:00 : « 3 passages cette nuit : cuisine 3 à 02:14, escalier 3 à
02:12 et 02:20. » ; « Aucun passage cette nuit. » Au-delà de trois passages d'un même capteur : « bain 2 (5 fois) ». Fonctions pures
`bornesNuit` et `phraseNuit`.

---

## 6. Toujours alimentés

Frigo 3 et Congélateur P3 : puissance, « Dernier démarrage 18:52 » (dernière montée au-dessus de 20 W),
courbe 24 h. Injoignable ou sans courant : la tuile prend l'aspect de l'alarme correspondante si elle
existe dans `alarmes`. L'écran ne crée pas d'alarme lui-même.

---

## 7. Ce qui s'est passé (`/securite/journal`)

Les 20 derniers événements du jour, puis « Voir tout ». Filtres : Passages, Portes, Alarmes, Changements.

| Source | Contenu |
|---|---|
| `/historique` des présences et capteurs de porte | « Quelqu’un en cuisine 3, de 13:06 à 13:20 » |
| `GET /evenements?types=alarme_declenchee,alarme_acquittee,alarme_resolue` | texte de l'événement |
| `GET /evenements?types=changement` | « Réglage changé : … », avec l'origine (`par`) |
| caméras et portier (lots 9 et 11) | « On a sonné », « Image prise » |

Une journée à la fois, ‹ › pour changer ; 14 jours pour les présences, 30 pour les événements.

---

## 8. Caméras (lot 9) et appel (lot 11)

En tête de l'écran : une caméra par case, quatre de front à partir de 1 200 px, 2 × 2 au-dessous ; contrat, cadences et limites dans `05-cameras-portier.md`.

- Case : image, nom, « il y a 4 s ». Appui : la caméra en grand, en direct ; un seul direct à la fois par
  écran, coupé quand la page est cachée.
- Fiche de la caméra : le direct, puis « Orientation » (45° à gauche, 45° à droite, « Remettre droite »), pour tous les écrans.
- Aucune caméra configurée : la carte n'existe pas.
- Caméra muette : dernière image atténuée, « Pas d’image depuis 18:04 ».
- « Aucun enregistrement. » écrit sous la grille : c'est un choix, il se dit.
- Portier UniFi (lot 11) : une case de plus, et la carte « Porte d’entrée » (05 § 7).
- Un appel au portier s'affiche par-dessus tous les écrans (04 § 2, `Fenetre` plein écran).

---

## 9. À vérifier

1. Les 10 présences de l'enregistrement : mêmes nombres de passages que le calcul de référence du banc.
2. Présence en cours : la bande touche « maintenant » et avance.
3. Nuit à cheval sur minuit, et nuit du changement d'heure.
4. Garage injoignable : aucune commande dans le document `acces` ni à l'écran.
5. Aucune phrase ne dit « ouverte » ou « fermée » d'une porte.
