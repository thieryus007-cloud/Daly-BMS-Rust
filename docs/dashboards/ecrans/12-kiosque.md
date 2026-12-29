# Écrans muraux (kiosques)

**Question** : que doit dire un écran mural, vu à trois mètres, sans qu'on le touche ?

| | |
|---|---|
| Routes | `/kiosque/salon`, `/kiosque/entree`, `/kiosque/chambre` ; `/kiosque` : choix et réglage des profils (« Écrans muraux », dans Plus) |
| Sujets | selon les blocs du profil |
| Lot | 8 |
| Maquette | `#kiosque` ; capture `kiosque-1280-sombre` |

Hors de `Cadre` : ni rail, ni barre, ni recherche. **Toujours sombre.** Tout se mesure en `--u`, un centième du plus
petit côté utile, de 800 × 480 à 3 840 × 2 160 ; le ruban, la coupe et « À traiter » s'agrandissent ou se réduisent
pour tenir dans la place. Aucun défilement.

---

## 1. Profils

| Profil | Haut | Centre | Pied (4 cases) |
|---|---|---|---|
| `salon` | heure, date, dehors ; batterie en grand, « pleine vers 14:30 » | `Ruban` | Soleil, Maison, Eau chaude, Lave-linge |
| `entree` | heure ; `synthese.titre` et sa phrase | « À traiter » ou, s'il est vide, la `Coupe` | Dehors, Dernier passage, Lumières allumées (« Tout éteindre »), Garage |
| `chambre` | heure en très grand ; date | température et humidité de la pièce ; réveil suivant (« Réveil lundi 07:00 ») | Lampe de la pièce, Climatiseur, Dehors, Batterie |

Le profil `chambre` a un paramètre `lieu` (zone) ; l'heure y est plus grande encore. « Réveil » : `prochain` de
`reveil-musique-semaine` dans le sujet `automatismes`. « À traiter » ne répète pas les alarmes critiques, déjà dans le
bandeau, et montre un à trois points selon la place. La batterie dit « pleine vers 14:30 » si le plan le prévoit, sinon
« au plus bas 72 % demain vers 09:30 ».

---

## 2. Comportement

| Sujet | Règle |
|---|---|
| Toucher | une case ouvre la feuille de son appareil, ou l'écran qui en parle ; retour à l'écran mural après 60 s sans geste, ou par « retour ». Ouvrir `/kiosque` ou taper une adresse met fin à ce retour |
| Pénombre | de 22:30 à 06:30 : fond `#000`, texte à 35 %, heure et une ligne seulement (« 9 °C dehors · batterie 94 % ») ; un toucher rend l'écran normal 30 s ; `chambre` : heure seule |
| Marquage | tout le contenu se décale toutes les 5 min sur un cercle de 12 positions, 3 px autour du centre ; rien n'est fixe à pleine intensité |
| Alarme critique | bandeau en haut, sur toute la largeur, même en pénombre (à 60 %) |
| Appel au portier (lot 11) | plein écran, avant tout le reste |
| Rechargement | chaque nuit à 04:00, et quand `versionChangee` devient vrai, si aucun geste depuis 60 s et si la liaison est bonne |
| Liaison coupée | « Liaison coupée depuis 18:42 » à la place de la phrase, au bout de 5 s ; valeurs gardées 2 min puis hachurées |

---

## 3. Mise en place d'un écran

1. Sur l'appareil à fixer, ouvrir `http://<adresse du Pi5>:8100/kiosque`, puis « Ouvrir » sous le profil voulu.
2. « Plein écran » : bouton affiché tant que la page n'y est pas (l'API exige un geste).
3. Empêcher la mise en veille **dans l'appareil** : sans HTTPS, une page ne peut pas garder l'écran
   allumé. Par l'adresse sécurisée (écran Téléphone), la page le demande d'elle-même (`navigator.wakeLock`).
4. Tablette Android : épingler l'application, ou un navigateur de kiosque ; iPad : « Accès guidé ».
5. Luminosité basse et chargeur sur une prise commandée limitent le marquage et l'usure de la batterie.

Aucun achat n'est nécessaire : un ancien téléphone ou une tablette suffit.

---

## 4. Commandes

Un kiosque commande les mêmes appareils que les autres écrans, avec les mêmes protections. Le profil dit
si l'écran se touche (`commandes`, vrai par défaut). `false` : écran de consultation, pour un lieu de passage ; aucune
case, aucun bouton, aucun lien n'y répond. La lampe de la pièce a son interrupteur sur la case, et « Lumières » son
« Tout éteindre ».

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

`penombre` absent : 22:30 à 06:30 ; deux heures égales : jamais. Cases de pied connues : `soleil`, `maison`, `batterie`, `eau`,
`lave_linge`, `dehors`, `passage`, `lumieres`, `garage`, `lampe`, `clim`, `musique`. Une case inconnue est
ignorée, une case sans objet dans la maison (pas de lampe dans la pièce) ne s'affiche pas. Le réglage se fait dans
« Plus › Écrans muraux » : choix des 4 cases, pièce, heures de pénombre, commandes. L'écran relit ses réglages toutes
les 5 min.

---

## 7. À vérifier

1. 800 × 480, 1 280 × 800, 1 920 × 1 080, 2 560 × 1 600, et portrait 800 × 1 280 : rien ne déborde, l'heure
   se lit à 3 m (≥ 60 px sur 1 280 × 800).
2. Pénombre : passage à l'heure dite, retour au toucher, luminance moyenne inférieure à 3 %.
3. Décalage anti-marquage : jamais plus de 6 px, aucun débordement.
4. Coupure du service 10 min puis retour : l'écran se rétablit seul, sans rechargement manuel.
