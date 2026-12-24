# Plan — moteur de décision et de régulation (GoRules ZEN + Logic-Mesh dans home-rules)

État au 18/12/2026. Plan de l'utilisateur, révisé après vérification dans le code. Contexte :
[ETUDE-bascule-gorules-chauffe-eau-shorai.md](ETUDE-bascule-gorules-chauffe-eau-shorai.md)
(§ 5 recommandation, § 6 logic-mesh), [TRANSITION-home-rules.md](TRANSITION-home-rules.md),
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (§ 0 règles de travail, qui
s'appliquent ici). Aucune phase ne démarre sans l'accord de l'utilisateur.

## 1. Objectif

Deux besoins complémentaires :

- **Décider** : tables de décision auditables (GoRules JDM, politiques « first » et
  « collect », expressions ZEN). Moteur sans état.
- **Réguler** : contrôle à mémoire (délais, hystérésis, intégrale, séquences, priorité
  manuel/automatique). C'est ce qui manque à GoRules.

| Moteur | Apport | Limite |
|---|---|---|
| GoRules zen-engine | tables, politiques d'application, écosystème mûr, crate Rust | ni état, ni déclencheurs, ni flux continu ; évaluation dans un `Future` non `Send` |
| Logic-Mesh 2.1.1 (BSD-3) | flux de données réactif sur Tokio, ≈ 100 blocs de régulation (`OnDelay`, `OffDelay`, `OneShot`, `Deadband`, `Integrator`, `Sequencer`, `PriorityArray`, `Schedule`…), blocs ajoutés par `#[block]` | jeune, un mainteneur ; état d'exécution non enregistré ; éditeur qui fait tourner le moteur dans le navigateur ; `Schedule` à décalage horaire fixe |

Convention : **une règle → une table ZEN ; une régulation → un programme Logic-Mesh**.

## 2. Décisions d'architecture

1. **Logic-Mesh est le socle d'exécution réactive**, et un **bloc `DecisionTable`** encapsule
   zen-engine (sémantique GoRules conservée telle quelle, aucune réécriture de la logique de
   table).
2. **L'hôte est home-rules**, pas `energy-manager` :
   - zen-engine a été retiré d'`energy-manager` le 23/06/2026 (commit 3da9059, POC jugé
     lourd : `Cargo.lock` allégé de 1 737 lignes) ; conclusion d'alors : seulement dans un
     processus séparé ;
   - `energy-manager` porte le critique (DVCC, inverseur de source, DEYE) : un moteur jeune
     n'y entre pas, et son repli ne peut pas vivre dans le processus qui tombe ;
   - home-rules a déjà ce que le plan initial prévoyait de construire : thread `moteur-zen`
     avec un runtime `current_thread` (`src/moteur.rs`), catalogue Matter, BLE et MQTT,
     exécution Matter avec garde-fous (propriétaire, protégés, débits), minuteries en
     échéances absolues, variables, journal avec trace, versions, tests, mode observation,
     simulateur, éditeur JDM, API ; 10 automatismes en service.
