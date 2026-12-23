# F14 — éditeur graphique des programmes (plan)

Fonctionnalité gelée en phase 0 (PHASE0-decision-regulation.md § 4) : l'éditeur SvelteKit de
Logic-Mesh adapté à l'API de home-rules — chargement, enregistrement, versions, valeurs en
direct du Pi5. Ce document dit comment, et dans quel ordre ; F15 (palette complète,
affichages et commandes, barre d'outils) est au § 4.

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
  - liste des blocs : `GET /api/programmes/blocs` (blocs admis seulement, F7 puis F15) ;
  - ajout, retrait, liens, valeurs d'entrée : modifications du dessin, sans appel au Pi ;
  - chargement : `GET /api/automatismes/{id}` ; enregistrement : `PUT` (la section
    `santuario` est gardée telle quelle ; les refus de l'analyse sont affichés) ;
  - versions : `GET …/versions`, ouverture d'une version en lecture, restauration par l'API
    existante ;
  - valeurs en direct : `GET …/direct` toutes les 2 s tant que la page est visible, posées sur
    les broches comme les notifications du moteur d'origine.
- Retirés : connecteurs `ExternalIn`/`ExternalOut`/`Request`, services de démonstration,
  exemples. Les widgets d'origine (code de la page) sont remplacés par des blocs du service
  (§ 4).
- Textes de l'interface en français ; aucune ressource chargée depuis Internet.
- Servi par home-rules sous `/programmes` (`ui/dist/programmes/`, construit avec l'éditeur
  actuel), lien depuis l'onglet « Programme » de l'éditeur actuel et retour.
- Enregistrement : le fichier ne garde que ce que l'auteur a écrit (ni valeurs de sorties, ni
  valeurs des entrées reliées). Une entrée reliée garde de côté sa valeur fixe et la retrouve
  si le lien est retiré ; le service refuse un programme actif dont une entrée indispensable
  (seuil d'une comparaison, délai, …) n'est ni reliée ni fixée (un brouillon en observation
  s'enregistre). Un programme sans positions (écrit à la main) est disposé en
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
| E6 | banc sur :8093 (`scripts/home-rules-page-bench/programmes.mjs`) | banc passé | fait : 90 vérifications (`bouilloire-programme`), 95 (`chauffe-eau-programme`), F15 compris |
| E7 | installation en production, accord de l'utilisateur : binaire (route des blocs, page `/programmes`, empreinte) et interface, redémarrage de home-rules | page ouverte sur :8092, états des blocs repris | fait le 22/12 16:04 UTC (binaire `8f770b8b…`, e035a15) : `bouilloire-programme` 4 états repris, `shorai-32-programme` 1 ; page ouverte en lecture seule sur :8092 (8 blocs, objets rangés par lieu) |
| E8 | F15 (§ 4) : service (palette, blocs d'affichage et de commande, consignes) et éditeur | `cargo test`, `npm test`, bancs passés sur :8093 ; installation en production avec l'accord de l'utilisateur | fait le 23/12 08:32 UTC (binaire `38bab549…`, ba7afde ; bancs `programmes.mjs` 88 et 93, `test.mjs` 44 sur :8093) : `bouilloire-programme` 4 états repris, `shorai-32-programme` 1 ; page (icône d'onglet) et palette (99 blocs) vérifiées sur :8092 |

## 4. F15 — palette complète, affichages et commandes

- **Palette** : tous les blocs d'origine de Logic-Mesh 2.1.1 sauf `ExternalIn`,
  `ExternalOut`, `Request` (HTTP depuis le Pi, hors garde-fous) et `OnDelay`, `OffDelay`,
  `OneShot`, `Integrator`, `Deadband`, `FlipFlop` (remplacés par leur version persistante,
  F6) ; comparaisons à trois états de home-rules. Rangée par catégories, dans cet ordre :
  Maison, Affichage et commandes, Logique, Calcul, Régulation, Temporisations, Heure, Divers,
  Psychrométrie, Texte, Collections, Bits ; noms et aides en français. L'aide signale la
  mémoire non conservée d'un bloc d'origine (`Pid`, `LeadLag`, `Ema`, …) et l'heure réelle
  du Pi (`Schedule`, `Sun`, `Calendar`, `Now` : pas d'horloge simulée dans les tests).
- **Affichages** (blocs `santuario`, entrée `in` recopiée sur `out`) : Afficheur (`Display`),
  Étiquette (`Label`), Voyant (`Led`), Cadran (`Gauge`), Barre (`Bar`), Courbe (`Chart`),
  Courbes (`MultiChart`, `in` à `in3`). Dessinés dans le bloc d'après les valeurs en direct ;
  courbes sur les 30 dernières minutes depuis l'ouverture de la page.
- **Commandes** : Curseur (`Slider`, nombre entre min et max), Saisie (`Input`, nombre ou
  texte), Case à cocher (`Checkbox`), Bouton (`Button`, impulsion vraie d'1 s), Liste de choix
  (`ComboBox`, réglage « choix »), Table de valeurs (`Table`, dictionnaire). Une valeur réglée
  dans l'éditeur s'applique tout de suite au programme en service
  (`PUT /api/automatismes/{id}/consignes/{bloc}`, corps `{valeur}`), est inscrite au journal
  (`{type: consigne}`) et gardée au redémarrage (état du bloc, `etats_blocs`). Refus : 404 si
  le bloc n'est pas dans le programme enregistré, 422 si ce n'est pas une commande ou si le
  type ne convient pas, 409 si le programme n'est pas chargé (inactif ou suspendu). La valeur
  de départ est celle du réglage enregistré : une consigne changée marque le dessin modifié,
  l'enregistrer en fait la valeur de départ. L'entrée `valeur` d'une commande est cachée et
  ne se relie pas.
- **Réglages** (libellé, unité, bornes, pas, couleur, choix, noms des courbes ; roue dentée
  du bloc) : dans `editor.widget` du bloc (`{kind, config}`), hors empreinte : les changer ne
  recharge pas le programme.
- **Barre d'outils** : choix du programme (liste des programmes ; « Nouveau programme… » crée
  un programme vide en observation, identifiant tiré du nom), pause des valeurs en direct (le
  programme continue de tourner sur le Pi), copier (blocs choisis, tous si aucun) et coller ;
  icône d'onglet.
