# Kiosques : écrans fixes de la maison

**Question** : que doit dire un écran mural, vu à trois mètres, sans qu'on le touche ?

| | |
|---|---|
| Routes | `/kiosque/salon`, `/kiosque/entree`, `/kiosque/chambre` ; `/kiosque` : choix du profil |
| Sujets | selon les blocs du profil |
| Lot | 8 |
| Maquette | `#kiosque` ; capture `kiosque-1280-sombre` |

Hors de `Cadre` : ni rail, ni barre. **Toujours sombre.** Tailles en `clamp()`, de 800 × 480 à
3 840 × 2 160 ; aucun défilement.

---

## 1. Profils

| Profil | Haut | Centre | Pied (4 cases) |
|---|---|---|---|
| `salon` | heure, date, dehors ; batterie en grand, « pleine vers 14:30 » | `Ruban` | Soleil, Maison, Eau chaude, Lave-linge |
| `entree` | heure ; `synthese.titre` et sa phrase | « À traiter » ou, s'il est vide, la `Coupe` | Dehors, Dernier passage, Lumières allumées (« Tout éteindre »), Garage |
| `chambre` | heure en très grand ; date | température et humidité de la pièce ; réveil suivant (« Réveil lundi 07:00 ») | Lampe de la pièce, Climatiseur, Dehors, Batterie |

Le profil `chambre` a un paramètre `lieu` (zone). « Réveil » : prochain déclencheur `heure` de
`reveil-musique-semaine` s'il est `actif`.

---

## 2. Comportement

| Sujet | Règle |
|---|---|
| Toucher | une tuile ouvre sa feuille ; retour au kiosque après 60 s sans geste, ou par « retour » |
| Pénombre | de 22:30 à 06:30 : fond `#000`, texte à 35 %, heure et une ligne seulement ; un toucher rend l'écran normal 30 s ; `chambre` : heure seule |
| Marquage | tout le contenu se décale de 0 à 6 px toutes les 5 min (cycle de 12 positions) ; rien n'est fixe à pleine intensité |
| Alarme critique | bandeau en haut, sur toute la largeur, même en pénombre (à 60 %) |
| Appel au portier (lot 11) | plein écran, avant tout le reste |
| Rechargement | chaque nuit à 04:00, et quand `versionChangee` devient vrai, si aucun geste depuis 60 s |
| Liaison coupée | valeurs gardées 2 min puis hachurées ; « Liaison coupée depuis 18:42 » à la place de la phrase |

---

## 3. Mise en place d'un écran

1. Ouvrir `http://<adresse du Pi5>:8100/kiosque/salon`.
2. « Plein écran » : bouton affiché tant que la page n'y est pas (l'API exige un geste).
3. Empêcher la mise en veille **dans l'appareil** : sans HTTPS, une page ne peut pas garder l'écran
   allumé. Après le lot 10, la page le demande elle-même (`navigator.wakeLock`).
4. Tablette Android : épingler l'application, ou un navigateur de kiosque ; iPad : « Accès guidé ».
5. Luminosité basse et chargeur sur une prise commandée limitent le marquage et l'usure de la batterie.

Aucun achat n'est nécessaire : un ancien téléphone ou une tablette suffit.

---

## 4. Commandes

Un kiosque commande les mêmes appareils que les autres écrans, avec les mêmes protections. Le profil dit
si les tuiles sont actives (`commandes`, vrai par défaut). `false` : écran de consultation, pour un lieu
de passage.

---

## 5. Sobriété

Un kiosque reste ouvert jour et nuit : un seul flux ; pas d'animation en pénombre ; heure à la minute ;
ruban redessiné toutes les 60 s. Mémoire stable sur 24 h (banc : 2 h accélérées).

---

## 6. Préférence `kiosque`

```json
{"salon":   {"nom": "Salon", "pied": ["soleil", "maison", "eau", "lave_linge"], "commandes": true},
 "entree":  {"nom": "Entrée", "pied": ["dehors", "passage", "lumieres", "garage"], "commandes": true},
 "chambre": {"nom": "Chambre", "lieu": "etage-3-chambre-1", "pied": ["lampe", "clim", "dehors", "batterie"],
             "penombre": {"de": "22:30", "a": "06:30"}, "commandes": true}}
```

`penombre` absent : 22:30 à 06:30. Cases de pied connues : `soleil`, `maison`, `batterie`, `eau`,
`lave_linge`, `dehors`, `passage`, `lumieres`, `garage`, `lampe`, `clim`, `musique`. Une case inconnue est
ignorée. Le réglage se fait dans « Plus › Kiosques » : choix des 4 cases, pièce, heures de pénombre.

---

## 7. À vérifier

1. 800 × 480, 1 280 × 800, 1 920 × 1 080, 2 560 × 1 600, et portrait 800 × 1 280 : rien ne déborde, l'heure
   se lit à 3 m (≥ 60 px sur 1 280 × 800).
2. Pénombre : passage à l'heure dite, retour au toucher, luminance moyenne inférieure à 3 %.
3. Décalage anti-marquage : jamais plus de 6 px, aucun débordement.
4. Coupure du service 10 min puis retour : l'écran se rétablit seul, sans rechargement manuel.