3. **`energy-manager` devient le pilote** du chauffe-eau LG et des Shorai, avec un
   **interrupteur par appareil** : `energy-manager` (ses règles, comme aujourd'hui) ou
   `moteur` (il applique la décision de home-rules). Il garde ce qui est testé et
   critique : client LG ThinQ, relecture et renvois de consigne, publication Venus,
   séquences et intervalle entre commandes Toshiba, échelonnement, **gardes de sûreté**
   (coupure rapide sur décharge, verrou de 1 800 s), quelle que soit la décision.
4. **Repli** : décision absente ou trop vieille → retour automatique de l'appareil à
   `energy-manager` (règles testées). Des valeurs fixes de repli (par exemple LG en
   VACATION, mode sûr pour la batterie) ne s'appliqueraient que sur décision de
   l'utilisateur. Pas d'« arrêt » des Shorai par défaut en hiver.

```
┌────────────────────────────────────┐      ┌──────────────────────────────────────────┐
│ energy-manager (critique)          │      │ home-rules (processus séparé)            │
│ - DVCC, inverseur, DEYE…           │      │ - catalogue Matter / BLE / MQTT          │
│ - pilote LG et Shorai              │◀─────│ - automatismes JDM (en service)          │
│ - interrupteur par appareil        │ MQTT │ - programmes Logic-Mesh (nouveau)        │
│ - gardes de sûreté, relecture LG,  │décis.│ - bloc DecisionTable → moteur-zen        │
│   Venus, séquences Toshiba         │      │ - garde-fous, observation, journal       │
└────────────────────────────────────┘      │ - état : SQLite (échéances UTC)          │
                                            └───────────────┬──────────────────────────┘
                                                            │ métriques
                                          daly-bms-server (import Prometheus) → Grafana
```

## 3. Composants

### 3.1 Bloc `DecisionTable`

- Bloc Logic-Mesh dans le graphe : broches d'entrée → contexte JSON → requête au thread
  `moteur-zen` existant par canal → résultat sur les broches de sortie. Le runtime principal
  n'attend jamais `evaluate()` (évaluation mesurée ici : 0,1 à 0,6 ms).
- La table est un graphe JDM de home-rules, référencé par identifiant et version, édité
  dans l'éditeur JDM existant (lisibilité des tables : c'est la raison de garder ZEN ; pas
  de JSON brut).
- Trace ZEN écrite au journal (entrée, sortie, nœuds, durée), jamais propagée dans le
  graphe réactif.
- Une seule conception : le bloc dans le graphe. Pas d'évaluation extérieure injectée par
  un connecteur (deux chemins pour la même chose).

### 3.2 Connecteurs Logic-Mesh

- **Entrée** (`ExternalIn`) : une valeur d'un objet du catalogue (`objet` + clé), avec son
  âge.
- **Sortie** (`ExternalOut`) : une action qui passe par l'exécuteur de home-rules, donc par
  les garde-fous (objets pilotables, protégés, débits), par l'état de l'automatisme
  (inactif / observation / actif) et par le journal. Publication seulement sur changement et
  après une période de démarrage (`ExternalOut` publie sinon au chargement du programme).
- **Décision vers `energy-manager`** : sortie dédiée qui publie sur des sujets réservés (par
  exemple `santuario/home-rules/decision/<appareil>`), non retenus, avec l'heure UTC et la
  durée de validité, republiés à chaque période (battement).

### 3.3 Fraîcheur

- **Âge de chaque entrée** (`<clé>_age_s` dans le catalogue) ; chaque programme fixe l'âge
  maximal de ses entrées (repères d'`energy-manager` : unité Toshiba 300 s, capteur de pièce
  1 200 s, puissance 300 s, MPPT 120 s). Entrée trop vieille → sortie « données manquantes »
  → la table garde l'état ou laisse la main.
- **Validité de la décision** côté `energy-manager` : au moins trois périodes d'évaluation
  (exemple : décision du LG toutes les 5 min → 15 min). Au-delà, retour à `energy-manager`.
- **Surveillance du moteur** : thread `moteur-zen` et ordonnanceur Logic-Mesh vivants
  (battement dans `santuario/home-rules/status`) ; canal fermé ou moteur bloqué → plus de
  décision publiée → retour automatique à `energy-manager`, alerte Telegram.
- Horodatages en UTC (enregistrables), jamais `Instant`.

### 3.4 Persistance de l'état

- Logic-Mesh n'enregistre que le programme (blocs, valeurs des broches, positions), pas son
  état d'exécution, qui vit dans les champs privés des blocs. Il faut une interface
  `etat()` / `restaurer()` sur les blocs à mémoire : modification de la crate (copie ou
  contribution amont) ou blocs à mémoire écrits chez nous avec `#[block]`. **Faisabilité à
  établir en phase 0.**
