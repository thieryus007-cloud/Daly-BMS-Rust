# Éditeur graphique des programmes (F14)

Page de home-rules servie sous `/programmes` (`/programmes?id=<programme>`) : dessin d'un
programme Logic-Mesh (blocs, liens, valeurs fixes), enregistrement d'une nouvelle version,
versions enregistrées (lecture seule, restauration), valeurs du programme en service relues
toutes les 2 s.

D'après l'éditeur de [Logic-Mesh](https://github.com/rracariu/logic-mesh) (`web/app`,
commit 508178f, licence BSD-3 : `LICENSE-logic-mesh`). Différences :

- pas de moteur WebAssembly : le programme ne tourne que sur le service. `src/lib/Engine.ts`
  (« moteur distant ») garde la forme du moteur d'origine ; ajouter un bloc ou un lien ne
  modifie que le dessin, jusqu'à « Enregistrer » (`PUT /api/automatismes/{id}`) ;
- palette : les blocs que le service admet (`GET /api/programmes/blocs`) ;
- pas de widgets, de connecteurs JS, de services de démonstration ni d'exemples ;
- panneau « Objets » (`src/components/PanneauObjets.svelte`) : rôles du programme et
  catalogue de la maison (`/api/objets`, `/api/lieux`) ; un composant ou une commande d'un
  objet ajoute le bloc `Entree` ou `Action` correspondant ; rôles enregistrés dans
  `santuario.objets` ;
- broches `objet`, `cle`, `action`, `front` : liste de choix (`src/components/ListeChoix.svelte`) ;
- enregistrement (`src/lib/Program.ts`) : le fichier ne garde que ce que l'auteur a écrit
  (pas de valeurs de sorties ni d'entrées reliées) ; un programme sans positions est disposé
  en colonnes à l'ouverture.

```bash
npm ci
npm test            # aller-retour ouvrir → enregistrer sur exemples/*-programme.json, catalogue
npm run check
npm run build       # écrit dans ../ui/dist/programmes (aussi lancé par le build de ui/)
HOME_RULES=http://192.168.1.141:8093 npm run dev   # /api relayé vers l'instance d'essai
```
