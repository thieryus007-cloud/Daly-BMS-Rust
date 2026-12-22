# F14 — éditeur graphique des programmes (plan)

Fonctionnalité gelée en phase 0 (PHASE0-decision-regulation.md § 4) : l'éditeur SvelteKit de
Logic-Mesh adapté à l'API de home-rules — chargement, enregistrement, versions, valeurs en
direct du Pi5. Ce document dit comment, et dans quel ordre.

## 1. Point de départ

- Éditeur d'origine : `web/app` du dépôt `rracariu/logic-mesh` (licence BSD-3, mention à
  garder), SvelteKit + Svelte 5 + `@xyflow/svelte` + Tailwind 4, construit en site statique
  (`adapter-static`).
- Il fait tourner le moteur Logic-Mesh **dans le navigateur** (WebAssembly). Ses appels au
  moteur passent par un seul point (`Engine.ts`) : liste des blocs, ajout et retrait de blocs
  et de liens, écriture d'une entrée, chargement d'un programme, suivi des valeurs, pause.
- Le format des programmes de l'éditeur (`version`, `blocks`, `links`, `position`) est celui
  que home-rules enregistre déjà (TRANSITION-home-rules.md § 5).

## 2. Choix

- **Pas de moteur dans le navigateur** : un programme ne s'exécute que sur le Pi5 (blocs
  `santuario` reliés au catalogue, aux tables et au journal). `Engine.ts` est remplacé par un
  « moteur distant » de même forme :
  - liste des blocs : `GET /api/programmes/blocs` (blocs admis seulement, liste F7) ;
  - ajout, retrait, liens, valeurs d'entrée : modifications du dessin, sans appel au Pi ;
  - chargement : `GET /api/automatismes/{id}` ; enregistrement : `PUT` (la section
    `santuario` est gardée telle quelle ; les refus de l'analyse sont affichés) ;
  - versions : `GET …/versions`, ouverture d'une version en lecture, restauration par l'API
    existante ;
  - valeurs en direct : `GET …/direct` toutes les 2 s tant que la page est visible, posées sur
    les broches comme les notifications du moteur d'origine.
- Retirés : widgets et connecteurs d'interface (`ExternalIn`/`ExternalOut`, hors liste F7),
  services de démonstration, exemples, blocs graphiques.
- Textes de l'interface en français ; aucune ressource chargée depuis Internet.
- Servi par home-rules sous `/programmes/` (copie dans `…/ui/programmes/`), lien depuis
  l'onglet « Programme » de l'éditeur actuel et retour.

## 3. Étapes

| Étape | Contenu | Validé quand |
|---|---|---|
| E1 | `GET /api/programmes/blocs` : descripteurs des blocs admis, forme `listBlocks` de Logic-Mesh | test unitaire : tous les blocs de la liste F7, aucun autre, comparaisons une seule fois |
| E2 | copie de `web/app` dans `contrib/home-rules/editeur-programmes/`, construction statique, base `/programmes/` ; service des fichiers par home-rules | la page s'ouvre sur :8093, hors ligne |
| E3 | moteur distant (§ 2) | un programme existant s'ouvre, s'enregistre sans changement en JSON identique (positions comprises), une modification donne une nouvelle version rechargée par le service |
| E4 | palette limitée, broches fixes des blocs `santuario` (rôles, table, version…) éditables, textes en français | revue par l'utilisateur |
| E5 | liens entre les deux éditeurs | aller-retour sans perte |
| E6 | banc sur :8093 (captures, aller-retour, valeurs en direct) | banc passé |
| E7 | installation en production (copie de l'interface, sans redémarrage), accord de l'utilisateur | page ouverte sur :8092 |
