# Étude — piloter le chauffe-eau LG et les climatiseurs Shorai par GoRules seul

État au 18/12/2026. Contexte : [PROPOSITION-home-rules-energie-shorai.md](PROPOSITION-home-rules-energie-shorai.md)
(règles refaites en graphes, en observation), [TRANSITION-home-rules.md](TRANSITION-home-rules.md),
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (§ 5, étapes 6 à 8).

Question de l'utilisateur : si l'on retirait d'`energy-manager` les règles du chauffe-eau LG
(ThinQ) et des Shorai pour ne garder que GoRules, quelles fonctions ou quels composants
faudrait-il ajouter à home-rules, et quels sont les avantages et les inconvénients d'une
bascule complète ? Aujourd'hui `energy-manager` est le seul pilote ; les graphes
`chauffe-eau-observation` et `shorai-3x-observation` refont sa **décision** et la comparent,
sans rien commander.

## 1. Ce qu'`energy-manager` fait en plus de la décision

La décision (ce que veut la règle) est la petite partie, déjà refaite en graphes. Le reste est
de l'exécution à état, absent de home-rules :

| | Chauffe-eau LG (`logic/water_heater`, 1 180 lignes, 18 tests) | Shorai (`logic/toshiba_ac`, 2 240 lignes, 38 tests) |
|---|---|---|
| Décision | `rules::evaluate` toutes les 5 min (refaite) | créneau, régulation, budget par unité (refaits) |
| Garde rapide | coupure toutes les 30 s sur la moyenne batterie de la dernière minute (échantillons de 10 s, au moins 6, de moins de 30 s), un cran de moins tout de suite | — |
| Délais et verrous | 900 s entre deux changements de mode ; cuve ≥ 60 °C tenue 600 s ; mode quitté interdit 1 800 s après une descente pour décharge ; tolérance de démarrage 300 s **et** 40 Wh fournis par la batterie depuis le changement ; nouvel essai 120 s après un échec | 60 s entre deux commandes d'une unité ; réglages puis mise en marche (60 s au plus) ; 20 min entre deux bascules de régulation ; 30 min d'arrêt après un délestage ; 15 min de stabilisation entre deux démarrages |
| Coordination | — | démarrages échelonnés (une unité à la fois, sous 750 W) ; délestage de la moins prioritaire en marche, jamais de la première |
| Fraîcheur | MPPT de moins de 120 s | unité 5 min, capteur de pièce 20 min, puissance 5 min, moyenne couverte sur 300 s au moins |
| Commande | API cloud LG ThinQ (`http_clients/lg_thinq.rs`, identifiants dans la configuration d'`energy-manager`) : mode, puis consigne après `temp_set_delay_secs` | MQTT `santuario/toshiba/<unité>/command` (firmware ESP32) |
| Relecture | consigne relue 30 s après l'envoi, renvois limités (un autre client l'a déjà ramenée à 45 °C) | état publié par le firmware, correction des réglages qui diffèrent |
| Publication | Venus (le LG apparaît dans le Cerbo et VRM, entretenu toutes les `keepalive_secs`), `santuario/em/water_heater/*`, métriques vers `daly-bms-server`, `/api/rules-status` | statut retenu `santuario/toshiba_rules/status` (page Toshiba), 30 derniers événements |
| Réglages | section `[water_heater]` de `/etc/daly-bms/config.toml` (seuils SOC, irradiance, TURBO, décharge…) | page Toshiba → `santuario/toshiba_rules/config` (créneaux, priorités, modes auto/observation/manuel, suspensions) |
| Dépendance | — | températures de pièce publiées par une automatisation Home Assistant (`santuario/toshiba_rules/room/<unité>`) |

## 2. Ce qu'il faudrait ajouter

Taille indicative : **P** petit (quelques heures), **M** moyen, **G** gros (plusieurs jours,
tests de parité compris).

### 2.1 Nœuds de la palette « Maison » (dans le graphe)

