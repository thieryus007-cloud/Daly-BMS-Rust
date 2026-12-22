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
- Servi par home-rules sous `/programmes` (`ui/dist/programmes/`, construit avec l'éditeur
  actuel), lien depuis l'onglet « Programme » de l'éditeur actuel et retour.
- Enregistrement : le fichier ne garde que ce que l'auteur a écrit (ni valeurs de sorties, ni
  valeurs des entrées reliées). Un programme sans positions (écrit à la main) est disposé en
  colonnes à l'ouverture, recalées sur la taille des blocs à l'écran ; les positions sont
  écrites au premier enregistrement.
- Objets dans l'éditeur : un panneau « Objets » (bouton de la barre d'outils) montre les
  rôles du programme (rôle → objet, objet changeable, rôle inutilisé retirable) et le
  catalogue de la maison (`GET /api/objets`, `GET /api/lieux`, relus toutes les 10 s), rangé
  par lieu, avec recherche. Chaque objet déplie ses composants avec leur valeur ; un clic sur
  un composant ajoute un bloc « Valeur d'un objet » (`objet`, `cle`), un clic sur une commande
  (allumer, éteindre, basculer ; luminosité, température de blanc, couleur pour une lampe)
  ajoute un bloc « Commande d'un objet ». Commandes proposées seulement pour un objet
  commandable (source Matter, lampe ou prise), avertissement pour un objet protégé ou non
  propriétaire. Le rôle est repris s'il désigne déjà l'objet, sinon créé d'après son nom ;
  les rôles sont enregistrés dans `santuario.objets`.
- Broches `objet`, `cle`, `action` et `front` : un clic ouvre une liste de choix (rôles et
  objets du catalogue, composants de l'objet du bloc, commandes admises, montant/descendant),
  avec « Saisir une autre valeur… ». Un bloc ajouté hors de la vue y est ramené.
- L'empreinte d'un programme ignore `position` et `editor` des blocs : déplacer un bloc ne
  recharge pas le programme et garde l'état de ses blocs à mémoire. Pour un programme sans
  positions, l'empreinte est la même qu'avant (états repris au redémarrage).

## 3. Étapes

| Étape | Contenu | Validé quand | État |
|---|---|---|---|
| E1 | `GET /api/programmes/blocs` : descripteurs des blocs admis, forme `listBlocks` de Logic-Mesh | test unitaire : tous les blocs de la liste F7, aucun autre, comparaisons une seule fois | fait |
| E2 | copie de `web/app` dans `contrib/home-rules/editeur-programmes/`, construction statique, base `/programmes` ; service des fichiers par home-rules | la page s'ouvre sur :8093, hors ligne | fait |
| E3 | moteur distant (§ 2) | un programme existant s'ouvre, s'enregistre sans changement en JSON identique (positions ajoutées la première fois), une modification donne une nouvelle version rechargée par le service | fait (tests `npm test`, banc) |
| E4 | palette limitée, broches fixes éditables (valeur typée selon la broche, refus affiché), broches numérotées d'une table nommées d'après `entrees` et `sorties`, textes en français, modifications non enregistrées signalées ; panneau « Objets » et listes de choix des broches (§ 2) | revue par l'utilisateur | en usage en production ; ajustements d'après la pratique |
| E5 | liens entre les deux éditeurs | aller-retour sans perte | fait |
| E6 | banc sur :8093 (`scripts/home-rules-page-bench/programmes.mjs`) | banc passé | fait : 60 vérifications (`bouilloire-programme`), 65 (`chauffe-eau-programme`) |
| E7 | installation en production, accord de l'utilisateur : binaire (route des blocs, page `/programmes`, empreinte) et interface, redémarrage de home-rules | page ouverte sur :8092, états des blocs repris | fait le 22/12 16:04 UTC (binaire `8f770b8b…`, e035a15) : `bouilloire-programme` 4 états repris, `shorai-32-programme` 1 ; page ouverte en lecture seule sur :8092 (8 blocs, objets rangés par lieu) |
