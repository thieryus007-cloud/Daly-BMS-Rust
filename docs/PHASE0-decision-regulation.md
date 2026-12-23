# Phase 0 — cadrage du moteur de décision et de régulation

Résultats de la phase 0 du [plan](PLAN-decision-et-regulation.md) (§ 4), au 22/12/2026.
Essai : [`contrib/home-rules/essais/lm-phase0/`](../contrib/home-rules/essais/lm-phase0/)
(`cargo run --release` pour le test d'état, `cargo run --release -- memoire <N>` pour la
mémoire). Crate évaluée : `logic-mesh` 2.1.1, sans la fonctionnalité `js` (WebAssembly de
l'éditeur).

## 1. Test décisif : capturer et restaurer l'état

**Résultat : faisable sans modifier la crate.**

La crate permet d'écrire des blocs hors d'elle (`#[block]`, `#[derive(BlockProps)]`,
`registry::register::<B>()`, bibliothèque `santuario`). L'essai reprend `OnDelay` et
`Integrator` (code BSD-3, mention de copyright conservée) en `OnDelayP` et `IntegratorP`,
avec un magasin d'état indexé par l'UUID du bloc : le bloc y écrit à chaque changement et
le relit à sa première exécution.

Scénario : moteur A, 1 s de marche ; capture ; 1 s d'arrêt ; magasin vidé (redémarrage) puis
restauré ; moteur B avec les mêmes UUID et les mêmes entrées. Témoin : même scénario sans
restauration.

| Mesure | Avec restauration | Témoin | Attendu |
|---|---|---|---|
| `OnDelayP` (délai 3 s) : sortie vraie après la reprise | 1,10 s | 3,08 s | ≈ 1,0 s / ≈ 3,0 s |
| `IntegratorP` (1 000 W) : cumul 0,5 s après la reprise | 1 504 W·s | 502 W·s | ≈ 1 500 / ≈ 500 |

L'échéance d'origine du délai est tenue à travers l'arrêt (0,1 s = pas d'interrogation du
test) ; l'intégrale reprend sa valeur sans intégrer la durée de l'arrêt (entrée inconnue
pendant l'arrêt).

## 2. Constats techniques

| Constat | Conséquence |
|---|---|
| L'horloge des blocs (`current_time_millis`) est l'heure UTC murale (ms Unix), pas une horloge monotone | Les horodatages des blocs (`pending_since_ms`, `last_time_ms`…) sont des échéances absolues : on les enregistre tels quels |
| L'état des blocs à mémoire est dans des champs privés, sans interface de lecture ou d'écriture | Les blocs d'origine à mémoire perdent leur état au redémarrage (liste ci-dessous) ; on écrit nos versions persistantes des seuls blocs utiles |
| `Deadband` et `FlipFlop` gardent leur mémoire dans leur propre sortie | Au redémarrage, sortie vide : une hystérésis dont l'entrée est dans la bande repart à « faux ». Versions persistantes nécessaires |
| À la reprise, un bloc s'exécute avant de recevoir ses entrées | **Règle des blocs persistants : une entrée inconnue ne remet pas l'état à zéro** ; seul un « faux » explicite le fait (sans elle, la restauration est perdue au chargement) |
| Interroger le moteur toutes les 20 ms (`inspect_block`, deux requêtes) affame les blocs du moteur mono-thread | Lecture par abonnement `Watch`, jamais par interrogation rapide |

Blocs d'origine à mémoire interne (perdue au redémarrage) : `OnDelay`, `OffDelay`,
`OneShot`, `RateLimit`, `Runtime`, `CycleCount`, `PID`, `Sequencer`, `LeadLag`,
`TrimRespond`, `Integrator`, `Derivative`, `Ema`, `MovingAverage`, `ChangeOfValue`,
`SampleHold`, `Trigger` ; mémoire dans la sortie : `Deadband`, `FlipFlop`. Sans mémoire :
comparaisons, logique, calcul, `Latch` (porte), `PriorityArray`.

## 3. Mémoire

Mesurée sur le PC (Windows x86-64, moteur mono-thread, groupes de 4 blocs reliés :
`OnDelayP`, `IntegratorP`, `OnDelay`, `Add`) :

| Programme | Mémoire résidente | Mémoire privée | CPU (un cœur) |
|---|---|---|---|
| Moteur vide | 4,8 Mo | 0,8 Mo | 0 % |
| 100 blocs | 6,0 Mo | 1,5 Mo | 0,8 % |
| 400 blocs | 7,6 Mo | 3,0 Mo | 0,8 % |

Environ 5,5 Ko par bloc. Les automatismes visés demandent 60 à 100 blocs. **Mesure sur le
Pi5 à refaire** quand il pourra compiler (sa chaîne Rust est sur le NVMe, hors service).

## 4. Fonctionnalités (liste gelée)

Liste validée par l'utilisateur le 22/12/2026. Toute fonctionnalité nouvelle passe par une
révision explicite de cette liste.

| # | Fonctionnalité |
|---|---|
| F1 | Programme Logic-Mesh comme type d'automatisme de home-rules : états inactif / observation / actif, versions, journal, comme les graphes JDM |
| F2 | Entrée catalogue : objet + clé, avec son âge ; âge maximal par entrée ; valeur inconnue tant que rien n'est reçu |
| F3 | Sortie action par l'exécuteur de home-rules (garde-fous, objets protégés, débits, observation) ; publication sur changement seulement, après une période de démarrage |
| F4 | Sortie décision vers `energy-manager` : sujet réservé `santuario/home-rules/decision/<appareil>`, non retenu, heure UTC, durée de validité, republiée à chaque période |
| F5 | Bloc `DecisionTable` : graphe JDM de home-rules (identifiant + version) évalué sur le thread `moteur-zen`, trace au journal |
| F6 | Blocs persistants `santuario` : `OnDelayP`, `OffDelayP`, `OneShotP` (impulsion, minuterie), `IntegratorP`, `DeadbandP` (hystérésis), `FlipFlopP` (mémoire marche/arrêt) |
| F7 | Blocs d'origine sans mémoire, tels quels : comparaisons, `And`/`Or`/`Not`, `Add`/`Sub`/`Mul`/`Min`/`Max`/`Clamp`/`Abs`, `Latch` |
| F8 | Heure : UTC + décalage local fourni par home-rules (heure d'été) ; plages horaires (hiver, plages de marche des Shorai) |
| F9 | Répartition d'un budget de puissance par priorité (Shorai : 900 W, la 32 en premier) |
| F10 | Fraîcheur : entrée trop vieille → « données manquantes » → pas d'action ni de décision publiée |
| F11 | Persistance : SQLite (`home-rules.db`), écriture à chaque changement d'état, instantané périodique des intégrales, restauration avant le démarrage, état d'une autre version du programme écarté |
| F12 | Observabilité : journal (entrées, sorties, décisions, refus), abonnement `Watch`, métriques vers `daly-bms-server` |
| F13 | Cas de test d'un programme avec horloge simulée : les blocs persistants prennent l'heure d'une horloge fournie par home-rules (un délai de 240 s se teste sans attendre 240 s) |
| F14 | Éditeur graphique des programmes : l'éditeur SvelteKit de Logic-Mesh adapté à l'API de home-rules (chargement, enregistrement, versions, valeurs en direct du Pi5) ; ajouté le 22/12 à la demande de l'utilisateur, après le socle (phase 1) |
| F15 | Palette complète, affichages et commandes dans l'éditeur graphique : tous les blocs d'origine de Logic-Mesh sauf `ExternalIn`, `ExternalOut`, `Request` (HTTP depuis le Pi, hors garde-fous) et les blocs à mémoire remplacés par F6 ; blocs d'affichage (afficheur, étiquette, voyant, cadran, barre, courbes) et de commande (curseur, saisie, case à cocher, bouton, liste de choix, table de valeurs) dont la consigne s'applique au programme en service, gardée au redémarrage et inscrite au journal ; barre d'outils (choix et création d'un programme, pause des valeurs en direct, copier/coller) ; ajouté le 23/12 à la demande de l'utilisateur, d'après les copies d'écran de la démonstration Logic-Mesh |

Hors liste : connecteurs `ExternalIn`/`ExternalOut` et `Request` d'origine (remplacés par F2,
F3). Les blocs d'origine à mémoire admis par F15 (`Pid`, `LeadLag`, `Sequencer`, `Ema`,
`MovingAverage`, `SampleHold`, …) repartent de zéro au redémarrage du service ou au
rechargement du programme, et les blocs d'heure d'origine (`Schedule`, `Sun`, `Calendar`,
`Now`) lisent l'heure réelle du Pi, sans l'horloge simulée de F13 : l'aide de chaque bloc le
dit dans la palette.

