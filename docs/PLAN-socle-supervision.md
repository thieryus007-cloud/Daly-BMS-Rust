# Plan — socle commun de supervision, prévision, optimisation et assistant IA

Document de départ pour une **nouvelle conversation**. Il analyse ce qui est en place
(automatismes Logic-Mesh, tables de décision GoRules, alertes, règles d'`energy-manager`) et
propose un socle commun, construit **à côté** de l'existant, sans rien casser. Rédigé le
23/12/2026 à partir du code de la branche `feat/home-rules` (8394c56) et de l'état de
production du Pi5.

---

## 0. Message pour ouvrir la nouvelle conversation

À coller tel quel :

> Lis entièrement `docs/PLAN-socle-supervision.md` du dépôt Daly-BMS-Rust (worktree
> `C:\Daly-home-rules`, branche `feat/home-rules` identique à `main`), puis
> `docs/TRANSITION-home-rules.md` §§ 5–6 et `docs/PLAN-decision-et-regulation.md` § 2.
> La phase 0 est faite (`docs/contrats-socle.md`, crate `crates/socle`), les phases 1, 2, 3,
> 4-5 et 7 sont en production, la phase 6 active pour les Shorai, le chauffe-eau et le
> lave-linge, les outils de brouillon et de simulation de la phase 8 en production, les six
> automatismes et les cinq règles d'alerte rédigés par l'IA actifs, les étapes 9.0 à 9.4 en
> service avec leur essai de retour (§ 6, « État de la phase … »). Il reste les relevés
> datés (commandes : `docs/TRANSITION-home-rules.md` § 7) : phase 3 à partir du 31/12 ;
> phases 6 et 9, 7 jours actifs sans écart durable, vers le 02/01 ; phases 4-5 le 08/01, avec
> l'effet du masque d'horizon sur le PV et la décision sur le biais de la consommation
> (« État des phases 4 et 5 »). L'assistant intégré
> attend le crédit Anthropic ; lieux, prises Matter, canaux 2-3 de B1 et autres choix de
> l'utilisateur ne sont pas nécessaires pour le moment (utilisateur, 27/12). Appuie-toi sur
> ces contrats. Les décisions du § 7 sont prises.
> Respecte les règles de travail du § 8. Avant chaque étape, annonce le résultat attendu ;
> mon accord vaut pour toute une tâche, pas pour chaque étape (§ 8 ; une OTA le redemande).

---

## 1. Synthèse

| Demande | Proposition | Risque pour l'existant |
|---|---|---|
| Unifier ou donner un socle commun | Pas de fusion des moteurs. Six contrats partagés, plus un shell d'interface : registre de points, arbitrage des commandes, journal d'événements, trace de décision, gestion des changements, système visuel | Nul au départ : lecture seule et observation |
| 1. Temps réel et historique clair | Badges de qualité de donnée (mesurée, estimée, périmée), synoptique ISA-101 à 4 niveaux, chronologie de décision par appareil | Nul : nouvelles vues |
| 2. Prévision solaire et consommation | Prévision PV par MPPT à partir de l'irradiance inclinée d'Open-Meteo, recalée chaque jour sur l'historique redb et le capteur PRALRAN ; profil de charge appris | Nul : publication seule |
| 3. Optimisation de la batterie | Planificateur 48 h au pas de 15 min, en **mode ombre** d'abord : il publie un plan sans rien commander | Nul en mode ombre |
| 4. Tarif (hors réseau) | Valeur de référence de 0,40 €/kWh pour chiffrer les gains, le PV écrêté et les pertes | — |
| 5. Charges flexibles | Le plan devient une **entrée** des automatismes existants (contrat `…/decision/<appareil>`) ; `energy-manager` reste le pilote, gardes de sûreté comprises | Faible : un appareil à la fois, avec retour |
| 6. Alertes et export | Gestion d'alarmes façon ISA-18.2 (acquitter, mettre en sommeil, anti-avalanche) ; export CSV/JSON et archive nocturne | Faible |
| Règles écrites avec une IA | Serveur MCP `santuario-mcp`, lecture seule puis brouillons, plus un assistant intégré à l'interface. **L'IA ne crée que des brouillons en observation** ; seul l'utilisateur les active, après avoir vu une simulation sur données rejouées | Nul : aucune activation par l'IA |

**Principe directeur.** Le plus solide n'est pas de remplacer les moteurs, mais de rendre le
système **lisible** : qui commande quoi, pourquoi, avec quelles données, et ce qui a changé.
Le correctif de consigne Shorai du 23/12 l'a montré : il a fallu croiser trois sources
(statut d'`energy-manager`, journal home-rules, sujet `uart` du firmware) pour découvrir que
l'unité acceptait bien la consigne et que c'était la relecture qui était fausse. Une vue
« trace de décision » l'aurait montré en une minute.

---

## 2. État actuel et points de douleur

### 2.1 Ce qui existe (vérifié dans le code le 23/12/2026)

| Brique | Où | Rôle | Éditeur et vue |
|---|---|---|---|
| Règles critiques | `crates/energy-manager` (Rust, 117 tests) | DVCC, inverseur de source, DEYE, courant de charge, ATS ; pilote du chauffe-eau LG et des Shorai (relecture, renvois, gardes de sûreté) | `config.toml`, page `/dashboard/toshiba` |
| Automatismes | `contrib/home-rules` (axum :8092, SQLite) | Graphes JDM (zen-engine) et programmes Logic-Mesh (blocs `Entree`, `Action`, délais, `Decision`, `DecisionTable`, `Plan`, `Notification`, curseurs, cases, jauges, voyants et graphes), catalogue d'objets Matter, BLE et MQTT, garde-fous, observation, simulateur, versions, journal avec trace | React + antd + `@gorules/jdm-editor` ; éditeur Logic-Mesh en Svelte 5 + `@xyflow/svelte` ; pages Automatismes, Appareils, Éditeur, Journal, Lieux |
| Alertes | `crates/daly-bms-server/src/bridges/alert*.rs` | Règles TOML, AlertEngine v2 PromQL (en observation), routage, Telegram, rapport du soir à 23:55 | `/dashboard/alerts` : éditeur de nœuds React + ReactFlow 11 (fichiers fournis dans le dépôt), versions SQLite |
| Historique | `crates/metrics-store` (redb) | Séries temporelles, API PromQL `/api/v1/query` et `query_range` | Grafana (`contrib/grafana`) et graphiques ECharts |
| Interface principale | `daly-bms-server` (:8080, Askama + ECharts 5.5) | Pages `/dashboard/*`, dont la visualisation des flux (fiche détail, zoom) | — |
| Météo | `energy-manager/src/http_clients/open_meteo.rs` | Météo **du moment** seulement (température, humidité, pression, vent) | — |
| Irradiance | `daly-bms-server/src/irradiance` | Capteur PRALRAN RS485 (mesure locale) | — |

### 2.2 Points de douleur

1. **Trois moteurs, trois éditeurs, deux origines web** (:8080 et :8092), trois journaux
   (`energy-manager` sur MQTT et journald, home-rules en SQLite, alertes en SQLite). Chaque
   brique est saine, mais l'utilisateur n'a pas de vue d'ensemble.
2. **Pas de réponse directe à « pourquoi cet appareil fait-il cela ? »** : la chaîne
   entrées → règle → décision → commande → relecture est répartie entre plusieurs services.
3. **Aucune anticipation** : les règles réagissent aux seuils du moment (irradiance 200 W/m²,
   SOC 92 % ou 95 %, régulation 16-18 °C). Aucune prévision solaire ni de consommation n'est
   utilisée.
4. **Qualité des données peu visible** : une valeur figée (exemple : Thingy figé 21,7 h le
   14/12, consigne Shorai figée jusqu'au 23/12) ressemble à une valeur valide.
5. **Changements dispersés** : versions des automatismes (SQLite home-rules), versions des
   alertes (SQLite du serveur), `config.toml` d'`energy-manager`, builds firmware. Il n'existe
   ni journal commun ni repère « changement » sur les graphiques.
6. **Les alertes n'ont pas de cycle de vie standard**. L'existence d'un acquittement ou d'une
   mise en sommeil par alerte est à vérifier (§ 9).

---

## 3. Ce que font les meilleurs

### 3.1 Sources demandées (lues le 23/12/2026)

| Source | À reprendre | À laisser |
|---|---|---|
| AION-EMS « Zeus » (showupch) | Scènes de flux d'énergie orientées et animées ; mise en page kiosque ; étiquette de qualité sur chaque valeur (« mesurée », « estimée », « vérifiée ») ; donnée absente affichée **comme absente** ; prévision PV qui se recale seule avec suivi MAE/RMSE ; tarif fixe plus abonnement ; « copilote » | Dépendance à HA |
| Smart Storage EMS (HA, EMHASS) | Optimisation MPC/MILP sur 48 h, cycle de 30 min ; **mode observateur** (simulation à blanc) ; écritures dédupliquées avec bande morte ; actions abstraites (`self_consumption`, `hold_standby`, `force_charge`, …) ; frise SOC 48 h avec réticule ; fichier d'invite pour configurer avec une IA | Tarifs dynamiques et export réseau |
| Sourceful FTW | Planificateur 2 jours calculé à rebours (programmation dynamique), pas de 15 min ; replanification toutes les 15 min ou sur écart ; **boucle de sûreté rapide séparée du plan** ; banc de rejeu et mode ombre ; évaluation honnête | — |
| PredBat | Tableau du plan par demi-heure avec états lisibles (Demand, Charge, Freeze, Hold…) ; réserve dure distincte de la réserve souhaitée, qui n'est qu'une pénalité ; mode « watch only » ; gain affiché par rapport à l'autoconsommation simple | Export et tarifs |

### 3.2 Références industrielles et domotiques

- **ISA-101 (IHM haute performance)** : fond neutre, couleur réservée aux états anormaux,
  hiérarchie en 4 niveaux (vue d'ensemble → zone → équipement → diagnostic), tendances
  plutôt que chiffres isolés.
- **ISA-18.2 / IEC 62682 (gestion des alarmes)** : chaque alarme a une cause, une
  conséquence et une action attendue. États : active non acquittée, acquittée, revenue non
  acquittée, en sommeil, supprimée. Indicateurs : alarmes par jour, alarmes permanentes,
  alarmes qui battent.
- **Priorités d'écriture BACnet (tableau de 16 niveaux)** : plusieurs écrivains proposent
  une valeur pour un même point, la priorité la plus haute l'emporte, et on voit qui tient
  le point. C'est la généralisation naturelle du contrat `…/decision/<appareil>` et de
  l'interrupteur par appareil d'`energy-manager`.
- **Project Haystack (étiquettes sémantiques)** : Logic-Mesh en vient déjà. Les étiquettes
  (`elec`, `power`, `sensor`, `temp`, `battery`, `zone`…) permettent de trouver « toutes les
  puissances de la cuisine » sans liste en dur. Elles sont aussi ce qui permet à une IA de
  comprendre l'installation.
- **Sparkplug B (MQTT)** : messages de naissance et de mort d'un appareil, d'où un état
  « périmé » fiable. On s'en inspire, sans l'adopter en entier.
- **IEC 61131-3 (blocs fonctionnels)** : les programmes Logic-Mesh en sont proches. Garder
  ce vocabulaire dans l'interface parle aux automaticiens.

---

## 4. Architecture cible

Règle d'or : **les moteurs restent où ils sont**. `energy-manager` garde le critique, home-rules
les automatismes et `daly-bms-server` les alertes et l'historique. Le socle ajoute des
**contrats** et des **services de lecture**. Il ne prend la main sur une commande qu'appareil
par appareil, après une période d'observation.

```
                    ┌────────────────────────── Interface unifiée (shell) ───────────────────────────┐
                    │ Vue d'ensemble · Énergie · Climat · Maison (plan) · Automatismes · Alarmes ·   │
                    │ Plan 48 h · Changements · Assistant                                             │
                    └───────▲───────────────▲────────────────▲───────────────▲───────────────▲───────┘
                            │               │                │               │               │
 ┌──────────────────────────┴─┐ ┌───────────┴──────────┐ ┌───┴──────────┐ ┌──┴──────────┐ ┌──┴─────────────┐
 │ daly-bms-server :8080      │ │ home-rules :8092     │ │ planificateur│ │ journal     │ │ santuario-mcp   │
 │ redb + PromQL, alertes,    │ │ JDM + Logic-Mesh,    │ │ (nouveau)    │ │ d'événements│ │ (nouveau)       │
 │ registre de points (lect.) │ │ décisions, simulateur│ │ prévision +  │ │ (nouveau,   │ │ outils lecture  │
 │                            │ │                      │ │ plan 48 h    │ │ collecteur) │ │ + brouillons    │
 └──────────────▲─────────────┘ └──────────▲───────────┘ └──────▲───────┘ └─────▲───────┘ └───────▲─────────┘
                │ MQTT santuario/#         │ …/decision/<app.>  │ …/plan/#      │ …/events/#     │ API locales
 ┌──────────────┴──────────────────────────┴────────────────────┴───────────────┴────────────────┴────────┐
 │ energy-manager (critique, inchangé) : DVCC, inverseur, DEYE, ATS ; pilote LG et Shorai, gardes de       │
 │ sûreté, arbitrage final par appareil                                                                    │
 └─────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

### 4.1 Les six contrats du socle

1. **Registre de points** (`points.json`, servi par l'API). Un point a un identifiant stable
   (`bms:1.soc`, `mppt:288.power_w`, `matter:21.on`, `toshiba:Shorai-32.target_temp`), un type
   et une unité, un lieu (`lieux.json`), des étiquettes de type Haystack, une source, une
   fraîcheur attendue, un **propriétaire en écriture** et un indicateur `protege` (Frigo 3 =
   `matter:8`, P3 = `matter:25`). On part des catalogues existants (`objets.rs` de home-rules,
   noms de métriques de `daly-bms-server`), d'abord générés automatiquement, en lecture seule.
2. **Qualité de donnée** : chaque valeur porte `mesuree | estimee | prevue | perimee |
   absente`, calculée à partir de la fraîcheur (`freshness.rs` existe déjà côté serveur). Une
   valeur absente n'est jamais remplacée par zéro.
3. **Arbitrage des commandes** : pour chaque point commandable, un tableau de priorités
   publié sur MQTT. Niveaux, du plus fort au plus faible :
   `1 sûreté` (gardes d'`energy-manager`) > `2 manuel` (utilisateur) > `3 délestage` >
   `4 automatisme` (home-rules) > `5 plan` (planificateur) > `6 règles` (règles intégrées
   d'`energy-manager`) > `7 défaut`. Un automatisme passe avant le plan : il exprime une
   intention écrite par l'utilisateur (`docs/contrats-socle.md` § 4).
   Le **point de décision reste `energy-manager`** pour LG et Shorai (il est déjà
   l'arbitre) et l'exécuteur de home-rules pour Matter. Phase 1 : le tableau est seulement
   **calculé et affiché**, à côté du comportement réel.
4. **Événements** : schéma commun inspiré de CloudEvents (`id`, `time`, `source`, `type`,
   `severite`, `point`, `message`, `trace_id`, `version`), publié sur
   `santuario/events/<source>`. Un collecteur unique l'enregistre en SQLite avec une durée
   de rétention et compte les événements dans redb pour Grafana. Les journaux existants
   restent en place ; ils sont **lus**, pas remplacés.
5. **Trace de décision** : `trace_id` relie entrées → règle et version → décision →
   commande → relecture → effet mesuré. home-rules a déjà une trace dans son journal ;
   `energy-manager` et les passerelles ajoutent seulement le `trace_id` à ce qu'ils publient.
6. **Changements** : tout changement (version d'automatisme, règle d'alerte, `config.toml`,
   build firmware, déploiement) devient un événement `type=changement` avec son auteur
   (`utilisateur`, `ia`, `deploiement`), son diff et la référence de retour. Il s'affiche
   comme une annotation sur les graphiques (ECharts et Grafana).

### 4.2 Pourquoi ne pas fusionner les moteurs

- La seule tentative de moteur générique (`.grl`, retirée en 06/2026) donnait des résultats
  faux. Le POC zen-engine dans `energy-manager` a été retiré le 23/06/2026 parce qu'il était
  trop lourd.
- L'étude du 14/12 (`etude-moteur-flux-alertes.md`) recommande trois briques séparées ; rien
  de ce qui a été vu depuis ne la contredit.
- Le socle donne le bénéfice attendu d'une fusion (une seule vue, un seul vocabulaire, une
  seule trace) sans le risque de tout réécrire.

---

## 5. Propositions détaillées

### 5.1 Temps réel et historique clair (point 1)

- **Shell unifié** : une barre de navigation et une feuille de styles communes
  (`design-tokens.css`) servies par les deux origines. Plus tard, `daly-bms-server` relaie
  `/automatismes/*` vers :8092 pour n'avoir qu'une seule adresse. L'accès direct à :8092 reste
  possible, au cas où le serveur principal serait arrêté.
- **Niveaux ISA-101** :
  - L1, vue d'ensemble : SOC, autonomie restante, production prévue contre réalisée,
    alarmes actives, état des automatismes ;
  - L2, zones : Énergie, Climat, Eau chaude, Maison ;
  - L3, équipement : la fiche détail existante de `/dashboard/visualization` ;
  - L4, diagnostic : trames, `uart`, journal.
- **Badges de qualité** sur chaque valeur, et grisé hachuré pour une donnée périmée.
- **Synoptique des flux** : garder la visualisation actuelle et y ajouter les étiquettes
  « mesurée / estimée » de Zeus, les flux prévus en pointillé et le PV écrêté en rouge.
- **Graphiques synchronisés** (`echarts.connect`) : réticule commun SOC, PV, charge, décisions.
- **Mode kiosque** pour une tablette murale : L1 en plein écran, luminosité réduite la nuit.

### 5.2 Prévision solaire et consommation (point 2)

- **PV** : `global_tilted_irradiance` d'Open-Meteo, au pas de 15 min (`minutely_15`) sur
  48 h, avec l'inclinaison et l'azimut **de chaque champ** (6 MPPT ; orientations à fournir
  par l'utilisateur, § 7).
  - Modèle par MPPT : `P = k · GTI · (1 − α·(T_cellule − 25))`, écrêté à la puissance
    maximale ; `k` est recalé chaque nuit par régression robuste sur les 14 derniers jours
    de redb.
  - Le capteur PRALRAN sépare l'erreur de la météo prévue de l'erreur du modèle.
  - Suivi publié : MAE et biais par jour et par MPPT.
- **Consommation** :
  - talon appris : médiane par jour de semaine et par quart d'heure sur 4 semaines de redb,
    **hors charges pilotées** ;
  - charges pilotées modélisées à part : chauffe-eau LG par énergie de chauffe,
    Shorai par degré-heure extérieur avec les mesures du tableau
    `toshiba-mise-en-service-shorai.md` § 8 ;
  - charges planifiées connues (lave-linge, programmes).
- **Publication** : `santuario/plan/prevision` (MQTT, retenu) et séries redb `prevision_*`,
  affichées en bande P10/P50/P90 contre le réalisé.
- **Emplacement** : un nouveau service `planificateur` (crate du workspace). Ni
  `energy-manager`, qui doit rester petit et critique, ni `daly-bms-server`, qui est maître
  RS485 et compilé en `panic = "abort"`.

### 5.3 Optimisation de la batterie (point 3)

- **Méthode** : programmation dynamique à rebours sur 48 h au pas de 15 min (192 pas), état
  = SOC discrétisé à 0,5 % × état des charges différables (chauffe-eau fait ou non, cycle de
  lavage lancé ou non). Pas de solveur externe, résultat déterministe et explicable. Une
  formulation LP ou MILP (crate `good_lp`, back-end pur Rust) reste une option si le modèle
  grossit (§ 9).
- **Contraintes dures** : SOC ≥ réserve de sûreté, puissance maximale des onduleurs
  (MultiPlus AC-1, Inverter RS AC-2), budget Shorai de 900 W, durées minimales de marche.
- **Pénalités douces** : SOC du soir sous la cible, PV écrêté, énergie passée par la
  batterie (usure, plus pertes aller-retour).
- **Cycle** : replanification toutes les 15 min, ou dès que l'écart entre prévu et réalisé
  dépasse un seuil.
- **Sortie** : un **plan** lisible au format PredBat (tableau par quart d'heure, états
  `Solaire`, `Batterie`, `Réserve`, `Chauffe-eau`, `Climat`, `Écrêtage évité`) et une frise SOC.
- **Mode ombre d'abord** : le plan est publié et comparé à ce que les règles ont réellement
  fait. Le gain contrefactuel est calculé chaque nuit sur données rejouées. Rien n'est
  commandé.
- **Sûreté inchangée** : la boucle rapide reste dans `energy-manager` (coupure sur décharge,
  verrou de 1 800 s, DVCC). Le plan n'est qu'une **proposition** de niveau 5 (`plan`) dans l'arbitrage.

### 5.4 Valeur du kWh hors réseau (point 4)

L'installation est 100 % hors réseau : il n'y a pas de tarif. L'utilisateur propose une
**valeur de référence de 0,40 €/kWh**, abonnement compris. Usage proposé :

- **Chiffrer les gains** : kWh de charges flexibles servis par du PV qui serait sinon
  écrêté, × 0,40 €. Le gain est affiché chaque jour et par mois par rapport à une
  référence : les règles actuelles, rejouées.
- **Chiffrer les pertes** : PV écrêté × 0,40 € ; pertes aller-retour de la batterie
  × 0,40 €.
- **Usure de la batterie** : un coût par kWh traversant, paramètre à fixer avec
  l'utilisateur (prix des packs divisé par le nombre de cycles × capacité utile).
- **Équivalent réseau** : consommation × 0,40 €, pour l'affichage (« l'installation a fourni
  l'équivalent de X € aujourd'hui »).

### 5.5 Charges flexibles (point 5)

- **Ordre de bascule**, un appareil à la fois avec un essai de retour chaque fois :
  chauffe-eau LG (fenêtre de chauffe sur le pic PV prévu), lave-linge (heure de départ
  conseillée, puis commandée si une prise Matter le permet), Shorai (préchauffage avant la
  fin du soleil, dans le budget de 900 W), prises Matter non protégées.
- **Mécanisme** : le planificateur publie `santuario/plan/<appareil>` (créneaux et
  consignes). Un bloc Logic-Mesh `Plan` (nouveau, symétrique de `Entree`) le lit. Les
  automatismes existants l'utilisent comme entrée. La décision part par le contrat actuel
  `…/decision/<appareil>`, et `energy-manager` l'applique selon son interrupteur et ses
  gardes. **Aucun nouveau chemin de commande.**
- **Retour automatique** : plan absent ou trop vieux → l'automatisme revient à ses seuils
  actuels.

### 5.6 Alertes et export (point 6)

- **Cycle de vie ISA-18.2** dans l'AlertEngine (en Rust, dans `daly-bms-server`, comme
  recommandé le 14/12). Il a déjà un acquittement par événement (`alert_events.acknowledged`)
  et des silences de routage ; le contrat place ces états dans le cycle de la norme
  (`docs/contrats-socle.md` § 5.2). À ajouter : mettre en sommeil pour une durée donnée avec un motif,
  supprimer pendant une maintenance, regrouper (anti-avalanche : une cause racine masque ses
  conséquences, par exemple « Pi5 sans MQTT » masque toutes les alertes de fraîcheur).
- **Fiche d'alarme rationalisée** : cause, conséquence, action, délai de réponse, lien vers
  la trace et le graphique.
- **Indicateurs** sur la page Alarmes : alarmes par jour, alarmes permanentes, alarmes
  battantes, top 10.
- **Export** :
  - `GET /api/v1/export?query=…&start=…&end=…&step=…&format=csv|json`, une enveloppe de
    `query_range` avec des plafonds de points et de durée ;
  - export des journaux (événements, automatismes, alertes) en CSV ;
  - archive nocturne compressée vers un disque désigné par l'utilisateur. **Jamais** le SSD
    Jetson ni l'ancien NVMe (§ 8).

### 5.7 Assistant IA et serveur MCP

**Objectif** : décrire en français un automatisme, une alerte ou une question (« pourquoi la
chambre était à 12 °C cette nuit ? ») et obtenir un **brouillon vérifié et simulé**, jamais
une modification active.

**A. Serveur MCP `santuario-mcp`** (Rust, SDK officiel `rmcp`, § 9) sur le Pi5.

- **Transports** : stdio (lancé par SSH depuis Claude Code sur le PC) et HTTP « streamable »
  sur le réseau local, avec un jeton porteur. L'API locale est aujourd'hui sans
  authentification ; ce jeton est donc nécessaire.
- **Outils en lecture** :
  - `lister_points` (texte, étiquettes, objet, lieu), `lire_points` (qualité, âge),
    `lister_lieux` ;
  - `historique` (export du registre), `requete_promql` et `lister_metriques`, plafonnés en
    durée et en nombre de valeurs ;
  - `lister_automatismes`, `lire_automatisme` (JDM ou programme, version), `journal`
    (période, extraits de l'entrée et de la sortie) ;
  - `alertes` (en cours d'après l'état des règles, derniers événements), `regles_alertes`,
    `etat_systeme` ;
  - `expliquer_decision(appareil, instant)` (contexte de l'instant et traces, § 4.1) et
    `evenements` (chronologie d'une période), à partir du journal du collecteur ;
  - phases 4-5 : `plan_energie` et `prevision`.
- **Outils de brouillon**, ajoutés seulement après le simulateur sur rejeu :
  - `creer_brouillon_automatisme` (JDM ou Logic-Mesh) et `creer_brouillon_alerte` (PromQL) :
    validation de schéma, vérification que les points existent, refus des points
    `protege`, création **en observation** avec l'auteur `ia` ;
  - `simuler_brouillon` : rejeu des N derniers jours. Il retourne les actions que le
    brouillon aurait déclenchées, les conflits d'arbitrage et le nombre de commandes par
    heure.
- **Aucun outil** d'activation, de déploiement, de commande d'appareil ni d'écriture de
  configuration.
- **Ressources** : contrats du § 4.1, conventions de nommage, exemples d'automatismes
  (`contrib/home-rules/exemples`), schéma JDM.
- **Premier usage, sans coût d'API supplémentaire** : Claude Code sur le PC, avec le serveur
  déclaré dans `.mcp.json`.

**B. Assistant intégré** : un panneau dans les pages Automatismes et Alarmes.

- **Boucle d'outils manuelle** sur l'API Messages, hébergée sur le Pi5. Elle réutilise
  **les mêmes fonctions d'outils** que le serveur MCP (crate commune `santuario-outils`).
  La boucle manuelle est préférable ici : l'approbation humaine se place entre la
  proposition et l'enregistrement, et les données restent locales.
- **Rust** : il n'y a pas de SDK Anthropic officiel en Rust. Appel HTTP brut
  (`reqwest`, `POST /v1/messages`).
- **Modèle** : `claude-opus-5-5` pour rédiger des règles. Réglage `output_config.effort` à
  `high` pour un brouillon, `medium` (sa valeur par défaut) pour une question. La réflexion
  adaptative ne se désactive pas sur ce modèle. `claude-haiku-5-5` convient aux textes
  courts et nombreux (récit du rapport du soir (23:55), résumé d'une alerte). Le relais actuel
  utilise Sonnet 5.5 et Haiku 5.5 : choix à confirmer (§ 7).
- **Appels** :
  - outils clients avec `strict: true` et `tool_choice: auto` (le choix d'outil forcé
    renvoie une erreur 400 sur Opus 5.5) ;
  - brouillon final contraint par `output_config.format` (schéma JSON) ;
  - streaming pour les réponses longues ;
  - mise en cache du préfixe stable (outils, consigne système, registre de points), vérifiée
    par `usage.cache_read_input_tokens` ;
  - lire `stop_reason` avant le contenu ; repli côté serveur sur refus (bêta
    `server-side-fallback-2026-07-01`, `fallbacks: "default"`).
- **Connecteur MCP côté API** (`mcp_servers` et `mcp_toolset`, bêta `mcp-client-2025-11-20`) :
  il exige un serveur MCP joignable depuis l'infrastructure d'Anthropic, donc un Pi exposé
  sur Internet. **Non recommandé** : les outils clients locaux font la même chose sans
  exposition.
- **Variante hébergée** : Managed Agents (bêta ; Anthropic exécute la boucle). Elle reste
  possible, avec des outils clients, mais ajoute une dépendance et la conservation des
  sessions chez Anthropic. Décision au § 7.

**C. Garde-fous** (non négociables) :

1. L'IA ne crée que des **brouillons en observation**. L'activation se fait uniquement dans
   l'interface, par l'utilisateur, après un **diff** et un **résultat de simulation sur
   rejeu**.
2. Validation côté serveur, indépendante du modèle : schéma, points existants, points
   protégés refusés, plafond de commandes par heure, absence de conflit de priorité avec un
   automatisme actif.
3. **Traçabilité** : auteur `ia`, invite et réponse archivées avec la version ; retour en un
   clic.
4. **Injection d'instructions** : les noms d'appareils, les messages MQTT et le contenu des
   journaux sont des **données**. La consigne système le dit, et les outils d'écriture
   n'acceptent que des structures validées, pas du texte libre exécuté.
5. **Budget** : plafond quotidien de jetons (et donc d'euros) dans la configuration ; au-delà,
   l'assistant se met en pause et le dit.
6. **Confidentialité** : seules les données nécessaires partent vers l'API (valeurs et noms de
   points). Ni identifiant `ble:`, ni MAC, ni secret. La clé d'API reste dans la
   configuration du Pi5, **jamais** dans le dépôt (le dépôt est public).

### 5.8 Gestion des changements

- Page **Changements** : chronologie de tous les événements `type=changement` (§ 4.1), avec
  filtres par auteur, appareil et service ; diff lisible (JDM, programme, TOML) ; bouton de
  retour quand la brique le permet (home-rules et alertes ont déjà des versions).
- **Repères sur les graphiques** : une ligne verticale à chaque changement. On voit alors
  tout de suite si une courbe a changé de comportement après une modification.
- **Avant/après automatique** pour une règle activée : comparaison sur 7 jours des
  indicateurs qu'elle vise (commandes, énergie, confort).

### 5.9 Visualisations proposées (de la plus utile à la plus ambitieuse)

1. **Chronologie de décision** par appareil : couloirs Entrées, Règle, Décision, Commande,
   Relecture, Effet. Cliquer sur un instant ouvre la trace.
2. **Plan 48 h** : frise SOC avec bande de prévision, barres de Gantt des charges planifiées
   puis réalisées, ligne « maintenant », PV prévu contre réel.
3. **Synoptique de flux** enrichi (§ 5.1) et **Sankey du jour** (PV vers charges, batterie,
   écrêté).
4. **Plan de la maison** (SVG, à partir de `lieux.json`) : températures, portes BLE,
   lumières, occupation, état des Shorai ; un clic ouvre la fiche L3.
5. **Page Alarmes ISA-18.2** avec indicateurs.
6. **Simulateur « et si »** : déplacer un créneau du chauffe-eau et voir l'effet sur le SOC du
   soir, calculé par le planificateur.
7. **Mode kiosque** pour une tablette.

---

## 6. Plan par phases (sans rien casser)

Chaque phase : livrable, critère de sortie, retour arrière. Rien n'agit sur un appareil
avant la phase 6, et alors un appareil à la fois, avec l'accord de l'utilisateur.

| Phase | Livrable | Critère de sortie | Risque |
|---|---|---|---|
| **0. Contrats** (fait) | `docs/contrats-socle.md` et crate `crates/socle` : types Rust, schémas JSON générés, exemples tirés de faits réels, tests | Exemples conformes, schémas à jour, écarts détectés (`cargo test -p socle`) | Aucun : aucun service ne l'utilise encore |
| **1. Registre et export** (en production) | Registre généré à partir des catalogues existants (lecture seule) ; badges de qualité dans les deux interfaces ; `GET /api/v1/socle/export` | Chaque point affiché a un identifiant, une unité, un lieu et une fraîcheur ; export CSV d'une journée vérifié | Faible : lecture seule |
| **2. MCP en lecture** (en production) | `santuario-mcp` avec les outils en lecture (§ 5.7 A), jeton, utilisable depuis Claude Code | 10 questions types répondues correctement (dont « pourquoi Shorai-32 était arrêtée à 03:00 ? ») | Faible : lecture seule, jeton |
| **3. Journal et trace** (en production, critère au 31/12) | Collecteur d'événements, `trace_id` ajouté à `energy-manager` et home-rules, vue chronologie de décision | Pour Shorai-31, la chaîne complète est visible pour n'importe quelle minute des 7 derniers jours | Faible : champs ajoutés aux messages, consommateurs actuels inchangés |
| **4. Prévision** (en production, critère au 08/01) | Service `planificateur` (prévision seule), MQTT et SQLite, graphique prévu contre réel | 14 jours de prévisions, MAE publiée, biais corrigé par le recalage | Nul : publication seule |
| **5. Plan en ombre** (en production, critère au 08/01) | Planificateur DP 48 h, tableau et frise, gain contrefactuel à 0,40 €/kWh | 14 jours en ombre : réserve jamais violée dans le plan, gains documentés | Nul : aucune commande |
| **6. Plan vers automatismes** (Shorai, chauffe-eau et lave-linge actifs) | Bloc Logic-Mesh `Plan`, automatisme du chauffe-eau LG qui utilise le plan, puis les autres appareils un par un | 7 jours actifs par appareil sans écart inexpliqué ; essai de retour réussi | Moyen : un appareil à la fois, avec retour automatique |
| **7. Interface et alarmes** (en production) | Shell unifié, `design-tokens.css`, niveaux ISA-101, cycle de vie des alarmes, page Changements | Toutes les pages accessibles depuis une seule navigation ; acquittement et mise en sommeil opérationnels | Faible : pages nouvelles, anciennes conservées |
| **8. Brouillons IA** (outils en production ; 6 automatismes et 5 règles d'alerte de l'IA actifs) | Outils de brouillon et de simulation dans MCP, puis assistant intégré (§ 5.7 B) | 5 automatismes et 5 alertes rédigés par l'IA, validés, simulés, activés **par l'utilisateur** | Faible : brouillons seulement |
| **9. Logic-Mesh gère toutes les règles** (objectif de l'utilisateur, 26/12) | Réglages et logique de chaque règle d'energy-manager dans home-rules (tables de décision, curseurs) ; energy-manager exécute les décisions avec ses garde-fous ; onglets de réglage des pages retirés | Par règle : onglet de réglage retiré, configuration publiée par home-rules, 7 jours sans écart inexpliqué, retour automatique essayé | Moyen : une règle à la fois, retour automatique d'energy-manager gardé |

**Phase 9 — étapes.** energy-manager garde l'exécution (commandes, relecture), les garde-fous
de matériel (durée minimale entre deux bascules, verrou et coupure rapide du chauffe-eau) et
le retour automatique à ses règles quand la décision est périmée.

| Étape | Règle | Contenu | État |
|---|---|---|---|
| 9.0 | Capteurs de pièce des Shorai | Pièce de Shorai-31 = Temperature-31 (`matter:31`), de Shorai-32 = Temperature-32 (`matter:30`), lues par home-rules sur la passerelle Matter (`santuario/matter/node/<n>/state#/values/temperature_c`). Capteur suivi au choix pour chaque créneau : pièce seule, unité seule, ou le plus chaud des deux. home-rules republie les deux températures sur `santuario/toshiba_rules/room/Shorai-31` et `…/Shorai-32` (`[[relais]]`) pour energy-manager et daly-bms-server. L'automatisation Home Assistant qui publiait le Thingy:53 (qui part dans l'entrée) est désactivée (26/12) | En service depuis le 26/12 à 07:58 UTC (home-rules `2d6dd0d`, sauvegardes `*.bak-20261226-avant-relais`) |
| 9.1 | Toshiba | Réglages de l'onglet « Règles » de la page Toshiba dans home-rules : table de décision « Toshiba : créneaux » (une ligne par créneau et par unité : début, action, mode, préréglage, puissance, consigne, ventilation, préréglage de relance, seuils bas et haut, capteur) et programme « Toshiba : réglages » (saison, budget, démarrage sous, stabilisation, arrêt minimal après délestage ; mode et priorité de chaque unité). Un bloc de publication, limité aux sujets autorisés par la configuration, publie le document retenu `santuario/toshiba_rules/config` au même schéma qu'aujourd'hui : programmes Shorai, energy-manager (retour, délestage, garde-fous) et collecteur inchangés. Les suspensions des cartes de l'onglet Shorai deviennent une entrée de home-rules (`santuario/toshiba_rules/suspension`, publiée par daly-bms-server). Onglet « Règles » retiré ; `PUT /api/v1/toshiba/rules` et `…/mode` refusés | **En service depuis le 26/12 09:07 UTC** : home-rules 0baa853 (bloc `Publication`, table `toshiba-reglages` à une table de créneaux par unité, programme `toshiba-reglages-programme` **actif**, version 115) et daly-bms-server dd51c34 (onglet retiré, carte « Règles automatiques » en lecture seule dans l'onglet Shorai, `PUT` et `…/mode` refusés en 409). Essai aller-retour de la publication réussi (stabilisation 15 → 16 → 15 min, reçu par energy-manager). Retour : energy-manager refuse un document illisible ou hors bornes et garde le précédent, et publie ses défauts (règles en observation) s'il n'en reçoit aucun 15 s après son démarrage ; daly-bms-server garde le dernier document lisible (code vérifié le 27/12) ; essai le 27/12 à 08:19 UTC (programme des réglages en observation 2 min, puis actif) : document retenu inchangé, rien de republié au retour (document identique), aucune commande aux Shorai ; le document est aussi une entrée des programmes (`reglage` de chaque Shorai, réglages de `toshiba:budget`), donc ne jamais l'effacer pour un essai. Les suspensions restent écrites par daly-bms-server dans la configuration ; le programme les reprend telles quelles (pas de sujet séparé) |
| 9.2 | Délestage du budget Toshiba | Délestage et démarrages échelonnés en programme : table `toshiba-budget` et programme `toshiba-budget-programme` (décision `toshiba:budget` : unité à délester, unité à démarrer), appliqués par energy-manager si `budget_pilote` = `automatismes`, retour automatique à son choix sinon ; stabilisation, arrêt minimal, préparation et délai entre deux commandes gardés, jamais de démarrage au-dessus du budget | **En service depuis le 26/12 10:06 UTC** : energy-manager c9429b3 (installé à 09:55 UTC), table v116, programme actif v122, `budget_pilote = "automatismes"` ; comparaison « identique » en observation ; essais de retour réussis (interrupteur, programme en observation, décision périmée après 180 s) sans aucune commande aux Shorai |
| 9.3 | Chauffe-eau LG | Déjà en programme ; les seuils du retour d'energy-manager suivent ceux du programme : le programme `chauffe-eau-programme` publie ses cinq curseurs (bloc `Publication`, `santuario/em/water_heater/seuils`), energy-manager les applique à sa règle si `water_heater.seuils_pilote` = `automatismes` (document strict, refus sans effet, fichier tant que rien n'est reçu) ; la table compare ses curseurs aux seuils en service d'energy-manager | **En service depuis le 26/12 10:35 UTC** : energy-manager adedfa7, home-rules (configuration : sujet ajouté à `[publication]`), table v123, programme v124 ; essai aller-retour du curseur « TURBO tenu jusqu'à » 92 → 91 → 92 % suivi par energy-manager ; retour automatique essayé le 26/12 : document retenu effacé → seuils du fichier, republié par home-rules en 28 s ; document hors bornes → refusé, seuils en service gardés, republié en 58 s ; aucune commande ; pas d'onglet de réglage à retirer (carte de `/dashboard/monitor` en lecture seule, seuils en service) |
| 9.4 | Relais DEYE ; courant de charge VE.Bus et ATS | Réglages de la coupure DEYE en programme : le programme `deye-reglages-programme` publie ses curseurs (fréquence de coupure, coupure immédiate, délais avant coupure et avant remise, coupure batterie pleine ; bloc `Publication`, `santuario/em/deye/reglages`), energy-manager les applique à sa décision à la seconde si `deye.reglages_pilote` = `automatismes` (document strict dans ses bornes, refus sans effet, fichier tant que rien n'est reçu) ; décision, minuteries, gardes de fraîcheur, commande du Shelly et filet des DEYE à 51,5 Hz restent dans energy-manager ; la table compare les curseurs aux réglages en service publiés par energy-manager (`santuario/em/deye/regle`). Courant de charge VE.Bus : reste dans energy-manager (une panne du Pi5 ou de home-rules n'arrête jamais la charge). ATS : aucune règle à migrer | **En service depuis le 26/12 11:23 UTC** : energy-manager 9103e20, home-rules (configuration : objets `deye:relais` et `victron:inverter-rs`, sujet ajouté à `[publication]`), table v125, programme v127 ; essai aller-retour du curseur « Délai avant remise en marche » 45 → 50 → 45 s suivi par energy-manager, relais inchangé ; retour automatique essayé le 26/12 : document retenu effacé → réglages du fichier, republié par home-rules en 16 s ; document hors bornes → refusé, réglages en service gardés, republié en 58 s ; relais inchangé ; pas d'onglet de réglage à retirer (carte « Gestion Relais DEYE » en lecture seule) |

**État de la phase 1.** En production depuis le 24/12 (832d143 ; home-rules installé à 07:06 UTC,
daly-bms-server à 07:16 UTC) : registre de 56 objets (401 points conformes au contrat, dont 121
avec une série d'historique et 39 commandables), valeurs qualifiées, export CSV ou JSON de
l'historique de daly-bms-server (journée exportée, valeurs identiques à une lecture directe),
onglet « Registre des points » et badges de qualité dans la fiche d'un appareil
(`docs/contrats-socle.md` § 2.2). Les points de daly-bms-server et d'energy-manager (3 BMS,
3 ET112, 8 prises Tasmota, ATS, bilan énergie) sont déclarés en `[[objets_mqtt]]`, leurs séries
déduites des pointeurs JSON, leur âge lu chez daly-bms-server (`source_last_update_age_seconds`,
car il republie chaque seconde son dernier relevé). Ses pages donnent la fraîcheur des
sources au pied du menu et un badge mesurée / périmée sur l'ATS (§ 3 des contrats). Le Shelly Pro 2PM ne publie sur le broker du Cerbo GX
(relayé vers le Pi) qu'au changement : daly-bms-server republie son dernier relevé toutes les
30 s sous `santuario/shelly/1/…`, décrit par l'objet `shelly:1` (canaux 1 et 2). Sans lieu
(choix non nécessaire pour le moment, utilisateur, 27/12) : 8 appareils (3 capteurs BLE,
Matter 20, 22, 23, 24, 26), les 16 objets de daly-bms-server et `shelly:1`, à régler dans la
fiche de l'appareil le moment venu ; les grandeurs sans dimension
(comptes, états 0/1) n'ont pas d'unité.

L'historique de daly-bms-server commence le 22/12 vers 08:50 (base sur l'eMMC depuis
l'incident NVMe, rétention 7 jours) : la première journée complète exportable est le 23/12.

**État de la phase 2.** En production depuis le 24/12 : `contrib/santuario-mcp` (SDK `rmcp`
3.17.0, README), service `santuario-mcp` sur le Pi5 (HTTP « streamable » sur :8094, jeton
porteur dans `/etc/santuario-mcp/jeton`, en-tête `Host` limité, unité systemd durcie,
utilisateur dédié), déclaré dans Claude Code (`C:\ncs\v3.4.0\.mcp.json`, jeton lu dans la
variable d'environnement Windows `SANTUARIO_MCP_JETON`). 14 outils en lecture (§ 5.7 A),
aussi en stdio par SSH ; identifiants matériels masqués (vérifié sur les sorties complètes
de chaque outil). Les 10 questions types reçoivent une réponse juste, données de la
production : SOC des batteries ; production solaire contre consommation ; production d'une
journée ; pourquoi Shorai-32 était arrêtée à 03:00 (le 20/12 : règle d'energy-manager en mode
manuel, « la règle ne fait rien », pendant que la règle d'hiver l'aurait relancée à 13,3 °C) ;
automatismes actifs ; rôle de `bouilloire-arret` ; alertes en cours ; données périmées ;
températures d'une nuit à l'étage 3 ; chauffe-eau du jour. Le journal de home-rules filtre par
période (`debut`, `fin`) ; face à une version qui l'ignorerait, l'outil filtre lui-même les
1000 dernières évaluations.

**État de la phase 3.** En production depuis le 24/12 (f3809f3 ; collecteur installé à
11:45 UTC, daly-bms-server et energy-manager à 11:46 UTC, home-rules et santuario-mcp à
11:52 UTC) :

- service `santuario-collecteur` (`contrib/collecteur`, README) : abonné au broker du Pi5
  (client `santuario-collecteur`), SQLite `/var/lib/santuario-collecteur/evenements.sqlite`,
  rétention 30 jours, API en lecture sur 127.0.0.1:8095 (`/api/v1/socle/evenements`,
  `/api/v1/socle/traces?appareil=…&instant=…`, `/api/v1/socle/collecteur`), relayée par
  home-rules sur :8092 ;
- événements natifs (`santuario/socle/evenements/<service>`, `docs/contrats-socle.md` § 5.1) :
  daly-bms-server pour chaque changement des règles Toshiba fait depuis la page ou l'API,
  avec son origine (page ou API, adresse du client, navigateur), et pour chaque commande de
  la page ; energy-manager pour chaque commande Toshiba, une décision et la commande qui
  partagent la même trace ;
- adaptateurs des sujets existants, sans toucher à leurs producteurs : commande sans
  événement natif (« émetteur non signalé »), relecture rattachée par le collecteur
  (conforme ou non), diff de la configuration des règles fusionné avec le changement natif,
  journal et état des règles d'energy-manager, décisions de home-rules, disponibilité des
  Shorai ;
- fiche d'un appareil (page Appareils de home-rules) : chronologie d'une journée, et
  « Pourquoi, à un instant donné ? » (état de la règle, dernières décision, commande,
  relecture et changement, traces de la fenêtre et leurs anomalies) ;
- outils MCP `expliquer_decision(appareil, instant)` et `evenements` ; les adresses du réseau
  local sont masquées avant d'être envoyées au modèle.

Le journal commence le 24/12 à 11:45 UTC : le critère de sortie (chaîne complète pour
Shorai-31, n'importe quelle minute des 7 derniers jours) se vérifie à partir du 31/12 ; avant
le 24/12, l'explication repose sur l'historique et le journal de home-rules (phase 2).

Trace commune depuis le 26/12 14:19 UTC (1da0c8e ; collecteur à 14:07 UTC, energy-manager à
14:13 UTC, home-rules à 14:19 UTC) : chaque décision de home-rules porte un `trace_id`
(`hr-<ts>-<n>`, nouveau quand la valeur change) ; le collecteur la range dans cette trace ;
energy-manager reprend l'identifiant pour la décision et la commande Toshiba qui l'appliquent
(10 min au plus après sa première réception). Décision de home-rules, décision
d'energy-manager, commande et relecture forment une seule chaîne. Les alarmes de
daly-bms-server sont collectées comme événements natifs. La chronologie d'un appareil (fiche de
l'appareil, page Appareils) affiche au-dessus des événements les courbes du jour (séries de
l'export du socle au pas de 60 s, une carte par unité, traits verticaux aux commandes,
décisions et réglages ; un clic sur une courbe explique cet instant), en service depuis le
26/12 14:48 UTC (5a1f3f8).

**État des phases 4 et 5.** En production depuis le 24/12 (4f2bbb3 ; planificateur installé à
12:55 UTC, home-rules à 12:57 UTC, santuario-mcp à 12:58 UTC) :

- service `santuario-planificateur` (`contrib/planificateur`, README ; crate hors de l'espace
  de travail) :
  - binaire `/usr/local/bin/santuario-planificateur` = 1305073, masque d'horizon, chauffe
    d'un seul tenant, chauffe placée selon les seuils de la règle du chauffe-eau et comptes
    rendus d'ombre jugés avec les seuils datés (empreinte `e4fad5f98d2d8421…`, installé le
    27/12 à 15:57 UTC ; seuils datés depuis cette heure ; retour :
    `/usr/local/bin/santuario-planificateur.bak-20261227-avant-seuils-dates`, = 3c606ca) ;
  - utilisateur dédié, unité systemd durcie ;
  - SQLite `/var/lib/santuario-planificateur/planificateur.sqlite`, rétention 90 jours ;
  - API en lecture sur 127.0.0.1:8096, relayée par home-rules sous `/api/v1/plan/{nom}` ;
  - configuration `/etc/santuario-planificateur/config.toml` en 640 : la position du lieu
    y est reportée depuis `[energy_manager.open_meteo]` et n'est jamais dans le dépôt ;
- sources :
  - séries de daly-bms-server au quart d'heure (5 MPPT, consommation AC-1 + AC-2 + DEYE,
    chauffe-eau `tasmota id=6`, Shorai `tasmota id=1`, SOC du SmartShunt) ;
  - Open-Meteo `minutely_15` (rayonnement global, direct et diffus, température, vent) ;
  - la MPPT 289 (150/35 sans panneaux) et le PV du DEYE (rien de raccordé) sont exclus de
    la production ;
- champs PV aux orientations relevées sur place, azimut = boussole − 180° ; panneaux
  donnés par l'utilisateur (25/12) ; sortie maximale du chargeur = courant maximal réglé
  (inverter-rs-reglages.md) × tension de la batterie, soit environ 54 V :
  - 273 (250/100) : 18°, boussole 106°, soit −74° ; 9 × JA Solar JAM66D45-620/LB,
    5 580 Wc ; 95 A, soit environ 5,1 kW : écrêtage possible par beau temps ;
  - 288 (150/70) : 33° plein sud ; 6 × JA Solar JAM66D45-620/LB, 3 720 Wc ; 70 A, soit
    environ 3,8 kW ;
  - 290 à 292 (150/35) : 10° plein sud ; 3 × LONGi LR7-54HVH-490M chacun, 1 470 Wc ;
    35 A, soit environ 1,9 kW ;
  - en tout 13 710 Wc ; `puissance_max_w` = 5 130 W (273), 3 780 W (288), 1 890 W
    (150/35) depuis le 25/12 15:46 UTC (retour :
    `/etc/santuario-planificateur/config.toml.bak-20261225-avant-ecretage` puis redémarrage) :
    prévision plafonnée et points écrêtés écartés du recalage ;
  - coefficient `k` recalé (W par W/m²) rapporté à la puissance crête (k × 1000 / Wc), le
    25/12 15:46 UTC sur 98 à 106 quarts d'heure : 0,88 (273), 0,73 (288), 0,68 (150/35) ;
- publication retenue `santuario/plan/prevision` et `santuario/plan/energie`, plan en
  **ombre** : aucune commande ;
- page **Énergie** de home-rules (ECharts 5.5.0) : prévision contre réel et prévision de la
  veille, qualité, modèles ; plan 48 h et frise ; ombre et gains ;
- outils MCP `prevision` et `plan_energie` (16 outils).

Premières mesures (24/12, sur 2,5 jours d'historique) :
- **Erreur au quart d'heure.** Le PV des 150/35 suit le capteur PRALRAN du site à 7 %
  près, sans décalage : la chaîne de mesure est alignée. Le rayonnement d'Open-Meteo
  s'écarte de ce capteur de 25 % environ. Cet écart fixe le plancher actuel de l'erreur du
  PV au quart d'heure (29 à 50 % selon le champ, avec les orientations réelles).
- **Énergie du jour et biais.** Ce sont les grandeurs utiles au plan. Elles se mesurent à
  partir du 26/12 dans les notes de chaque nuit (prévision de la veille contre réel).
- **Biais du PV : relief.** Les notes du 25 et du 26/12 donnaient un PV prévu la veille trop
  haut de 19 et 22 %, sur les cinq champs. Cause : le soleil d'hiver n'atteint le site
  qu'entre 10:30-11:00 et 15:00-15:30, à cause des montagnes (utilisateur, 27/12 ; mêmes
  fronts sur le capteur PRALRAN et les cinq MPPT, état 252 toute la journée). Sans horizon,
  le modèle surestimait le matin et le soir. Recalé sur ces quarts d'heure, il
  sous-estimait aussi le milieu de journée. Décision (27/12) : un masque d'horizon appris
  par champ, et non un facteur global sur le P50, qui aurait aggravé le milieu de journée.
  Description : `contrib/planificateur/README.md`.
  Rejeu du 27/12 sur les 6 jours d'historique (météo observée, SOC sous 95 %) :

  | | sans masque | avec masque |
  |---|---|---|
  | MAE, chaque jour jugé hors apprentissage : 273 / 288 / 290-292 | 143 / 130 / 26-27 W | 55 / 69 / 14 W |
  | Énergie avant 11 h (réel 17,2 kWh) | 36,5 kWh | 18,8 kWh |
  | Énergie 11-14 h (réel 71,7 kWh) | 59,0 kWh | 67,0 kWh |
  | Énergie après 14 h (réel 9,8 kWh) | 11,0 kWh | 10,7 kWh |

  L'énergie est celle du modèle appris sur tous les jours, comme en service. L'après-midi ne
  s'apprend que sur les jours où la batterie n'est pas pleine (deux jours sur six).
  Horizon appris : caché sous 6 à 18° de l'azimut −55 à −25° le matin, sous 12 à 14° vers
  35-45° le soir. Facteur du diffus : 0,64 à 0,87. Au 08/01 : MAE et biais des 14 notes, et
  rejeu.
- **Météo de la prévision.** Le rayonnement est la moyenne de quatre modèles (best_match, ARPEGE
  Europe, ECMWF IFS, ICON-2I), et les panneaux se recalent sur le rayonnement vu par satellite.
  Mesures du 02/01/2027, prévision de la veille contre réel :

  | Erreur sur l'énergie du jour | best_match seul | moyenne des quatre |
  |---|---|---|
  | Rayonnement contre satellite, 115 jours depuis septembre | 11,8 % | 10,8 % |
  | PV, 11 jours, chaque jour jugé hors apprentissage | 14,2 % | 12,4 % |

  Avec le rayonnement observé, le modèle des panneaux se trompe de 9,2 % (12,5 % quand il se
  recale sur la météo des modèles) : c'est le plancher actuel.
- **Fourchette du PV.** Elle suit le désaccord des modèles : 6 % d'erreur de rayonnement quand ils
  s'accordent, 22 % quand ils divergent. Sur les 11 jours ci-dessus, elle contient le réel 8 fois.
  Objectif sur 30 jours : moins de 12 % d'erreur, et le réel dans la fourchette 8 jours sur 10.
- **Biais de la consommation** (notes du 25 et du 26/12) : prévue trop basse de 23 et 17 %
  (14,3 contre 18,6 kWh ; 17,6 contre 21,1 kWh). À trancher au relevé du 08/01 sur les
  14 notes : sous-estimée de plus de 10 % → corriger son P50 par le rapport médian, en
  gardant la valeur brute dans `veille` (le rapport du lendemain se calculerait sinon sur une
  valeur déjà corrigée).
- **Ressources.** Un cycle complet (reprise, recalage, prévision, plan) prend 73 ms de CPU.
  Le service occupe 11,5 Mo de mémoire.

Critères de sortie :
- **Phase 4.** 14 notes quotidiennes (du 25/12 au 07/01), vérifiables le 08/01.
- **Phase 5.** 14 comptes rendus d'ombre avec le plan publié la veille, réserve jamais
  franchie dans le plan.

Limite connue : le « meilleur plan » d'un compte rendu ne place que des quarts d'heure
entiers à pleine puissance, sur une grille de SOC de 0,5 %. Une journée réelle à chauffe
partielle peut donc coûter jusqu'à 0,1 € de moins que lui, ce qui donne un gain maximal
légèrement négatif.

**État de la phase 7.** En production depuis le 24/12 (87690e1 ; daly-bms-server installé à
13:51 UTC, home-rules à 13:56 UTC) :

- **Navigation et habillage uniques.** Les pages de `daly-bms-server` (:8080), de home-rules (:8092,
  éditeurs et bibliothèque musicale compris) et l'application de la maison (:8100) ont le même menu,
  la même police (Inter), les mêmes couleurs et le même thème. Source unique,
  `crates/socle/interface/`, servie sous `/socle/` par les deux services (`docs/contrats-socle.md` § 1) :
  - `barre.js` et `barre.css` : écrans de la maison à gauche (en bas sous 768 px) ; en haut, les
    pages du groupe en onglets et « Toutes les pages » (22 adresses) ; niveau ISA-101 dans
    l'infobulle de l'onglet affiché (N1 vue d'ensemble, N2 fonction, N3 fiche, N4 diagnostic). Les écrans
    de gauche sont ceux de `contrib/maison/ui/src/routes.ts` : `routes.test.ts` refuse un écart ;
  - pastille de l'entrée Alarmes : alarmes à traiter, rouge s'il y en a une critique ;
  - `theme.js` : clair, sombre ou automatique, choisi une fois pour tous les ports (cookie
    `santuario_theme`) ; une page toujours sombre porte `data-toujours-sombre` (musique) ;
  - `design-tokens.css` : couleurs, formes, police ; `icones.svg` : icônes Lucide (ISC) ;
  - dans un cadre (Énergie › Synoptique), la page n'affiche pas son menu (`data-cadre`).
- **Ce qui garde son dessin.** Synoptique (blocs, liaisons, animations : `viz_*.js`, `visualization.css`,
  `viz_base.css`), télécommande Toshiba, graphes GoRules et Logic-Mesh : seul leur cadre est commun.
- **Écrire une page de :8080.** `base.html` donne les cartes, onglets, boutons et tableaux ; couleurs par
  variables seulement ; `ico('nom')` pour une icône ; `graphique(element)` à la place d'`echarts.init`
  (accepte `'var(--red)'` et `'var(--red)/25'`, suit le thème).
- **Page Changements** (home-rules, `#/changements`) : tous les `changement` du collecteur,
  filtres période, source, domaine, auteur et texte, diff et retour dépliables, lien vers
  l'automatisme ou la fiche de l'appareil. home-rules publie ses propres changements
  (automatismes, lieux ; `docs/contrats-socle.md` § 5.1).
- **Cycle de vie ISA-18.2** (daly-bms-server, `docs/alertes.md` § 14.11) : onglets « En
  cours » (état de chaque alarme, acquittement par alarme, mise en sommeil avec durée et
  motif, réveil, maintenance par étiquettes, masquage par cause racine) et « Indicateurs »
  (par jour, avalanches, permanentes, battantes, top 10, acquittement) ; événements
  `alarme_*` publiés pour le collecteur.

Au déploiement : aucune alarme active ; 18 alarmes revenues sans acquittement (9 critiques),
déclenchées du 05/06 au 16/12, en attente de l'acquittement de l'utilisateur. Sur 30 jours :
94 déclenchements (3,1 par jour, cible 144), aucune avalanche ni alarme battante ; le top 10
est mené par `high_current` des trois BMS (environ 21 % chacun).

Critère de sortie : la navigation est vérifiée ; l'acquittement et la mise en sommeil sont
testés (tests unitaires et API en production) et se confirment au premier usage depuis la
page « En cours ». Le premier changement natif de home-rules et les premiers événements
`alarme_*` se vérifient dans le collecteur à leur première occurrence.

**État de la phase 6.** Chauffe-eau LG actif depuis le 25/12 à 09:01 UTC (f0a3ea9 ;
santuario-planificateur, home-rules et energy-manager installés le 24/12 à 15:46 UTC ; table et
programme enregistrés à 16:30 UTC ; observation jusqu'au 25/12) :

- **Plan par appareil** : le planificateur publie, retenu, `santuario/plan/chauffe-eau`
  (schéma `santuario.plan.appareil/1`, `docs/contrats-socle.md` § 1.1) : créneaux de chauffe
  du plan courant, horizon, heure d'émission, toutes les 15 min.
- **Bloc `Plan`** (home-rules, `docs/TRANSITION-home-rules.md` § 5) : créneau en cours,
  prochain créneau, âge ; plan absent, de plus d'une heure ou hors horizon → `valide` faux.
- **Chauffe-eau** : `chauffe-eau-programme` (actif, version 112) relie le bloc `Plan` à la table
  `chauffe-eau-observation` (version 111, 19 cas de test). Plan valide et hors créneau :
  HEAT_PUMP devient VACATION (« hors créneau du plan ») ; TURBO batterie pleine et les autres
  cas restent ceux des seuils ; sans plan valide, seuils seuls. L'écart compare le mode voulu,
  plafonné par le verrou, à ce que donneraient les règles d'energy-manager, publiées par
  lui sur `santuario/em/water_heater/regle` (clé `regle` de l'objet `lg:chauffe-eau`) : la
  parité des seuils reste mesurée alors qu'energy-manager applique la décision publiée ; la
  note du journal donne la règle d'energy-manager, le mode relu, la décision publiée, la
  source appliquée et le texte du plan (energy-manager 3664345 installé le 26/12 à 06:32 UTC,
  retour `*.bak-20261226-avant-regle-chauffe-eau` ; configuration de home-rules :
  `config.toml.bak-20261226-avant-regle-chauffe-eau`). Décision publiée sur
  `santuario/home-rules/decision/lg:chauffe-eau`.
- **energy-manager** : interrupteur `water_heater.pilote` sur `automatismes` (sauvegarde
  d'avant : `/etc/daly-bms/config.toml.bak-20261225-avant-pilote-chauffe-eau`). Il applique la
  décision d'un automatisme actif de moins de 180 s, avec retour automatique à ses règles
  sinon et ses garde-fous dans tous les cas (`docs/app-energy-manager.md` § 4.4) ; source et
  retour dans `water_heater.rule` de `/api/rules-status` (`pilote`, `source`, `fallback`).
- **Essai de retour** (25/12, cycle de 5 min) : pilote remis à `energy-manager` → ses règles
  au cycle suivant ; de nouveau `automatismes` → décision de home-rules au cycle suivant ;
  programme inactif → retour « décision périmée (298 s > 180 s) » au premier cycle ;
  programme actif → décision de home-rules au cycle suivant. Mode VACATION (« SOC bas ») tout
  au long, aucune commande envoyée au chauffe-eau, aucun service redémarré.
- **À surveiller** : chauffe seulement dans un créneau du plan (hors créneau, HEAT_PUMP
  devient VACATION) ; TURBO batterie pleine inchangé.

Lave-linge actif depuis le 25/12 à 09:49 UTC (0dd8173 ; santuario-planificateur et home-rules
installés le 24/12 à 18:05 UTC, table et programme créés juste après ; observation jusqu'au
25/12) :

- **Conseil seulement** : la prise du lave-linge n'est pas commandée. Pour la commander, il
  faudrait savoir si la machine reprend son programme après une coupure de courant.
- **Plan** : le planificateur publie, retenu, `santuario/plan/lave-linge` (`nature` « depart » :
  les créneaux sont des fenêtres de départ conseillées). Le cycle de la configuration
  (`lave_linge_profil_w`, relevé sur la prise : 6 cycles du 14/11 au 21/12, 0,59 à 0,69 kWh,
  environ 70 min, 2 kW pendant la chauffe de l'eau) est rejoué sur le plan, chauffe-eau
  compris, à chaque départ possible de 8:00 à 19:00 (fin du cycle). La fenêtre part du départ
  le moins cher et garde les départs à moins de 1 centime de plus ; meilleur départ, part
  solaire et écrêtage évité ; une fenêtre par jour local, aussi sur la page Énergie.
- **Programme** `lave-linge-programme` (actif, version 105) : bloc `Plan`, verrou « cycle en cours »
  (plus de 50 W ; moins de 3 W pendant 3 min), table `lave-linge-conseil` (version 60, 7 cas de
  test) : situation journalisée avec le texte du plan (cycle dans ou hors du créneau conseillé,
  départ conseillé, attente, pas de conseil). Nouveau bloc `Notification` : à l'ouverture du
  créneau, machine à l'arrêt, « 🧺 Lave-linge : départ conseillé maintenant (créneau …). »,
  au plus une fois en 12 h ; envoyée sur Telegram (notée au journal). Le front et l'heure du
  dernier message sont gardés au changement d'état et au redémarrage : la bascule n'envoie rien
  si le créneau est déjà ouvert. Une modification du programme le recharge sans état : aucun
  front au chargement, intervalle remis à zéro. Voyant « Départ conseillé maintenant » : créneau
  ouvert et machine à l'arrêt (blocs `Not` et `And`).
- **Essai de retour** (25/12, créneau du jour ouvert, notification du jour déjà notée à 08:30
  en observation) : programme inactif, puis de nouveau actif ; aucune notification, compteur
  `envois` à 0, situation « départ conseillé maintenant » retrouvée, aucun service redémarré.
  Plan coupé ou trop vieux → « pas de conseil » : cas de test de la table (7 sur 7 en
  production), sans arrêter le planificateur.

Shorai actifs depuis le 25/12 (5d7c003 installé le 24/12 à 19:12 UTC ; observation du 24/12
19:50 UTC au 25/12 ; bascule une unité à la fois le 25/12 : Shorai-33 à 08:26, Shorai-31 à
08:32, Shorai-32 à 08:36 UTC) :

- **Plan** : le planificateur publie, retenu, `santuario/plan/shorai` (`nature`
  « prechauffage »). Un préchauffage de 3 h à 250 W de plus (le palier ECO bas mesuré,
  `docs/toshiba-mise-en-service-shorai.md` § 8.1) est rejoué sur le plan à chaque départ
  possible de 10:00 à 17:00 (fin). Le départ retenu est le plus tard de ceux qui sont couverts
  à 90 % au moins par le PV et ne coûtent rien au plan ; un par jour local, aussi sur la page
  Énergie. Sans départ admissible, le message part sans créneau. Un préchauffage commencé est
  gardé tel quel jusqu'à sa fin, même si plus aucun départ n'est admissible aux quarts
  suivants ; il est mémorisé dans la table `etat` (clé `shorai_prechauffage_commence`) et
  tient après un redémarrage du planificateur.
- **Table** `shorai-decision` (version 67, 28 cas de test dont 8 avec le plan) : pendant un
  créneau du plan valide, dans un créneau de marche à consigne plus basse, consigne publiée
  22 °C (curseur du programme), préréglage ECO gardé. C'est le seul levier qui tient dans le
  budget de 900 W : le préréglage standard tire 1 140 à 1 600 W. Hors créneau, sans plan
  valide ou unité à l'arrêt : consigne du créneau. L'écart est mesuré sur ce
  qu'energy-manager applique (consigne du créneau tant que l'unité suit ses règles).
- **Programmes** `shorai-31-programme`, `shorai-32-programme`, `shorai-33-programme`
  (contenu des versions 74, 75, 76), actifs : bloc `Plan` relié à la table ; décisions
  publiées sur `santuario/home-rules/decision/toshiba:Shorai-3x` ; la note du journal donne
  le texte du plan.
- **energy-manager** : `toshiba_ac.pilotes = { Shorai-31 = "automatismes", Shorai-32 =
  "automatismes", Shorai-33 = "automatismes" }`. Chaque unité suit la décision de son
  programme actif si elle a moins de 180 s (action, mode, préréglage, puissance, consigne,
  ventilation), avec retour automatique aux créneaux sinon. Budget de 900 W, délestage,
  relecture et 20 min au moins entre deux bascules de préréglage restent appliqués dans tous
  les cas. Bascule à chaud par `POST /api/v1/em/rules/reload` avec `toshiba_ac`
  (`docs/toshiba-mise-en-service-shorai.md` § 8.2) ; configuration d'avant :
  `/etc/daly-bms/config.toml.bak-20261225-avant-pilote-33`.
- **Essai de retour** (réussi pour chaque unité, sans commande envoyée ni redémarrage) : unité
  remise sur `energy-manager` → statut des règles en 10 s ; de nouveau sur `automatismes` →
  « décision de home-rules » en 5 s ; programme inactif (plus de publication) → retour aux
  créneaux « décision périmée (183 à 189 s > 180 s) » ; programme de nouveau actif →
  décision reprise en 10 s.
- **À surveiller** : pendant un créneau de préchauffage du plan, les deux unités en marche
  reçoivent la consigne de 22 °C. À réglages ECO égaux, deux paliers ont été mesurés (environ
  255 W et environ 490 W, § 8.1) ; le palier haut est apparu après un passage à 21 °C et peut
  persister après le retour à 20 °C ; au-delà de 900 W de moyenne, le budget déleste
  Shorai-31.

Réglages et affichages dans les programmes (ef4116d ; home-rules installé le 25/12 à
06:20 UTC, tables et programmes enregistrés juste après) :

- **Curseurs et cases** : seuils de chaque programme réglables dans l'éditeur, valeurs de
  départ égales à celles en service (chauffe-eau : SOC minimum, irradiance minimale, cuve
  chaude, entrée et maintien du TURBO, suivi du plan ; lave-linge : seuils de début et de fin
  de cycle, durée sous le seuil, intervalle entre deux messages ; Shorai : consigne et suivi
  du préchauffage ; bouilloire : seuil de chauffe, délai avant coupure, attente avant
  rallumage). Un réglage du chauffe-eau différent d'energy-manager est noté au journal.
- **Affichages** : jauges, voyants, valeurs et graphes (24 h gardées en mémoire de
  home-rules, perdues au redémarrage) des mesures et des sorties des tables.
- **Traçabilité** : un changement de curseur est noté au journal du programme et publié comme
  changement (page Changements, `docs/contrats-socle.md`), avec son auteur.
- Les seuils et créneaux des Shorai sont réglés dans `toshiba-reglages-programme` (phase 9.1) :
  les programmes des Shorai les affichent sans les régler.

Suite, sur décision de l'utilisateur après le relevé de l'observation :

- chauffe-eau (actif ; journal de `chauffe-eau-programme` : `decision`, `raison_decision`,
  `ecart`, `plan_texte`) : 7 jours actifs sans écart inexpliqué ;
- lave-linge (actif ; journal de `lave-linge-programme` : `situation`, `plan_texte`) : premier
  message Telegram à l'ouverture du prochain créneau, machine à l'arrêt ; 7 jours actifs ;
- Shorai (actifs ; journal des programmes : `decision`, `raison_decision`, `note` avec le
  texte du plan) : 7 jours actifs sans écart inexpliqué, consommation suivie sur la vue de
  consommation, palier compris ;
- puis prises Matter non protégées, une par une (§ 5.5) : appareils branchés et seuils à
  fixer avec l'utilisateur (P1 `matter:22`, P2 `matter:23`, P4 `matter:24`, d'autres prises à
  venir) : en attente, ces prises n'ont pour le moment rien à mesurer (utilisateur, 26/12 ;
  P1 et P4 n'ont jamais consommé, P2 0,15 kWh depuis sa mise en service ; décisions non
  nécessaires pour le moment, utilisateur, 27/12). Pré-listes de la page Automatismes (fenêtre « Nouveau » : modèle, reprendre un
  automatisme en place, besoin proposé calculé en direct ; TRANSITION-home-rules.md § 6 item 8)
  et de la page Alertes (alertes.md § 14.7).

**État de la phase 8.** Outils de brouillon et de simulation en production depuis le 25/12
(9c42a5d ; home-rules, daly-bms-server et santuario-mcp installés à 11:00 UTC) :
- historique des états des objets Matter et BLE et des appuis dans home-rules
  (`historique.db`, 14 jours ; tenu depuis le 25/12 11:00 UTC) ;
- rejeu d'un graphe (`POST /api/rejeu`, 14 jours au plus, moteur en service, hors de la tâche
  du runtime) : actions et décision des garde-fous, par heure et par jour, objets partagés,
  couverture des données ; bouton « rejouer » de la page Automatismes ;
- rejeu d'un programme Logic-Mesh (même appel, et `simuler_brouillon` de santuario-mcp,
  depuis le 26/12) dans un processus séparé à l'heure virtuelle : changements de chaque décision, publications, actions, tables ; limites
  (valeurs mesurées sans l'effet des décisions, blocs à mémoire vides au départ) dans
  TRANSITION-home-rules.md § 5 ;
- simulation d'une règle d'alerte (`POST /api/v1/alerts/rules/simulate`) avec la machine
  d'état du moteur ; bouton « Simuler » de la page Alertes ;
- brouillons (`POST /api/brouillons`, `POST /api/v1/alerts/rules/drafts`) : toujours en
  observation, demande et explication gardées avec la version ; refus côté serveur (objet
  inconnu ou protégé, cas de test en échec, identifiant d'un automatisme ou d'une règle en
  service, 20 brouillons en attente) ; activation seulement depuis une page (403 sinon) ;
  badge « brouillon IA » dans les deux pages ;
- santuario-mcp : `simuler_brouillon`, `creer_brouillon_automatisme`, `creer_brouillon_alerte`
  (20 brouillons par jour ; aucune activation) ; `lister_besoins` et `lire_modele` (pré-listes
  et modèle d'un besoin, point de départ d'un brouillon), en production depuis le 25/12
  16:28 UTC (902fdc1, 21 outils).

Brouillons rédigés à la demande de l'utilisateur (proposition validée le 25/12), auteur `ia`,
demande de l'utilisateur gardée avec la version. Les six automatismes sont **actifs** depuis le
26/12 17:53 UTC, sur demande de l'utilisateur (origine notée « Claude, sur demande de
l'utilisateur ») ; les cinq règles d'alerte sont sorties de l'observation le 26/12 à 18:14 UTC
(version 8 des règles, sur demande de l'utilisateur) :

| Brouillon | Fonction | Rejeu ou simulation sur 7 jours (25/12) |
|---|---|---|
| `presence-sdb3` | Présence-sdb-3 → Lumière SDB3 : allume sous 50 lx, éteint après 5 min sans présence | 2 évaluations, 0 action (historique des états depuis le 25/12 11:59) |
| `molette-b2-canal1` | molette B2 vert, canal 1 → Éclairage SDB2 (comme `molette-b1-canal1` ; décision de l'utilisateur du 25/12) | 0 évaluation |
| `molette-b3-canal1` | molette B3 rouge, canal 1 → Lumière Viviana (idem) | 0 évaluation |
| `veilleuse-nanoleaf` | Nanoleaf L1 à 30 % au coucher du soleil, éteint à 23:30 | 13 actions envoyées (6 allumages vers 16:53, 7 extinctions), 0 refus |
| `piles-faibles` | Telegram : détecteur de présence sous 15 % ou capteur BLE « pile faible » ; un message par capteur et par jour | 0 message |
| `chambre2-froid-nuit` | Telegram : Temperature-32 sous 12 °C entre 22:00 et 07:00 ; un message en 12 h | 7 contrôles de 22:00, 0 message (pas de température avant le 25/12 11:59) |
| `soc_ecart_packs` | `max(bms_soc) - min(bms_soc)` > 20 pendant 30 min (levée < 15) | 0 (relevé 7 à 16 points) |
| `soc_shunt_bms` | `abs(venus_shunt_soc_percent - on() avg(bms_soc))` > 10 pendant 1 h (levée < 7) | 0 (relevé 0 à 7,4 points) |
| `pv_faible_soleil` | `(solar_total_w / irradiance_wm2) and irradiance_wm2 > 300` < 5 pendant 20 min (levée > 7) | 0 (relevé 8,7 à 12) |
| `chauffe_eau_froid` | `max_over_time(wh_current_temp_c[15m])` < 30 pendant 3 h (levée > 35) | 2 épisodes : 22/12 11:51 → 23/12 15:01, et depuis le 25/12 06:13 |
| `pi5_disque` | `pi5_disk_percent` > 85 pendant 10 min (levée < 80) | 0 (66 % le 25/12) |

Bilan de l'observation (home-rules eb6c67d et daly-bms-server a1c93f8, installés le 25/12 à 20:31 et 20:32 UTC ; retour `*.bak-20261225-avant-bilan`) : chaque brouillon d'automatisme porte un verdict calculé sur
son journal depuis sa création (« prêt à activer », « pas encore déclenché », « à revoir »
avec la raison : erreur, commande refusée, objet indisponible), affiché à côté du badge et
dans la fenêtre d'activation ; `GET /api/bilan` en fait aussi la section « 🤖 Automatismes »
du rapport du soir (23:55) de daly-bms-server (a1c93f8, `alerts.daily_report_home_rules_url`,
alertes.md § 7.4) : automatismes actifs et en observation, décisions publiées et écarts des
programmes prioritaires, commandes par décision, messages, erreurs, verdict des brouillons.
Rapport du soir envoyé à 23:55 heure locale, heures d'été et d'hiver suivies (daly-bms-server
3664345, installé le 26/12 à 06:31 UTC ; retour `*.bak-20261226-avant-soir`).

Saison d'hiver des Shorai : du 01/11 au 30/04, gardée par l'utilisateur le 26/12. Shorai-31
et Shorai-32 chauffent sans arrêt pendant la saison (un seul créneau 00:00 en chauffage ECO).
Préchauffage selon la présence : sans objet pour elles ; leurs chambres ont un capteur de
température Matter (Temperature-31, Temperature-32) mais pas de détecteur de présence.

Notifications des règles PromQL ouvertes depuis le 26/12 (A4, version 7 des règles) : sources
muettes vers Telegram, `pq_*` écartés par la route `doublons_natifs` sans récepteur, brouillons
en observation jamais notifiés (TRANSITION-alertengine-v2.md § 3.4). Reste : assistant intégré (§ 5.7 B, crédit Anthropic).

Ordre conseillé : 0 → 1 → 2 → 3, puis 4-5 et 7 en parallèle, puis 6 et 8. La phase 2 apporte
tôt la valeur de l'IA, sans risque.

---

## 7. Décisions

Le 23/12/2026, l'utilisateur a décidé de ne pas attendre le nouvel ordinateur à base de CM5
et a confié les autres choix à Claude (« au mieux »). Choix retenus, révisables à tout
moment :

1. **Données envoyées à l'API Anthropic** : le minimum utile, filtré côté serveur par une
   liste blanche : noms et valeurs de points, lieux, textes des règles. Jamais d'adresse
   MAC ni de secret ; un identifiant `ble:` est remplacé par le nom choisi de l'appareil.
2. **Modèles et budget** : `claude-opus-5-5` pour rédiger règles et alertes,
   `claude-haiku-5-5` pour les textes courts (récit du rapport du soir (23:55), résumé d'alerte).
   Plafond par défaut de 1 € par jour, réglable ; au-delà, l'assistant se met en pause et le
   dit. Le crédit Anthropic n'est un préalable que pour l'assistant intégré (phase 8) : le
   serveur MCP sert d'abord Claude Code, sans coût d'API.
3. **Boucle de l'assistant** : boucle manuelle sur l'API Messages, hébergée sur le Pi5.
4. **Valeur du kWh** : 0,40 €/kWh. **Usure de la batterie** : 0,03 € par kWh traversant par
   défaut. C'est un ordre de grandeur pour du LiFePO4 (environ 150 à 200 € par kWh de
   capacité, environ 6 000 cycles), à remplacer par le prix réel des packs.
5. **Orientation des champs PV** : relevée sur place par l'utilisateur (§ 6, état des phases
   4 et 5) et saisie dans la configuration. Sans valeur saisie, le service part de 30° plein
   sud, puis l'estime sur l'historique quand elle réduit l'écart de plus de 10 %. Une
   orientation estimée compense aussi les écarts d'Open-Meteo : elle n'est pas une mesure.
6. **Source d'appoint** : aucune n'est supposée. Le planificateur ne modélise que le PV et la
   batterie ; une entrée « source d'appoint » s'ajoutera si l'installation en a une.
7. **Serveur MCP** : réseau local seulement, avec un jeton.
8. **Interface** : d'abord une barre de navigation commune servie par les deux origines.
9. **Ordre des phases** : celui du § 6.
10. **Calendrier** : décision de l'utilisateur, on n'attend pas le nouvel ordinateur. Les
    services nouveaux restent légers et se déplaceront avec le reste.

---

## 8. Règles de travail (reprises des conversations précédentes)

- Réponses en **français**. Annoncer le résultat attendu avant chaque étape.
- Dépôt **public** : aucun secret, aucune MAC, aucun identifiant `ble:` dans le code, la doc
  ou les commits. Ne jamais écrire le jeton Telegram, l'identifiant de portail Venus, le
  `device_id` LG, ni un mot de passe SSH ou Wi-Fi.
- Production sur le Pi5 (`pi5compute@192.168.1.141`, clé `~/.ssh/id_ed25519_pi5`) : ne jamais
  la casser ; relever les PID avant et après chaque intervention ; arrêter seulement les
  programmes qu'on a lancés soi-même (par PID).
- **Accord : un par tâche, pas par étape** (méthode de `~/.claude/CLAUDE.md`, utilisateur,
  27/12). L'accord sur une tâche couvre push, fusion, installation en production et
  déploiement. Accord à redemander : sortie du périmètre, action destructrice ou
  irréversible, OTA ou action physique sur un appareil, résultat qui change le plan. Avant un
  push, vérifier que `git log origin/main..` ne contient que ses propres commits.
- Ne jamais lancer `deploy-pi5.sh --apply-config` ni un second `daly-bms-server`. Déployer
  `daly-bms-server` seulement depuis `main`.
- home-rules ne redémarre jamais `matter-gateway`. Ne jamais utiliser le `client_id`
  `home-rules` pour une instance de test.
- Frigo 3 (`matter:8`) et P3 (`matter:25`) sont protégés.
- Ne jamais changer la branche de `C:\Daly-BMS-Rust`.
- `energy-manager` se compile et se teste **sur le Pi** (`~/emmc-rust/em`, `target-em`,
  scripts `tester-em.sh`, `compiler-em.sh`, `installer-em.sh`) ; il ne compile pas sous
  Windows.
- home-rules sur le PC : `CARGO_TARGET_DIR=C:/t/hr`. Outils USB, série et ESP : PowerShell.
- Ne jamais formater le SSD Jetson ni l'ancien NVMe, et ne jamais y écrire. Disque presque
  plein : aucune copie dérivée de gros journaux.
- Docs d'état : l'état courant seulement, sans récit. Commits terminés par
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. rustfmt n'est pas appliqué.
- Chercher les causes dans le code, pas dans l'environnement.

---

## 9. Points non vérifiés

- Versions et API exactes des crates `rmcp` (SDK MCP officiel en Rust) et `good_lp` (avec un
  back-end pur Rust) : à vérifier sur crates.io au moment de la phase 2 ou 5.
- Limites d'usage gratuit d'Open-Meteo. Le service fait une centaine d'appels par jour. `minutely_15`
  (global, direct, diffus) est validé par un appel réel. La transposition sur le plan de
  chaque champ est calculée par le service, sans `global_tilted_irradiance`.
- Noms des bêtas Anthropic citées (`server-side-fallback-2026-07-01`,
  `mcp-client-2025-11-20`) : relevés le 23/12/2026 dans la référence de l'API, à revérifier
  au moment de coder.
- Léger retard d'Open-Meteo sur le capteur du site, de 0 à 15 min selon l'ajustement :
  à confirmer sur les 14 jours de notes avant toute correction.

---

## 10. Sources

- AION-EMS Zeus : https://github.com/showupch/AION-EMS-Zeus
- Smart Storage EMS (forum HA) :
  https://community.home-assistant.io/t/custom-integration-smart-storage-ems-local-battery-emhass-optimization-goodwe-deye-sunsynk-hoymiles-sofar-foxess-solax-generic/1036108
- Sourceful, EMS open source : https://www.sourceful.energy/blog/how-we-build-an-open-source-energy-management-system-with-data
- PredBat : https://predbat.com
- Open-Meteo, API de prévision : https://open-meteo.com/en/docs
- Model Context Protocol : https://modelcontextprotocol.io
- API Claude (Messages, outils, sorties structurées, cache) : https://platform.claude.com/docs
- Documents internes : `docs/etude-moteur-flux-alertes.md`, `docs/PLAN-decision-et-regulation.md`,
  `docs/TRANSITION-home-rules.md`, `docs/TRANSITION-alertengine-v2.md`,
  `docs/TRANSITION-refonte-visualisation.md`, `docs/toshiba-mise-en-service-shorai.md`.
