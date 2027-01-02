# Maquette et plans

**Question** : où est cette pièce dans la maison, et quelles sont ses dimensions ?

| | |
|---|---|
| Routes | `/pieces/maquette`, `/pieces/plans` ; `?niveau=<étage>` : un seul niveau |
| Entrées | onglets de l'écran Pièces : « En coupe », « Maquette 3D », « Plans » |
| Sujets | `registre`, `synthese` ; `ruban` et `clim` pour le temps |
| Lot | 15 |
| Source | des fichiers posés sur le Pi5, dans `[plans] dossier` |

**Rien de la maison n'est dans le dépôt**, qui est public : ni plan, ni dimension, ni image, ni modèle. Le dépôt ne
contient que l'écran et une maison inventée pour le banc.

---

## 1. Les deux vues

| Onglet | Contenu |
|---|---|
| Maquette 3D | la maison entière, qui se tourne au doigt, à la souris, aux boutons ou aux flèches. « Étages écartés » les sépare et cache le terrain. Un seul niveau se voit de dessus, sans plafond |
| Plans | le plan coté d'un niveau, sur fond blanc quel que soit le thème ; « Tous les plans (PDF) » pour imprimer. Sur un téléphone, il défile dans son cadre |

- Sur un niveau seul, chaque pièce porte son nom, sa température, une ampoule si une lampe y est allumée et un point si
  quelqu'un y est. Appuyer sur le nom ouvre la page de la pièce ; « retour » rend le même niveau.
- Une pièce que l'application ne connaît pas porte le nom donné par la maquette, sans lien.
- Passer d'un onglet à l'autre garde le niveau choisi.
- Ce qui est une hypothèse (une toiture à venir, une pièce non mesurée) est écrit sous la vue.

---

## 2. Les fichiers

Dossier `/usr/local/share/santuario-maison/plans`, lisible par tous, à l'écart de celui de l'interface : une installation
n'y touche pas.

| Fichier | Contenu |
|---|---|
| `maquette.json` | sommaire : nom du modèle et du PDF, niveaux (identifiant, nom, plan, note), groupes, noms posés en mètres |
| `maquette.glb` | modèle glTF, un groupe par étage, images JPEG ou PNG incluses, sans compression Draco |
| `<niveau>.svg` | plan coté d'un niveau |
| PDF | tous les plans ; facultatif (`"pdf": null`) |

```json
{ "modele": "maquette.glb", "pdf": "plans-cotes.pdf", "note": "Toiture : hypothèse.",
  "niveaux": [{ "id": "etage-3", "nom": "Étage 3", "plan": "etage-3.svg", "note": null }],
  "groupes": [{ "id": "etage-3", "rang": 3 }, { "id": "terrain", "rang": null }],
  "noms": [{ "piece": "etage-3-chambre-1", "nom": "Chambre 1", "niveau": "etage-3", "x": 2, "y": 3, "z": 7 }] }
```

- `groupes` : nom d'un nœud du modèle ; `rang` : de combien d'écarts il monte quand les étages s'écartent, nul s'il se
  cache alors.
- `noms` : `piece` est l'identifiant d'une pièce du registre, s'il existe ; `z` vers le haut.
- Ces fichiers sont produits par le projet des étages, sur le PC de l'utilisateur (script `application.py`), puis copiés :

```bash
scp -i ~/.ssh/id_ed25519_pi5 <dossier produit>/* pi5compute@192.168.1.141:plans.neufs/
ssh -i ~/.ssh/id_ed25519_pi5 pi5compute@192.168.1.141 "sudo install -d -m 755 /usr/local/share/santuario-maison/plans && sudo install -m 644 ~/plans.neufs/* /usr/local/share/santuario-maison/plans/ && rm -r ~/plans.neufs"
```

Aucun redémarrage : le navigateur demande à chaque ouverture si le fichier a changé.

**Sans ces fichiers**, l'écran Pièces n'a pas d'onglet et rien d'autre ne change. Retirer la maquette : déplacer le
dossier, ou `[plans] dossier = ""`.

---

## 3. Le temps

Sous la maquette, un curseur va d'hier à demain, « Maintenant » au milieu, par quarts d'heure. ▶ le fait défiler seul, une
journée en 17 secondes.

- **Avant maintenant** : sur un niveau seul, les noms portent ce que mesurait la pièce à cet instant (température, lampes,
  présence), lu dans `/historique` au premier geste, six points par demande.
- **Après** : la température là où elle est prévue (`clim.prevues`) ; ni lampe ni présence, qui ne se prévoient pas.
- À côté de l'instant, l'énergie de la maison au même quart d'heure : soleil, maison, batterie (`ruban`).
- « Maintenant » rend le direct.

---

## 4. Règles

- **Poids** : `three` (156 Ko) et le modèle (2 Mo) se chargent à l'ouverture de l'onglet, jamais avant. L'Accueil garde
  son poids.
- **Calcul** : une image n'est dessinée que si la vue change ; les ombres, seulement quand les parties visibles changent.
  Quitter l'écran libère la carte graphique.
- **Politique de sécurité inchangée** : les images du modèle passent par une balise et non par une requête, que
  `connect-src 'self'` refuserait.
- **Noms de fichiers** : minuscules, chiffres et tirets, en `.glb`, `.svg` ou `.pdf` ; tout autre nom donne 404.

---

## 5. À vérifier

Banc : `node test.mjs maquette` ; captures : `node servir.mjs calme --plans --captures=…`.

1. La maison entière, les étages écartés et un niveau seul donnent trois images différentes, qui ne bougent plus
   ensuite.
2. Les noms sont dans la vue ; celui d'une pièce connue porte sa température et y mène.
3. Les plans suivent le niveau ; le PDF répond.
4. Un navigateur sans 3D, un modèle absent et un service sans maquette le disent en une phrase.
5. Le curseur à « hier » change la température d'une pièce ; à « demain », « prévu » est écrit ; « Maintenant » rend la
   valeur du direct.
6. Rien de tout cela n'est demandé sur l'Accueil ; 390 px sans débordement.