## 5. Cartographie des automatismes

| Automatisme | Aujourd'hui | Programme | Fonctionnalités |
|---|---|---|---|
| Bouilloire (A3, actif) | Graphe JDM : déclencheur `etat` > 1 300 W pendant 240 s, minuterie 60 s | `power_w` → `Gt` 1 300 → `OnDelayP` 240 s → action « off » + `OneShotP` 60 s → action « on » | F1, F2, F3, F6, F7, F13 |
| Chauffe-eau LG (observation, piloté par `energy-manager`) | Graphe JDM (table) : SOC, puissance batterie moy. 300 s, irradiance, MPPT bridés, `ignore_ac_in`, température et mode | Table existante en `DecisionTable` + `DeadbandP` sur le SOC (92/95 %) + `OnDelayP` (stabilité irradiance, bridage) + `IntegratorP` (énergie batterie au démarrage, 40 Wh) → décision vers `energy-manager` | F2, F4, F5, F6, F10, F11 |
| Shorai 31, 32, 33 (observation, pilotées par `energy-manager`) | Graphes JDM (table) : température pièce et unité, puissance, réglage, règle, budget (900 s, 15 min, hiver), autres unités, variable `relance` | Table par unité en `DecisionTable` + `DeadbandP` (température pièce) + plages horaires + répartition du budget + anti-court-cycle (`OnDelayP`/`OffDelayP`) → décision vers `energy-manager` | F2, F4, F5, F6, F8, F9, F10, F11 |

## 6. Décisions

| Sujet | Décision (22/12/2026) |
|---|---|
| Liste des fonctionnalités | F1 à F13 validées et gelées ; F14 (éditeur graphique) ajoutée le 22/12 et F15 (palette complète, affichages et commandes) le 23/12, à la demande de l'utilisateur |
| Interface d'état | Blocs persistants écrits chez nous (prouvé ici, aucune modification de la crate) |
| Compilation | Sur le PC tant que le Pi5 n'a pas sa chaîne Rust ; un NVMe de 512 Go remplace l'ancien (livraison attendue sous 2 à 3 jours), puis compilation et essais sur le Pi5 comme avant |