- Enregistrer des **échéances absolues en UTC** (fin d'un délai, fin d'un verrou), pas un
  temps écoulé : un verrou de 30 min reste un verrou de 30 min après un redémarrage.
- Base : SQLite de home-rules (`home-rules.db`, déjà en place, comme les minuteries). REDB
  n'est en place que dans `daly-bms-server` et `metrics-store`, et un fichier redb ne
  s'ouvre que dans un processus : une base REDB propre à home-rules serait possible mais
  n'apporte rien ici.
- Écriture à chaque changement d'un état à mémoire (déclenchement, bascule, remise à zéro
  d'une intégrale), et instantané périodique pour les intégrales ; restauration avant le
  démarrage des programmes ; état d'une version antérieure du programme écarté.

### 3.5 Éditeurs

- **Tables** : éditeur JDM de home-rules (en service).
- **Programmes** : l'éditeur SvelteKit de Logic-Mesh fait tourner le moteur dans le
  navigateur ; à adapter : chargement et enregistrement par l'API de home-rules, versions,
  valeurs en direct du Pi5. Dans le navigateur, le bloc `DecisionTable` peut appeler
  `POST /api/simuler` de home-rules au lieu d'embarquer ZEN (à vérifier).
- Éditeur graphique à mettre en place (F14, après la phase 1). D'ici là : programmes en
  JSON dans l'onglet JSON, avec cas de test.

### 3.6 Observabilité

- Journal de home-rules (exécutions, trace, décisions, refus) et `santuario/home-rules/stats`.
- Grafana en lecture seule : métriques poussées vers `daly-bms-server`
  (`POST /api/v1/import/prometheus`, comme le fait `energy-manager` pour le chauffe-eau) ;
  Grafana ne lit pas REDB directement.

### 3.7 Heure d'été

`Schedule` prend un décalage UTC fixe (`tzOffset`) : relier cette broche à une entrée
fournie par home-rules (décalage local recalculé au changement d'heure). À tester aux deux
changements d'heure.

## 4. Phases

| Phase | Contenu | Validé quand |
|---|---|---|
| 0. Cadrage | 10 à 15 fonctionnalités, gelées ; cartographie des automatismes (bouilloire, chauffe-eau LG, 3 Shorai) ; **test décisif** : capturer et restaurer l'état d'un `OnDelay` et d'un `Integrator` ; mémoire mesurée — **résultats : [PHASE0-decision-regulation.md](PHASE0-decision-regulation.md)** (persistance faisable sans modifier la crate ; liste F1–F13 validée le 22/12, F14 éditeur graphique ajoutée) | l'utilisateur valide la liste ; persistance faisable (avec ou sans modification de la crate) |
| 1. Socle | Logic-Mesh dans home-rules, type d'automatisme « programme », sur l'instance d'essai (port 8093) ; connecteurs entrée/sortie (§ 3.2) avec garde-fous et observation — **validé sur le PC le 22/12** (contrat : TRANSITION-home-rules.md § 5) ; **installé sur :8093 puis en production (:8092) le 22/12** (chaîne Rust provisoire sur l'eMMC, TRANSITION § 3.1 et § 3.6) | un programme en observation journalise ses actions sans rien envoyer |
| 2. `DecisionTable` | bloc branché sur `moteur-zen`, référence à un graphe JDM versionné, trace au journal — **validé sur le PC le 22/12** (42 cas identiques ; contrat : TRANSITION-home-rules.md § 5) | mêmes résultats que le graphe JDM seul sur ses cas de test |
| 3. État | interface d'état des blocs, échéances UTC, SQLite, restauration — **validé le 22/12** sur le PC (test `reprise_apres_redemarrage` contre un témoin) et sur le Pi5 (instance :8093 redémarrée pendant un délai de 120 s : action à l'échéance d'origine + 0,5 s) ; contrat : TRANSITION-home-rules.md § 5 | redémarrage pendant un délai et pendant un verrou : reprise à l'échéance prévue |
| 4. Observation réelle | bouilloire et régulation d'une Shorai en programmes, en observation à côté des graphes GoRules ; métriques vers Grafana ; heure d'été — **commencée le 22/12** en production : `bouilloire-programme`, `chauffe-eau-programme` et `shorai-32-programme` (hystérésis dans un `DeadbandP`) en observation ; relevés de quelques jours, Grafana et heure d'été restent à faire | décisions identiques ou écarts expliqués ; lisibilité jugée par l'utilisateur |
| 5. Pilote | `energy-manager` : sujets de décision, interrupteur `energy-manager`/`moteur` par appareil, retour automatique sur décision trop vieille — **côté home-rules fait le 23/12** (décision de l'utilisateur : chauffe-eau LG et Shorai seulement, règles d'`energy-manager` gardées en secours) : bloc `Decision` publiant `<prefixe>/decision/<appareil>` toutes les 60 s, étiquette « prioritaire » (confirmations, alertes Telegram), contrat TRANSITION-home-rules.md § 5 ; `chauffe-eau-programme` et `shorai-31/32/33-programme` (table commune `shorai-decision`) publient en observation, en production depuis le 23/12 12:49 UTC (premières décisions identiques à `energy-manager`). **Côté `energy-manager`, chauffe-eau** (en production depuis le 24/12, sur `energy-manager`) : lecture de la décision, interrupteur `water_heater.pilote` (`energy-manager`/`automatismes`), garde-fous gardés, retour automatique sur décision absente, en observation ou de plus de 180 s (docs/app-energy-manager.md § 4.4). **Reste** : interrupteur des Shorai | coupure de home-rules → retour à `energy-manager` dans le délai prévu |
| 6. Migration | chauffe-eau LG (une table et ses délais), puis les trois Shorai (une table partagée, un programme par unité), chacun après parité en observation ; ordre : LG, Shorai-33, 31, 32, avec un essai de retour automatique à chaque fois | 3 jours sans écart inexpliqué avant chaque bascule (critère retenu le 23/12) |
| 7. Durcissement | tests d'intégration, de redémarrage, de décision périmée, de panne du thread ZEN | tous passés |