Aujourd'hui : `appareil.commande`, `appareil.etat`, `minuterie`, `variable`, `notification`.
Ce qu'il a fallu écrire à la main dans les graphes en observation, et qui deviendrait un seul
nœud lisible :

| Nœud | Rôle | Remplace | Taille |
|---|---|---|---|
| **Planning** | liste de créneaux (heure, action, réglages) et saison → créneau en cours, heure du suivant | les 3 nœuds Expression « Heure et saison », « Début du créneau », « Créneau » des Shorai | M (éditeur de créneaux compris) |
| **Hystérésis** | valeur, seuil bas, seuil haut, durée minimale entre deux bascules → état retenu | table « Régulation » + variable `relance` ; ajoute les 20 min de la règle | P |
| **Chrono** | depuis quand une condition est vraie ou une valeur a changé (`depuis_s`), délai minimal entre deux changements | les délais de 600 s, 900 s, 1 800 s, 30 min, 15 min (aujourd'hui : horodatages à ranger soi-même en variables) | P |
| **Consigne d'appareil** | réglage typé d'une famille : Toshiba (`power`, `mode`, `preset`, `pwr_level`, `target_temp`, `fan` en listes fermées), LG (`mode` 0/1/2) ; refuse toute valeur hors liste | une action `appareil.commande` libre | M (avec la famille, § 2.2) |
| **Publication** | publie un état retenu sur un sujet autorisé (statut lu par les pages) | — | P |
| **Énergie depuis un repère** | énergie fournie par la batterie depuis un événement (changement de mode) | rien aujourd'hui : la tolérance de démarrage de 40 Wh n'est pas exprimable | P (avec les compteurs, § 2.2) |
| **Sous-graphe** (`decisionNode`) | un graphe partagé (« régulation Shorai », « garde décharge ») appelé par plusieurs automatismes | les trois copies `shorai-3x` ; refusé aujourd'hui par `automatisme.rs` | M |

ZEN sait déjà exécuter une table ou une expression **en boucle** sur une liste
(`executionMode: loop`) : un seul graphe « climatisation » pourrait décider pour les trois
unités, puis faire la décision transversale (échelonnement, délestage). À vérifier dans
home-rules et l'éditeur avant de s'en servir.

### 2.2 Fonctions du service (hors graphe)

| Fonction | Pourquoi | Taille |
|---|---|---|
| **Familles pilotables non Matter** : commande MQTT avec liste blanche de sujets et de valeurs par objet (`[[objets_mqtt]]` + `commande`) ; `proprietaire` et `proteges` étendus | seul Matter est pilotable aujourd'hui | M |
| **LG ThinQ** : soit client cloud dans home-rules (identifiants dans un fichier root 0600 comme Telegram), soit `energy-manager` gardé comme pilote (§ 4) | le LG n'est commandé aujourd'hui que par le cloud ThinQ | M (client) |
| **Accusé, relecture, renvois** : attendre l'effet dans l'état relu, renvoyer un nombre limité de fois, sinon erreur au journal et Telegram | le cloud LG répond « OK » sans toujours appliquer ; `energy-manager` corrige déjà les réglages Toshiba relus qui diffèrent | M |
| **Intervalle minimal et séquences par famille** : 60 s entre deux commandes d'une unité, réglages avant la mise en marche | protocole de l'appareil, pas logique de la maison : à garder hors des graphes | M |
| **Âge de chaque valeur** (`<clé>_age_s`) | capteur de pièce et état de l'unité arrivent sur des sujets différents ; seul l'âge de l'objet existe | P |
| **Compteurs croissants** (énergie de décharge cumulée) à côté des moyennes de `sources.rs`, échantillons comptés | garde de décharge sur la dernière minute (6 échantillons au moins), tolérance de 40 Wh | P |
| **Persistance au redémarrage** des attentes `pendant_s` et des échéances d'intervalle, déclencheur `demarrage` | aujourd'hui perdues : un pilote ne doit pas « oublier » un verrou de 30 min en redémarrant | M |
| **Limites dures par famille**, vérifiées par l'exécuteur quel que soit le graphe (ex. : jamais TURBO sous un SOC, nombre maximal d'unités en marche la nuit) | une erreur de graphe ne doit pas vider la batterie | P |
| **Repli** : battement de cœur de home-rules surveillé par le pilote ; décision trop vieille → mode sûr (LG VACATION, Shorai selon la règle d'`energy-manager`) ; `WatchdogSec` systemd ; alerte Telegram | home-rules deviendrait critique ; aujourd'hui on peut l'arrêter sans effet | M |
| **Détection des changements extérieurs** (télécommande, page, HA) : changement d'état non provoqué par une commande récente → déclencheur `externe` | suspendre jusqu'au créneau suivant au lieu de corriger l'utilisateur | P |
| **Paramètres éditables** (objet « paramètres » versionné dans l'éditeur) | seuils du chauffe-eau aujourd'hui dans `config.toml` d'`energy-manager` | P |
| **Version candidate en parallèle** : la version modifiée d'un automatisme actif tourne en observation à côté de la version en service, puis la remplace | modifier un pilote sans essai, c'est agir tout de suite sur la batterie | M |
| **Rejeu** : `home-rules rejouer` relit les entrées du journal (jours d'observation) et compare les sorties | prouver la parité hors ligne, et après chaque modification | M |
| **Températures de pièce sans HA** : rôles `capteur_piece` (objets Matter ou BLE du catalogue) | supprime la dépendance à Home Assistant (objectif sans HA) | P |

## 3. Avantages d'une bascule complète

- **Une seule place** pour toutes les règles de la maison, en tables lisibles, modifiables par
  l'utilisateur sans compiler ni redéployer `energy-manager` (`deploy-pi5.sh`, qui
  redémarre `daly-bms` et `energy-manager`).
- **Traçabilité** : chaque décision au journal avec son entrée, la trace nœud par nœud et sa
  raison ; simulateur ; versions comparables et restaurables.
- **Observation intégrée** : toute modification peut d'abord tourner en parallèle.
- **Tests exigés** avant tout passage en actif.
- **Croisement avec le reste de la maison**, aujourd'hui hors de portée d'`energy-manager`
  sans nouveau code Rust : portes BLE (fenêtre ouverte → climatiseur arrêté), présences
  Matter, bouilloire et prises (étape 6 du plan, consommations), boutons.
- **Sans Home Assistant** : capteurs de pièce lus directement dans le catalogue.
- `energy-manager` réduit au critique (DVCC, ATS, DEYE, onduleurs) : moins de risque à
  chacun de ses déploiements.

## 4. Inconvénients et risques

- **La logique à état domine** : délais, verrous, séquences, échelonnement, relectures
  représentent l'essentiel du code d'`energy-manager` (la décision du chauffe-eau tient en
  une table ; `schedule.rs` fait 1 586 lignes). En graphes, ces états deviennent des
  variables et des horodatages répartis dans les nœuds, plus durs à relire qu'en Rust.
- **Langage d'expressions faible** : pas de typage ni d'analyse avant l'exécution, une sortie
  `null` disparaît, les gabarits rendent du texte. Les erreurs apparaissent à l'exécution, pas
  à la compilation. Les 56 tests Rust seraient à réécrire en cas de test JDM.
- **home-rules devient critique** : une panne, un blocage ou une mise à jour laisse les
  appareils dans leur dernier état (un LG en TURBO la nuit sur batterie, des Shorai en marche)
  tant que le repli n'existe pas.
- **Secrets LG dupliqués** si le client cloud passe dans home-rules.
- **Pages et VRM** lisent les sujets d'`energy-manager` (statut Toshiba, Venus, métriques) :
  à reprendre ou à adapter.
- **Modification en direct** : un graphe enregistré agit tout de suite sur un appareil qui
  consomme ; sans version candidate ni limites dures, une erreur de saisie coûte de l'énergie.
- **Coût** : les composants du § 2, puis des semaines de parité ; pendant la transition, deux
  services pour un même appareil (règle « un seul pilote par actionneur » à tenir).
- zen-engine est lourd (binaire de 28,9 Mo, ≈ 14 Mo de mémoire) mais dans son propre
  processus ; l'évaluation (0,1 à 0,6 ms) est négligeable.

## 5. Recommandation : décision dans GoRules, exécution en Rust

Option (2) de la PROPOSITION § 4, plutôt qu'une bascule complète :

- **GoRules décide** : mode voulu du LG, action et préréglage voulus de chaque Shorai. Les
  tables restent lisibles et modifiables, avec le journal, les tests, l'observation et le
  croisement avec la maison.
- **`energy-manager` devient le pilote** de ces deux appareils : il reçoit la décision
  (par exemple `santuario/em/water_heater/voulu`, `santuario/toshiba_rules/voulu`) et garde ce
  qu'il fait bien et qui est testé : client LG, relecture et renvois, publication Venus,
  séquences et intervalle entre commandes, échelonnement. Il garde aussi les **gardes de
  sûreté** en dernier recours, quelle que soit la décision : coupure rapide sur décharge,
  verrou de 1 800 s.
- **Un interrupteur par appareil** dans `energy-manager` : `regle` (comme aujourd'hui) ou
  `pilote` (suit home-rules). Retour arrière immédiat ; si la décision de home-rules a plus
  de quelques minutes, retour automatique à `regle`.

Composants nécessaires dans ce cas : Chrono, Hystérésis, Planning (§ 2.1, pour la lisibilité),
publication de la décision sur un sujet autorisé, âge de chaque valeur, compteurs, persistance,
limites dures, rejeu (§ 2.2). Inutiles : client LG, relecture, séquences (restent dans le
pilote).

Ordre proposé, chaque étape sur décision de l'utilisateur :

1. Fin de l'observation en parallèle (3 à 7 jours) : part d'« identique », aucun écart
   inexpliqué (PROPOSITION § 2 et § 3.4).
2. Chauffe-eau d'abord : une seule table de décision, un seul appareil, gardes de sûreté
   déjà dans le pilote.
3. Shorai ensuite, en un graphe « climatisation » unique (boucle sur les unités, sous-graphe
   partagé) ; créneaux toujours lus dans la page Toshiba (option A), ou passés dans une table
   du graphe (option B) si la page cesse de régler les unités.
4. La bascule complète (option 3) ne se justifierait qu'avec un autre appareil que seul
   home-rules saurait coordonner, et après le repli et la version candidate.

## 6. Alternative proposée par l'utilisateur : logic-mesh

Relevé le 18/12/2026 sur le dépôt `rracariu/logic-mesh` (version 2.1.1 du 28/11/2026) :

- **Nature** : moteur de flux de données en Rust (Tokio, aussi en WebAssembly) ; des blocs
  reliés par des fils, chaque bloc garde son état et ne s'exécute que si une entrée change.
  Licence BSD-3, versionnage sémantique, actif (2.0.0 et 2.1.x en novembre 2026), un
  mainteneur principal (336 commits sur 341), 22 étoiles, ≈ 14 000 téléchargements.
- **Blocs** (≈ 100, vocabulaire de la régulation de bâtiment, ASHRAE G36) : ils couvrent
  presque tout ce que le § 2.1 propose d'ajouter à GoRules.

| Besoin (§ 2) | Bloc logic-mesh |
|---|---|
| « Tenu pendant », Chrono, délai entre changements | `OnDelay` (vrai après `delay` ms continus), `OffDelay`, `OneShot`, `RateLimit`, `Runtime`, `CycleCount` |
| Hystérésis (relance Shorai) | `Deadband` (bascule à `high`, retombe à `low`, état gardé entre les deux) |
| Planning | `Schedule` (fenêtre `HH:MM`, jours ; décalage `tzOffset` **fixe**, sans heure d'été), `Calendar`, `Sun` |
| Énergie depuis un repère (40 Wh) | `Integrator` (remise à zéro sur front de `reset`) |
| Démarrages échelonnés | `Sequencer` (paliers, délais de montée et de descente), `LeadLag` (rotation) |
| Dérogation manuelle | `PriorityArray` (niveaux façon BACnet : manuel au-dessus de l'automatique) |
| Moyennes, régulation | `MovingAverage`, `Ema`, `Pid`, `Reset`, `Clamp` |

- **Entrées et sorties** : trait `Connector` (`subscribe`/`publish`/`request`) et blocs
  `ExternalIn`/`ExternalOut`/`Request` ; aucun connecteur MQTT, Matter ou Telegram fourni.
- **Programmes** : JSON versionné (blocs, valeurs des broches, positions). L'état d'exécution
  (minuterie en cours, intégrale, bascule) n'en fait pas partie : perdu au redémarrage, comme
  les attentes `pendant_s` de home-rules.
- **Éditeur** (SvelteKit) : le moteur tourne dans le navigateur ; pas de mode « éditer le
  programme qui tourne sur le serveur ». Chargement, enregistrement et valeurs en direct
  depuis le Pi5 seraient à construire.
- **Absents** : tables de décision, cas de test, journal des décisions, versions, mode
  observation, garde-fous par objet. C'est un moteur, pas une plateforme : ces fonctions
  sont aujourd'hui celles de home-rules.
- **Mémoire** : non mesurée ici. home-rules avec zen-engine tient déjà en ≈ 14 Mo : l'écart
  possible ne départage pas sur le Pi5.

Avis :

- Pour la partie **à état** (délais, verrous, hystérésis, échelonnement, intégrale, priorité
  manuel/automatique), logic-mesh est mieux adapté que GoRules : c'est son domaine, alors que
  GoRules est un moteur de décision sans état. La bouilloire y tiendrait en 6 blocs
  (puissance → `GreaterThan` 1300 → `OnDelay` 240 s → `OneShot` 60 s → `Not` → prise).
- Pour les **décisions à plusieurs règles** (table du chauffe-eau : 9 lignes, la première qui
  s'applique), GoRules reste plus lisible : en blocs, chaque ligne devient un assemblage de
  comparateurs et de portes.
- logic-mesh ne remplacerait que le **moteur** : catalogue, exécution Matter, garde-fous,
  journal, tests, versions, observation et API resteraient ceux de home-rules.
- Risques : un seul mainteneur et peu d'utilisateurs ; éditeur à intégrer côté serveur ;
  `Schedule` sans heure d'été.

Essai proposé avant toute décision, sur l'instance d'essai du Pi5 (comme l'étape 1 du plan
pour zen-engine) :

1. logic-mesh dans home-rules comme second type d'automatisme (« programme »), avec un
   connecteur vers le catalogue (`ExternalIn` = valeur d'un objet, `ExternalOut` = action
   passant par les mêmes garde-fous et le même journal) ;
2. bouilloire et régulation d'une Shorai (`Deadband` + `Schedule`) réécrites en blocs, en
   observation à côté des graphes GoRules ;
3. mesures : mémoire, processeur, binaire, comportement au redémarrage, lisibilité comparée ;
4. décision de l'utilisateur : GoRules seul, logic-mesh seul, ou les deux (tables GoRules
   pour décider, blocs logic-mesh pour la régulation à état) — la combinaison couvrirait le
   mieux les besoins, au prix de deux éditeurs.

Suite : l'utilisateur a proposé un plan « Logic-Mesh comme socle, bloc `DecisionTable`
encapsulant zen-engine » ; sa version révisée (hébergée dans home-rules, pas dans
`energy-manager`) est [PLAN-decision-et-regulation.md](PLAN-decision-et-regulation.md).