## 5. Risques

| Risque | Impact | Parade |
|---|---|---|
| Logic-Mesh abandonné | élevé | usage limité à la régulation ; tables dans ZEN ; repli de la régulation dans les blocs écrits chez nous ou dans `energy-manager` ; interrupteur `energy-manager` toujours disponible |
| État d'exécution non restaurable sans modifier la crate | élevé | test décisif en phase 0 ; sinon blocs à mémoire écrits chez nous |
| Perte d'état au redémarrage | critique | phase 3 obligatoire avant toute bascule en `moteur` |
| Entrée muette ou décision périmée appliquée | critique | âge de chaque entrée, validité côté `energy-manager`, battement, retour automatique |
| Commande au chargement d'un programme ou en rafale | élevé | sortie par l'exécuteur (garde-fous, débits, observation), publication sur changement après démarrage |
| Deux éditeurs | moyen | convention table / programme ; tables dans l'éditeur JDM existant |
| Heure d'été de `Schedule` | moyen | décalage fourni par home-rules, test aux changements d'heure |
| Dérive du périmètre | moyen | liste gelée en phase 0 |

## 6. Hors périmètre

- Connecteurs Matter, MQTT, BLE : déjà dans home-rules (catalogue, exécuteur).
- Blocs sans usage ici (psychrométrie…).
- Migration de tous les automatismes d'un coup.
- Rejeu du journal : utile pour prouver la parité, mais l'observation en parallèle (déjà en
  place) suffit pour commencer ; à ajouter en phase 7 si besoin.

## 7. À trancher par l'utilisateur

- Liste des 10 à 15 fonctionnalités (phase 0).
- Interface d'état : modifier la crate (contribution amont souhaitée ?) ou blocs à mémoire
  écrits chez nous, selon le test de phase 0.
- Valeurs fixes de repli par appareil (aucune par défaut).
- Noms des sujets de décision.
