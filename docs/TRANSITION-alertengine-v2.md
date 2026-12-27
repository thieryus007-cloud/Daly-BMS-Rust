# Transition — AlertEngine v2 (règles d'alerte PromQL) : reprise du projet

Document de reprise pour une nouvelle session de travail. Il donne l'état en production,
l'étape en cours, la méthode de travail et la suite.

**État** : A4 en service depuis le 26/12/2026 à 07:22:50 UTC (version 7 des règles, décision
de l'utilisateur) : les règles natives notifient comme avant ; parmi les règles PromQL, seules
les 5 règles de sources muettes notifient (Telegram) ; les 9 `pq_*`, doublons des natives, sont
écartés par la route `doublons_natifs` sans récepteur ; les brouillons restent en observation,
jamais notifiés. L'étape A3 a son bilan au § 3.4 ; l'équivalence avec les règles natives reste à
relever au premier déclenchement natif. La page Alertes avec
l'éditeur des règles PromQL est en service depuis le 14/12 à 15:41 UTC (§ 4.1) : une règle
modifiée dans l'éditeur pendant A3 change la comparaison ; l'historique des versions (onglet
Graphe, « Versions ») en garde la date et l'origine.

L'étape 3 de l'éditeur, le routage des notifications (silences, inhibition, groupement, routes,
récepteurs Telegram et MQTT), est en service depuis le 15/12 à 09:13 UTC (`main` @ `d5d7973`,
§ 4.1). Routage enregistré dans la version 7 (§ 1) : retour arrière au § 5.2 bis.
Le lot B se fait avec NeoMind et non plus EdgeLinkd (décision de l'utilisateur du 15/12). L'essai
B1 est en cours : NeoMind 1.5.0 tourne sur le Pi5 depuis le 15/12 à 09:42 UTC, cloisonné, avec
le compte administrateur de l'utilisateur et un connecteur vers Mosquitto limité à
`santuario/alerts/#`, essayé avec un message de test (§ 4.2). Claude Haiku 5.5 (actif) et Sonnet
5.5 y sont configurés par un relais local (`claude-relay`), en attente de crédit sur le compte
Anthropic pour l'essai réel (§ 4.2, « Backend LLM »). Les 3 BMS et les 6 MPPT y sont enregistrés
en lecture seule, par la passerelle `neomind-bridge` (§ 4.2, « Appareils »).

**Pour reprendre** :

1. Lire ce document en entier.
2. Lire l'étude [etude-moteur-flux-alertes.md](./etude-moteur-flux-alertes.md) : § 6
   (architecture retenue), § 6.1 (cible sans Home Assistant), § 8 (étapes).
3. Lire [alertes.md](./alertes.md) § 14 (règles PromQL : fichier, sémantique, API).
4. Relever l'état de production avec les commandes du § 3.1 avant toute action.

---

## 0. Cadre et règles

| Règle | Détail |
|-------|--------|
| Langue | Réponses et documents en français |
| Tests | Uniquement sur le Pi5, dans un clone séparé (§ 5.1), jamais dans le dépôt de production `~/Daly-BMS-Rust` |
| Production | Ne jamais casser les services. Avant et après chaque déploiement : PID et RSS de `daly-bms` et `energy-manager` |
| Déploiement | `sudo bash scripts/deploy-pi5.sh` **sans** `--apply-config` ; `--dry-run` d'abord (§ 5.2) |
| Secrets | Aucun dans le dépôt (public). Jeton Telegram et mots de passe : seulement dans `/etc/daly-bms/config.toml` du Pi5, jamais lus ni recopiés |
| redb | Une seule instance du serveur sur le Pi5 : redb n'accepte qu'un processus, et le serveur est le maître RS485. Ne jamais lancer une seconde instance pour tester |
| Décisions | Fusion sur `main`, push, déploiement en production, passage à `notify = true`, toute installation sur le Pi5 (NeoMind) : accord explicite de l'utilisateur |
| Plateforme edge (lot B) | Décision de l'utilisateur du 15/12/2026 : **NeoMind** ([camthink-ai/NeoMind](https://github.com/camthink-ai/NeoMind)) à partir de B1, **plus d'EdgeLinkd** en processus séparé. Objectifs : retirer Home Assistant à terme, développer vite des solutions edge reliant caméras, capteurs et contrôleurs au Pi5, à Victron et aux autres systèmes, avec interaction LLM (§ 4.2) |
| Hors périmètre | Migration des appareils BLE et Matter/Thread de Home Assistant vers le Pi5 : chantier séparé, à ne pas commencer ici |

Brief d'origine (local, hors dépôt) : `C:\Pi5-projet-global\BRIEF-moteur-flux-alertes.md`.

---

## 1. État en production

| Élément | État |
|---------|------|
| Binaire `daly-bms-server` | Compilé depuis `main` @ `93c88f6`, installé le 26/12/2026 à 12:15 UTC (sauvegarde actuelle : `daly-bms-server.bak-20261227-avant-musique` ; depuis `dd51c34`, seule la carte « Gestion Relais DEYE » de `/dashboard/monitor` change : seuils et délais lus dans les réglages en service). Contient A2a (règles PromQL), les versions des règles en base, l'API d'édition, la page Alertes en deux onglets et le routage des notifications (A2b, étape 3) |
| Page Alertes | En service : `/dashboard/alerts`, onglet « Graphe » (principal : entrée « routage », règles en nœuds, éditeur des règles PromQL et du routage) et onglet « Journal » (`#journal`). `/dashboard/alerts/graph` redirige vers la page (308). Voir § 4.1 |
| Routage | Version 7 : `default_receivers = ["telegram"]` et une route, `doublons_natifs` (filtres `origin="promql"` et `rule=~"pq_.*"`, aucun récepteur). Règles natives et sources muettes → Telegram immédiat ; `pq_*` → rien. Aucune inhibition, aucun silence. Récepteur MQTT disponible (`santuario/alerts/<règle>`), utilisé par aucune route |
| Versions des règles | Version 8 en vigueur (origine `editeur`, 19 règles, `notify = true`, 26/12 à 18:14 UTC, note « Claude, sur demande de l'utilisateur ») : 9 `pq_*`, 5 `source_stale_*`, 5 règles rédigées par l'IA sorties de l'observation à la demande de l'utilisateur (`soc_ecart_packs`, `soc_shunt_bms`, `pv_faible_soleil`, `chauffe_eau_froid`, `pi5_disque`). Version 7 : la même avec ces 5 règles en observation ; version 6 : avec `notify = false` et sans routage. Table `alert_rule_versions` dans `alerts.db` ; le fichier n'est plus relu que par « Relire le fichier » (§ 4.1) |
| Fichier de règles | `/etc/daly-bms/alert-rules.toml` (root, 644) = copie de `contrib/alert-rules.toml` @ `d5d7973`, réinstallée le 15/12 (seuls les commentaires changent : exemple `[routing]` commenté) : 14 règles, `interval_secs = 15`, `notify = false`. Clé `rules_file` absente de `config.toml` → chemin par défaut. Source de la version n°1 |
| Base SQLite des alertes | `/var/lib/daly-bms/alerts.db` : colonnes `origin`, `labels` ajoutées ; table `alert_state` créée ; événements antérieurs conservés (origine `bms`) |
| Retour arrière | Les binaires d'avant AlertEngine v2 et d'avant le routage ne sont plus gardés (on garde les 3 dernières sauvegardes par fichier, TRANSITION-home-rules.md § 3.1). Pour arrêter seulement les règles PromQL : ligne « Désactiver seulement PromQL » ci-dessous |
| NeoMind (essai B1) | Service `neomind` actif, **non activé au démarrage**, compte `neomind`, interface `http://192.168.1.141:9375`, broker embarqué `127.0.0.1:1884`. Détails, cloisonnement et retrait : § 4.2 |
| Désactiver seulement PromQL | `rules_file = ""` dans `[alerts]` de `/etc/daly-bms/config.toml`, puis redémarrer `daly-bms` (docs/alertes.md § 5.4). Supprimer le fichier de règles ne suffit pas : au démarrage, la dernière version en base est chargée |

Vérifications après le démarrage du 15/12 à 09:13:18 UTC.

Seul `daly-bms` a été redémarré, avec `energy-manager` qui le suit (dry-run : `energy-manager`
inchangé). PID 72378 et 72396 ; avant : 7364 et 7379.

Journal :
- « Règles d'alerte PromQL chargées version=1 origin=fichier rules=14 notify=false
  interval_secs=15 routes=0 inhibits=0 » ;
- « Routage des notifications d'alerte démarré » ;
- « Routage des alertes : récepteur MQTT disponible topic=santuario/alerts/<règle> » ;
- « metrics-store ouvert » sans réparation (0 s) ;
- aucun WARN ni ERROR.

Déploiement : `test-api.sh` à 22/22, 23 dashboards dans le dossier Grafana Daly-BMS, 43/43
métriques présentes.

API :
- `/api/v1/alerts/rules` : version n°1, routage par défaut, 14 règles sans erreur,
  évaluation en 4 ms ;
- `/api/v1/alerts/routing` : Telegram et MQTT disponibles, 0 silence ;
- `/api/v1/alerts/silences` et `/dashboard/alerts` : 200 ; `/dashboard/alerts/graph` : 308.

Page contrôlée dans Chrome sans écran, toute écriture bloquée (seul l'aperçu du routage, sans
effet, est passé) :
- vue « routage », nœuds tous visibles, Telegram configuré, MQTT actif, essai par défaut ;
- graphe d'une règle native par changement d'adresse ;
- onglet Journal par `#journal` ;
- aucune erreur de script. Seule erreur de la console : le 404 de `/favicon.ico`, demandé
  d'office par le navigateur et jamais servi, déjà le cas avant.

RSS de `daly-bms-server` : 44 Mo à 39 s, 59 Mo à 12 min (référence : 76 Mo à 12 min, § 3.3 ;
cycle précédent : 64 Mo à 12 min). À 12 min, toujours aucun WARN ni ERROR, évaluation en
4 ms sans erreur.

`daly-bms` redémarre chaque jour (`RuntimeMaxSec=86400`) : les PID changent, l'état des alertes
est relu depuis `alert_state`.

---

## 2. Ce qui est livré (A2a)

| Fonction | Où |
|----------|-----|
| Format du fichier de règles, validation, machine d'états (`step`, `apply`, `restored`) — logique pure, 17 tests | `crates/daly-bms-server/src/bridges/alert_rules.rs` |
| Boucle d'évaluation PromQL sur redb, journal, notifications, série `alerts_firing` (natives et PromQL) | `crates/daly-bms-server/src/bridges/alerts_promql.rs` |
| Chargement et relecture du fichier, état persisté `alert_state` (natives comprises), journal groupé (`persist`, `DbOp`), état des règles pour l'API — 4 tests | `crates/daly-bms-server/src/bridges/alerts.rs` |
| `GET /api/v1/alerts/rules`, `POST /api/v1/alerts/rules/reload`, filtre `origin` sur `list` et `stats` | `crates/daly-bms-server/src/api/alerts.rs`, routes dans `api/mod.rs` |
| `[alerts] rules_file` (défaut `/etc/daly-bms/alert-rules.toml`) ; `--check-config` valide le fichier | `config.rs`, `main.rs` |
| Page Alertes : panneau des règles, filtre d'origine, étiquettes, badge sur les alertes réellement déclenchées, bouton « Relire le fichier de règles » | `templates/alerts.html` |
| Fichier livré : 9 équivalents `pq_*` des règles natives + 5 règles de sources muettes | `contrib/alert-rules.toml` |
| Référence | [alertes.md](./alertes.md) § 14 ; `alerts_firing` dans [metriques-promql-reference.md](./metriques-promql-reference.md) § 17 |

Changements de comportement des règles natives, voulus :

- un déclenchement retenu par le cooldown est journalisé (la notification reste retenue) ;
- l'état déclenché et le cooldown survivent au redémarrage : une alerte déjà notifiée n'est pas
  renvoyée au redémarrage quotidien ; son effacement sera notifié.

Non livré avec A2a (reste de A2, devient A2b, § 4) : silences, inhibition, groupement, routage
MQTT. A2b est livré depuis, avec l'étape 3 de l'éditeur (§ 4.1), et en service depuis le 15/12
(§ 1).

---

## 3. A3 — observation (bilan au § 3.4)

### 3.1 Relever l'état

```bash
ssh -i ~/.ssh/id_ed25519_pi5 pi5compute@192.168.1.141     # depuis le PC Windows
# Services, PID, RSS
for s in daly-bms energy-manager; do p=$(systemctl show -p MainPID --value $s); \
  echo "$s pid=$p rss=$(( $(ps -o rss= -p $p)/1024 )) Mo etime=$(ps -o etime= -p $p)"; done
# État des règles (erreurs, instances en attente ou déclenchées, dernière évaluation)
curl -s localhost:8080/api/v1/alerts/rules | python3 -m json.tool | less
# Événements par origine
curl -s 'localhost:8080/api/v1/alerts/list?origin=bms&limit=500'
curl -s 'localhost:8080/api/v1/alerts/list?origin=promql&limit=500'
curl -s 'localhost:8080/api/v1/alerts/stats?origin=promql'
# Série des alertes déclenchées
curl -s -G localhost:8080/api/v1/query --data-urlencode 'query=alerts_firing'
# Journal du service
journalctl -u daly-bms --since today -o cat | grep -E 'PromQL|Alerte| WARN | ERROR '
```

### 3.2 Critères de fin d'observation

| Critère | Attendu | Écart → action |
|---------|---------|----------------|
| Équivalence | Chaque déclenchement natif (`origin=bms`) a son équivalent `pq_*` (même règle, même `bms_id`) au plus ~45 s plus tard (30 s d'écriture redb + 15 s d'évaluation) | Déclenchement manqué ou en trop : écart de sémantique à corriger avant de remplacer une règle native |
| Écarts attendus, à ne pas compter | `high_current` : la native a une instance par BMS (même courant SmartShunt), `pq_high_current` une seule ; dépassement plus court que 30 s invisible pour PromQL ; valeur journalisée à l'effacement : 0 (native) ou dernière valeur (PromQL) | — |
| Erreurs | Aucune erreur de règle dans `/api/v1/alerts/rules` sur la période | Corriger l'expression ou le moteur PromQL |
| Sources muettes | Chaque déclenchement `source_stale_*` correspond à une vraie interruption, visible dans `source_last_update_age_seconds` | Faux positif : relever le seuil ou la durée |
| Mémoire | RSS de `daly-bms-server` à moins de +10 Mo de la référence au même âge (§ 3.3) | > +30 Mo ou évaluation > 1 s : revoir la fréquence ou le coût des requêtes avant A4 |

Si aucune condition d'alerte ne se présente pendant la période, le critère d'équivalence n'est
pas tranché : le dire à l'utilisateur plutôt que de conclure à l'équivalence.

### 3.3 Référence mémoire

`process_rss_bytes` (RSS de `daly-bms-server`) du cycle précédent, démarré le 13/12 à
12:33 UTC : **76 Mo à 12 min, 91 Mo à 1 h, 111 Mo à 4 h, 116 Mo à 22 h**. Comparer au même
âge du processus, jamais à une valeur prise à un autre âge (la RSS croît pendant les premières
heures). Le cycle courant valait 64 Mo à 12 min.

### 3.4 Bilan de A3 (26/12/2026)

Période : du 14/12 à 10:54 UTC au 26/12, 12 jours. Le journal du service est disponible depuis
le 21/12 et l'historique des métriques depuis le 22/12.

| Critère | Résultat |
|---------|----------|
| Équivalence | **Non tranchée.** Aucune condition native ne s'est présentée : dernier événement natif le 09/12, avant A3. Aucun déclenchement `pq_*` non plus, donc aucun déclenchement en trop |
| Erreurs | Aucune : 19 règles sans erreur dans `/api/v1/alerts/rules`, aucune erreur PromQL au journal depuis le 21/12, évaluation en 3 ms |
| Sources muettes | 2 épisodes, tous deux le 16/12 : `source_stale_energy_manager` pour `open_meteo` et `lg_thinq` ensemble (11:18:42 → 11:43:42 UTC, âge 1 860 s au déclenchement) et `source_stale_venus` pour `venus_temperature` (17:41:52 → 17:43:52 UTC, 270 s). Les séries de ce jour ne sont plus gardées : la correspondance avec une vraie interruption n'est plus vérifiable. Aucun autre déclenchement en 10 jours |
| Mémoire | Sous la référence au même âge : ≈ 85 Mo à 1 h 30, ≈ 100 Mo à 4 h 30 et 102 Mo à 9 h 30 (référence : 91 Mo à 1 h, 111 Mo à 4 h) ; cycle de 28 h du 22 au 23/12 : 114 Mo à la fin (référence : 116 Mo à 22 h) |
| Journal et état des alertes | La règle brouillon `chauffe_eau_froid` (version 6 des règles, en observation) s'est déclenchée le 26/12 à 04:12:57 UTC à 27 °C : événement n° 1875 dans `alert_events` et instance `firing` dans `alert_state`. Le journal s'écrit toujours ; aucun événement entre le 16/12 et le 26/12 parce qu'aucune condition ne s'est présentée |

A4, décidé par l'utilisateur le 26/12 et appliqué le jour même (version 7) : les règles natives
gardent la notification ; la notification des règles PromQL est ouverte pour les 5 règles de
sources muettes, qui n'ont pas d'équivalent natif ; la route `doublons_natifs`, sans récepteur,
écarte les 9 `pq_*`. Avant l'enregistrement : validation sans erreur, TOML identique à la
version 6 sauf `notify` et `[routing]`, testeur de routage (`pq_cell_ovp`, `pq_soc_low` →
`doublons_natifs` ; `source_stale_bms`, `cell_ovp` → Telegram). Seule alerte déclenchée à ce
moment : le brouillon `chauffe_eau_froid`, en observation, donc rien n'est parti. Le critère
d'équivalence reste ouvert et se relève au premier déclenchement natif.

Une règle en observation (brouillon compris) n'est jamais routable, même avec `notify = true` :
ni déclenchement, ni effacement, ni rappel, ni envoi après un silence ; la liste des alertes
déclenchées (`GET /api/v1/alerts/routing`, page Alertes) la marque `routable: false`.

---

## 4. Suite

| Étape | Contenu | Remarques |
|-------|---------|-----------|
| A2b | Silences (table SQLite `alert_silences`, API, page), inhibition, groupement, rappels, routes et récepteurs (Telegram, MQTT `santuario/alerts/<règle>`), pour les alertes natives et PromQL (docs/alertes.md § 14.8 à 14.10) | **En service depuis le 15/12 (09:13 UTC)** avec l'étape 3 de l'éditeur (§ 4.1), `main` @ `d5d7973`, déployé avec l'accord de l'utilisateur. Aucun routage enregistré : Telegram immédiat, comme avant. Enregistrer un routage change le retour arrière (§ 5.2 bis) |
| A4 | `notify = true`, sources muettes vers Telegram, `pq_*` écartés par une route sans récepteur (§ 3.4) | **En service depuis le 26/12 à 07:22:50 UTC** (version 7), décision de l'utilisateur |
| Déploiement du fichier de règles | `deploy-pi5.sh` n'installe pas `alert-rules.toml` (copie manuelle). Le fichier ne sert plus qu'à l'import de la version n°1 (fait le 14/12) et à « Relire le fichier » | Proposition d'installation automatique abandonnée (éditeur en service) |
| B1 | Essai de NeoMind sur le Pi5, en processus séparé, à la place d'EdgeLinkd (décision du 15/12, § 4.2) : LLM local désactivé, broker MQTT hors du port 1883, compte sans `dialout`, flux de test sur `santuario/alerts/#` | **En cours depuis le 15/12** (accord de l'utilisateur) : NeoMind 1.5.0 installé et cloisonné, compte administrateur créé, connecteur `santuario/alerts/#` actif et essayé, 3 BMS et 6 MPPT en lecture seule par la passerelle `neomind-bridge` (§ 4.2). Aucune alerte réelle n'y arrive tant qu'aucune route n'utilise le récepteur `mqtt`. Activation au démarrage du Pi5 : accord à demander |
| B2 | Reprise des automatismes de Home Assistant dans NeoMind, d'abord les non critiques, en vue du retrait de Home Assistant | Après B1 |
| Éditeur en nœuds | Règles d'alerte en graphe dans une page du Pi5 (§ 4.1) | Choisi par l'utilisateur le 14/12 (option 1 : éditeur intégré, pas Node-RED ni Grafana). Il ne porte que les règles d'alerte et leur routage ; les automatismes edge iront dans NeoMind (§ 4.2) |

### 4.1 Éditeur de règles en nœuds

Principe : le graphe est une façon d'éditer les règles, pas un second moteur. Les règles
enregistrées par la page passent par la validation du fichier de règles, puis sont appliquées à
chaud. Une maquette cliquable des trois étapes existe (artefact privé de l'utilisateur sur
claude.ai, hors dépôt).

| Étape | Contenu | État |
|-------|---------|------|
| 1. Lecture seule | `/dashboard/alerts/graph` : liste des règles avec état, règle en nœuds (métrique, opération, seuil, alerte, sorties), propriétés du nœud, valeurs en direct par série, définition. API : condition des règles natives, `for_secs`, `cooldown_secs`, `telegram` (docs/alertes.md § 10 et § 14.6) | En service depuis le 14/12 (14:17 UTC) |
| 2. Édition des règles PromQL | Page Alertes en deux onglets : « Graphe » (principal, éditeur) et « Journal ». Brouillon, validation en direct, versions en base, restauration, relecture du fichier (docs/alertes.md § 10 et § 14.7) | En service depuis le 14/12 (15:41 UTC), `main` @ `40c5dce` |
| 3. Routage | Entrée « routage » de la liste de l'onglet Graphe : nœuds source, silences, inhibition, routes (correspondance, groupement, rappels), récepteurs Telegram et MQTT. Testeur (alerte fictive, chemin surligné, décision), alertes en cours (« Chemin », « Silence 2 h »), silences (création, levée), groupes en attente et dernières décisions. Le routage s'édite dans le même brouillon que les règles et s'enregistre dans la même version (docs/alertes.md § 10, § 14.8 à 14.10) | En service depuis le 15/12 (09:13 UTC), `main` @ `d5d7973`, avec A2b |

Décisions de l'utilisateur pour l'étape 2 (14/12) :

| Sujet | Décision |
|-------|----------|
| Authentification de l'API | Aucune pour l'instant : le site n'est accessible que sur le réseau local, pas depuis Internet |
| Bibliothèques | React 18.3.1 et ReactFlow 11.11.4 embarqués dans le binaire (`/static/vendor/`, empreintes dans `static/vendor/README.md`) |
| Enregistrement des règles modifiées | Choix laissé à Claude : versions dans la base des alertes (table `alert_rule_versions`, 200 dernières). Le service `dalybms` n'écrit pas dans `/etc/daly-bms/` ; la base donne l'historique et la restauration. Le fichier est importé comme version n°1, puis seulement par « Relire le fichier » |
| Page Alertes | Deux onglets : « Graphe » en principal, « Journal » ensuite. `/dashboard/alerts/graph` redirige vers la page |

Changement de comportement à connaître : une fois la version n°1 créée, modifier
`/etc/daly-bms/alert-rules.toml` n'a d'effet qu'après « Relire le fichier », même après un
redémarrage. Le binaire précédent, lui, ne connaît pas les versions et relit le fichier au
démarrage (§ 5.2 bis, retour arrière).

### 4.2 Lot B : NeoMind à la place d'EdgeLinkd

Décision de l'utilisateur du 15/12/2026 : à partir de B1, plus d'EdgeLinkd en processus séparé.
Le lot B se fait avec **NeoMind** ([camthink-ai/NeoMind](https://github.com/camthink-ai/NeoMind)),
pour trois raisons :

- retirer Home Assistant à terme ;
- développer vite des solutions edge reliant caméras, capteurs et contrôleurs au Pi5, à Victron
  et aux autres systèmes ;
- disposer de l'interaction LLM, que NeoMind fournit mieux qu'EdgeLinkd.

L'étude [etude-moteur-flux-alertes.md](./etude-moteur-flux-alertes.md) (§ 6 B, § 8 B1) reste
valable pour le partage des rôles : `daly-bms-server` garde les alertes, le RS485 et redb, et
l'outil de flux tourne à côté, en processus séparé. Seul l'outil change.

Ce que dit le dépôt de NeoMind (lu le 15/12/2026, non essayé sur le Pi5) :

| Sujet | NeoMind |
|-------|---------|
| Langage, licence | Rust, Apache-2.0 ; v1.5.0 publiée le 14/12/2026 |
| Déploiement | Binaire unique avec broker MQTT embarqué (port **1883** par défaut) ; interface web sur 9375 (TLS 9376) |
| Données | Base de séries temporelles propre (redb), distincte de `metrics.redb` du serveur |
| Automatismes | Moteur de règles ; 7 canaux de notification, dont Telegram et Webhook |
| Extensions | Home Assistant, Modbus, BACnet, ONVIF (caméras), OPC UA, LoRaWAN |
| LLM | llama.cpp en local (modèle 1,7 B ≈ 2,4 Go) ou service distant ; `NEOMIND_BUILTIN_LLM=off` désactive le modèle local |

Contraintes de l'essai B1 :

| Contrainte | Raison |
|------------|--------|
| Accord explicite avant toute installation | Règle du § 0 |
| Pas de broker sur 1883 | Mosquitto occupe déjà ce port sur le Pi5. Déplacer le broker embarqué ou, si NeoMind le permet (non vérifié), se brancher sur Mosquitto |
| LLM local désactivé au départ (`NEOMIND_BUILTIN_LLM=off`) | Pi5 à 4 Go, environ 3,4 Go disponibles : un modèle de 2,4 Go ne tient pas à côté de `daly-bms-server` (RSS 55 à 116 Mo), d'`energy-manager`, de Grafana et de Mosquitto. Mesurer la RSS au repos avant d'envisager un modèle local ; sinon, LLM distant |
| Jamais de RS485 | Compte dédié sans `dialout`. `daly-bms-server` reste le seul maître des bus RS485 et le seul à ouvrir `metrics.redb` |
| Pas de second pilote | NeoMind ne commande aucun actionneur déjà piloté par le Pi5 (chauffe-eau, prises Tongou, onduleurs, DVCC) sans transfert explicite de la commande |
| Point d'intégration | MQTT : `santuario/alerts/<règle>` (récepteur `mqtt` du routage, § 4.1 étape 3) et topics existants du Pi5 ; API HTTP du serveur en lecture |

#### Essai B1 : installation du 15/12/2026

NeoMind 1.5.0 tourne sur le Pi5 depuis le 15/12 (09:42 UTC), en essai, avec l'accord de
l'utilisateur (« passe à l'essai NeoMind (B1) »). Le service est démarré mais **non activé au
démarrage** : après un redémarrage du Pi5, il reste arrêté (`sudo systemctl start neomind` pour
le relancer).

| Élément | Où, comment |
|---------|-------------|
| Binaires | `/opt/neomind/neomind`, `/opt/neomind/neomind-extension-runner` (archive officielle `neomind-server-linux-arm64.tar.gz`) et interface `/opt/neomind/web` (`neomind-web.tar.gz`), appartenant à root. Empreintes SHA-256 contrôlées contre `checksums.txt` et contre l'API GitHub. Archives gardées dans `/mnt/nvme/neomind-dl/v1.5.0/` |
| Compte | `neomind` (système, sans shell, seul groupe `neomind` : pas de `dialout`) |
| Données | `/mnt/nvme/neomind` (`data/`, redb de NeoMind) ; `config.toml` (root:neomind 640) = copie de [contrib/neomind/config.toml.example](../contrib/neomind/config.toml.example) (le dépôt ignore les fichiers nommés `config.toml`) |
| Unité | `/etc/systemd/system/neomind.service` = [contrib/neomind/neomind.service](../contrib/neomind/neomind.service), plus `/etc/systemd/system/neomind.service.d/20-logs.conf` = [contrib/neomind/20-logs.conf](../contrib/neomind/20-logs.conf) : `RUST_LOG=info` sauf l'extracteur de métriques et le gestionnaire des backends LLM (`warn`), et au plus 2 000 lignes de journal par 30 s. Sans ce filtre, NeoMind écrit une ligne INFO par métrique et par message MQTT, dans le journal système (sortie d'erreur) et dans `data/logs/` (gardé 7 jours) |
| Écoute | Interface et API sur `0.0.0.0:9375` (réseau local) ; broker MQTT embarqué sur `127.0.0.1:1884` seulement. 1883 reste à Mosquitto seul |
| LLM | Modèle local coupé (`NEOMIND_BUILTIN_LLM=off`) ; aucun backend LLM configuré |

Cloisonnement de l'unité, vérifié depuis l'espace de noms du service :

- `/dev` minimal (`PrivateDevices`) : aucun port série (`/dev/ttySC0`, `/dev/ttyUSB0`, `/dev/ttyAMA0`
  absents) ;
- système en lecture seule (`ProtectSystem=strict`) : écriture refusée dans `/etc`,
  `/opt/neomind` et `/mnt/nvme/daly-bms` ; écriture possible seulement dans `/mnt/nvme/neomind` ;
- NVMe masqué sauf `/mnt/nvme/neomind` (`TemporaryFileSystem` puis `BindPaths`) ;
  `/etc/daly-bms` (jeton Telegram), `/var/lib/daly-bms`, `/etc/mosquitto`, Grafana et `/home`
  illisibles ;
- aucun privilège (`NoNewPrivileges`, aucune capacité) ;
- au plus un cœur (`CPUQuota=100%`), `Nice=10` ;
- `OOMScoreAdjust=1000` : score OOM 1342 pour NeoMind contre 674 pour `daly-bms`, donc NeoMind
  est tué en premier en cas de manque de mémoire.

Trouvé en lisant le code de la v1.5.0 et réglé dans l'unité :

| Comportement par défaut | Réglage |
|-------------------------|---------|
| Broker embarqué toujours démarré, sur `0.0.0.0:1883`, sans authentification | `config.toml` : `127.0.0.1:1884` ; `NEOMIND_MQTT_BIND=127.0.0.1` |
| Sondage d'un serveur llama.cpp sur `http://127.0.0.1:8080`, qui est l'adresse de `daly-bms-server` : 4 requêtes `GET /props` (404, sans effet) au premier démarrage | `NEOMIND_LLAMACPP_AUTOREGISTER_ENDPOINT=` (vide = désactivé) ; plus aucun sondage depuis |
| Mise à jour depuis l'interface : le script d'installation officiel ajoute un service **root** qui remplace le binaire quand NeoMind écrit un fichier déclencheur | Service root non installé : une mise à jour préparée par l'interface ne peut pas s'appliquer d'elle-même |
| Un connecteur MQTT externe s'abonne à `#` si aucun topic n'est donné | Toujours donner les topics (voir ci-dessous) |
| Un connecteur MQTT externe s'abonne aussi, d'office, à `device/+/+/uplink`, `device/+/+/downlink` et `$SYS/brokers/+/clients/+/connected` et `…/disconnected` (forme EMQX, que Mosquitto ne publie pas) | Aucun réglage. Aucun message sur `device/#` dans Mosquitto (écoute de 20 s le 15/12) : ne pas utiliser ce préfixe pour d'autres systèmes du Pi5, sinon NeoMind les intégrerait |
| Un message sur un topic inconnu crée un brouillon d'appareil (intégration automatique, analyse sans LLM), qui attend une confirmation dans l'interface : aucun appareil n'est enregistré sans elle | Rien à régler |
| Inscription libre (`POST /api/auth/register`, comptes non administrateurs) | Fermée par défaut (`allow_registration = false`, vérifié le 15/12) ; ne pas l'ouvrir |
| L'agent LLM dispose d'un outil shell | Sans LLM configuré, pas d'agent ; avec un LLM, l'outil reste enfermé dans le cloisonnement ci-dessus |
| Sauvegardes automatiques quotidiennes | `NEOMIND_BACKUP_INTERVAL_SECS=0` pendant l'essai |

Mesures au repos, sans compte ni appareil : RSS 108 Mo à 25 s, puis 94 à 96 Mo sur 10 min ;
CPU moyen 0,044 % d'un cœur sur 10 min (compteur du cgroup) ; 25 threads ; 12 Mo de données. Pendant l'essai, PID de
`daly-bms` (72378), d'`energy-manager` (72396) et de Mosquitto (1061) inchangés, aucun WARN ni
ERROR au journal de `daly-bms`.

Mesures avec le compte, le connecteur et un brouillon d'appareil (15/12, 10:22 UTC) : RSS 113 à
117 Mo, CPU 0,1 %, 25 threads ; mémoire disponible du Pi5 3,4 Go.

Réponses aux points qui n'étaient pas vérifiés :

| Point | Réponse |
|-------|---------|
| Binaire aarch64 officiel | Oui : `neomind-server-linux-arm64.tar.gz` (glibc, fonctionne sur Debian 13 du Pi5) ; aussi un `.deb` arm64, écarté parce que ses scripts s'exécutent en root |
| Broker externe | Oui, en plus du broker embarqué (qui ne se désactive pas) : connecteurs MQTT externes (hôte, port, identifiants, topics), réglés dans l'interface ou par l'API (`/api/brokers`, administrateur) |
| Authentification | Compte administrateur créé par l'assistant de premier lancement (`/api/setup/initialize`), puis jetons JWT. Compte créé par l'utilisateur le 15/12 ; c'est le seul compte. Son mot de passe reste hors du dépôt |
| Mémoire et CPU | Voir les mesures ci-dessus |

Connecteur vers Mosquitto (créé le 15/12 à 10:20 UTC par l'API, avec le compte de
l'utilisateur) :

| Élément | Valeur |
|---------|--------|
| Identifiant, nom | `broker_23f12206`, « Mosquitto Pi5 (alertes) » |
| Broker | `127.0.0.1:1883`, sans TLS ni identifiants ; client `neomind-broker_23f12206-…` dans le journal de Mosquitto |
| Topics | `santuario/alerts/#` (donné), plus les abonnements d'office du tableau ci-dessus. Abonnements confirmés par le journal de Mosquitto |
| État | `connected: true` ; 13 clients sur Mosquitto au lieu de 12 |

Essai du connecteur (15/12, 10:21 UTC) : message JSON publié sur
`santuario/alerts/essai_neomind` (QoS 1, non conservé ; champs `rule`, `status` = `test`,
`severity`, `summary`, `value`, `ts`). Résultat :

- NeoMind l'a reçu en moins d'une seconde et a créé le brouillon `draft-alerts-…` : appareil
  `alerts`, 6 champs reconnus, en attente de confirmation (1 échantillon sur 10) ;
- l'identité vient du topic (`topic_weak`) : NeoMind prend `alerts` comme appareil, donc toutes
  les règles (`santuario/alerts/<règle>`) iraient au même appareil. Le réglage `device_id_field`
  du connecteur (chemin dans le message, par exemple `rule`) pourrait en faire un appareil par
  règle : non essayé, à décider en B2 ;
- aucun WARN ni ERROR au journal de NeoMind, aucun appel LLM (analyse « fast mode, no LLM ») ;
- aucune publication de NeoMind : il ne publie que pour commander un appareil enregistré
  (`device/<type>/<id>/downlink`), et aucun ne l'est ;
- PID de `daly-bms` (72378), d'`energy-manager` (72396) et de Mosquitto (1061) inchangés, aucun
  WARN ni ERROR au journal de `daly-bms` et d'`energy-manager`.

Aucune alerte réelle n'arrive à NeoMind aujourd'hui : le récepteur `mqtt` du routage n'est
utilisé par aucune route (§ 1). Pour en envoyer, enregistrer une route vers `mqtt` dans l'onglet
Graphe ; cela change le retour arrière (§ 5.2 bis).

Le brouillon `alerts` peut être rejeté (`POST /api/devices/drafts/alerts/reject`, ou depuis
l'interface) ou laissé tel quel : il ne fait rien tant qu'il n'est pas confirmé. Deux messages au
format réel des notifications (`status`, `rule`, `description`, `severity`, `origin`, `labels`,
`value`, `since_ms`, `ts_ms`, `route`) y ont été ajoutés le 15/12 ; chaque échantillon relance
l'analyse du type proposé. Pour l'enregistrer : créer d'abord un type d'appareil (Appareils,
types, à partir d'un exemple JSON au format réel), puis le choisir dans « Device Type Selection »
(la liste ne montre que les types existants ; taper un nom propose aussi `Create new type`).

#### Backend LLM : Claude par un relais local

Demande de l'utilisateur du 15/12 : Claude comme LLM de NeoMind, Sonnet 5.5 ou Haiku 5.5. NeoMind
1.5.0 écrit ses requêtes Anthropic au format des modèles Claude 4.5 (`anthropic-version:
2023-06-01`, réflexion à budget fixe ou désactivée, `temperature` 0,1 à 0,6 et `top_p` 0,85 fixés
dans le code, outil forcé), que Sonnet 5.5 et Haiku 5.5 refusent (erreur 400) ; son modèle Claude
par défaut, `claude-sonnet-4-5`, est retiré depuis le 30/11/2026. Un relais local corrige ces
réglages : [contrib/claude-relay/](../contrib/claude-relay/).

| Élément | Où, comment |
|---------|-------------|
| Relais | `/opt/claude-relay/claude_relay.py` (Python, bibliothèque standard seulement), unité `claude-relay.service` = [contrib/claude-relay/claude-relay.service](../contrib/claude-relay/claude-relay.service). Écoute `127.0.0.1:8791` seulement. `WantedBy=neomind.service` et `PartOf=neomind.service` : démarre et s'arrête avec NeoMind, jamais seul au démarrage du Pi5 |
| Secrets | `/etc/claude-relay/anthropic.key` (clé API Anthropic) et `/etc/claude-relay/local.token` (jeton local tiré au hasard), root 600, passés au service par `LoadCredential=`. NeoMind ne détient que le jeton local, sans valeur hors du Pi5 : le relais le vérifie puis le remplace par la clé |
| Corrections | Les deux modèles : `temperature`, `top_p`, `top_k` retirés ; budget de réflexion remplacé par la réflexion adaptative (effort `low` jusqu'à 4 096 jetons de budget, `medium` jusqu'à 16 384, `high` au-delà ; NeoMind demande 10 240 par défaut, donc `medium`) ; dernier message « assistant » retiré. Sonnet 5.5 : réflexion désactivée remplacée par `between_tools`, outil forcé par `auto`, repli côté serveur en cas de refus (`fallbacks: "default"`, désactivable par `RELAY_SONNET_FALLBACKS=0`). Haiku 5.5 : réflexion désactivée et outil forcé acceptés tels quels. Autres modèles : aucun changement |
| Journal | `journalctl -u claude-relay` : une ligne par appel (modèle, corrections, statut, jetons, coût estimé, cumul du jour UTC), sans contenu ni secret |
| Backends NeoMind | `anthropic_3bd8e89b` « Claude Haiku 5.5 (relais local) », **actif** ; `anthropic_28f0098d` « Claude Sonnet 5.5 (relais local) ». Point d'accès `http://127.0.0.1:8791`, contexte limité à 100 000 jetons (au-delà, Haiku 5.5 passe au tarif long), vision et outils déclarés |
| Outil shell de l'agent | Désactivé par défaut dans NeoMind ; le laisser ainsi : l'API de `daly-bms-server` (8080) n'a pas d'authentification |

Vérifié le 15/12 : 16 tests du relais réussis sur le Pi5 (corrections, jeton, flux SSE, fausse API
locale) ; `systemd-analyze verify` sans remarque ; relais actif, secrets en root 600 ; mauvais
jeton refusé (401) sans appel à l'API ; requêtes transmises avec les corrections attendues. **Pas
encore validé en réel** : le compte Anthropic de la clé n'a pas de crédit (« Your credit balance
is too low », sur `/v1/messages` comme sur `/v1/messages/count_tokens`), donc aucune réponse de
modèle. Après l'ajout de crédit : relancer les essais
(`relay_live.py`, copie de [contrib/claude-relay/relay_live.py](../contrib/claude-relay/relay_live.py) dans `/mnt/nvme/pi5-home/claude-relay-test/`, environ un centime, commande ci-dessous),
puis un essai depuis NeoMind.

```bash
cd /mnt/nvme/pi5-home/claude-relay-test && RELAY_TOKEN="$(sudo cat /etc/claude-relay/local.token)" \
  ANTHROPIC_KEY="$(sudo cat /etc/claude-relay/anthropic.key)" python3 -I relay_live.py
```

Changer la clé sans la faire passer par une conversation (sur le Pi5, coller la clé puis Ctrl-D) :

```bash
sudo sh -c 'umask 077; cat > /etc/claude-relay/anthropic.key' && sudo systemctl restart claude-relay
```

Retirer le relais : `sudo systemctl disable --now claude-relay && sudo rm
/etc/systemd/system/claude-relay.service && sudo systemctl daemon-reload && sudo rm -rf
/opt/claude-relay /etc/claude-relay`, puis supprimer les deux backends dans NeoMind.

#### Appareils : BMS et MPPT par la passerelle `neomind-bridge`

En service depuis le 15/12 (13:17 UTC), avec l'accord de l'utilisateur : 3 BMS et 6 MPPT
enregistrés dans NeoMind, en lecture seule, alimentés par une passerelle qui publie toutes les
10 s un JSON réduit par appareil.

| Élément | Où, comment |
|---------|-------------|
| Passerelle | `/opt/neomind-bridge/neomind_bridge.py` (Python, paho-mqtt du paquet Debian `python3-paho-mqtt`), unité `neomind-bridge.service` = [contrib/neomind-bridge/](../contrib/neomind-bridge/). `WantedBy=neomind.service` et `PartOf=neomind.service` : démarre et s'arrête avec NeoMind. Cloisonnée comme le relais, réseau limité à localhost |
| Version en service | Installée le 15/12 à 13:17 UTC : signale toute suspension par « muette : plus publiée », sans la cause. La version du dépôt (cause précisée) n'est pas installée ; aucun déploiement prévu pour l'instant |
| Entrées (lecture seule) | `santuario/bms/+/status` et `N/d81d13b31a8b/solarcharger/+/<chemin>` pour 11 chemins (abonnements explicites, aucun `#`) |
| Sorties | `neomind/bms/<n>` (36 champs, ~765 octets) et `neomind/mppt/<inst>` (11 champs, ~200 octets), QoS 0, non conservés. Le préfixe `neomind/` n'a aucun consommateur de production et n'est pas transmis au Cerbo (le pont Mosquitto ne sort que des préfixes listés) |
| Source suspendue | BMS sans message depuis 30 s, MPPT sans message depuis 120 s ou dont Venus a effacé toutes les valeurs (`null`, quand l'appareil disparaît côté Cerbo) : plus publié, donc l'appareil passe hors ligne dans NeoMind après 120 s ; le journal le signale une fois avec la cause, puis le retour |
| Journal | `journalctl -u neomind-bridge` : démarrage, connexion, sources suspendues (avec la cause) ou revenues, bilan après 1 min puis toutes les heures |
| Types NeoMind | `daly_bms` « Daly_BMS » (36 métriques) et `victron_mppt` « Victron_MPPT » (11 métriques : tension et puissance PV, tension et courant batterie, état, mode, suivi MPPT, raison d'arrêt, production du jour et totale, puissance max du jour), noms et unités en français, aucune commande |
| Appareils NeoMind | `daly_bms_1` à `daly_bms_3` sur `neomind/bms/<n>` ; `victron_mppt_273`, `_288`, `_289`, `_290`, `_291`, `_292` sur `neomind/mppt/<inst>` ; connecteur `external-broker_23f12206` |
| Installation | [contrib/neomind-bridge/neomind_devices_setup.py](../contrib/neomind-bridge/neomind_devices_setup.py) (identifiants administrateur en JSON sur l'entrée standard) : `python3 -I neomind_devices_setup.py --bms 1 2 3 --mppt 273 288 289 290 291 292` crée ou remplace les deux types puis enregistre les appareils |
| Tests | `python3 -m unittest -v test_neomind_bridge` (14 tests : réduction du JSON, regroupement des MPPT, sources suspendues et leur cause, messages invalides, correspondance entre champs publiés et métriques déclarées). Essai réel sous un préfixe de test avant le déploiement |

Pourquoi une passerelle : défaut de NeoMind 1.5.0, vu dans le code et en essai réel.

| Constat | Détail |
|---------|--------|
| Liste de métriques du type ignorée à la réception MQTT | L'extracteur de chaque connecteur MQTT est construit sur un registre de types privé et vide (`MqttAdapter::new`, `crates/neomind-devices/src/adapters/mqtt/connection.rs`) ; `set_shared_device_registry` ne remplace que le registre des appareils. L'extracteur ne trouve donc jamais le type : il enregistre tous les champs reçus, aplatis, et `store_raw` du type est ignoré aussi. Le type ne sert qu'à l'affichage (noms, unités) |
| Sans passerelle | BMS lié directement à `santuario/bms/1/status` pendant 152 s (`bms_1`, retiré ensuite) : 118 champs par seconde ; fichier de télémétrie passé de 2,6 à 9,0 Mo, soit de l'ordre de 1,5 à 3,5 Go par jour pour un BMS (redb agrandit son fichier par blocs : ordre de grandeur seulement). Aucune déduplication ni limite de fréquence à l'écriture. Les données de `bms_1` restent dans la base jusqu'à la purge (30 jours) |
| Avec la passerelle | Environ 17 points par seconde pour les 9 appareils, contre 118 pour un seul BMS sans passerelle. Après 8 min (13:17 à 13:25 UTC le 15/12), fichier de télémétrie inchangé à 9,0 Mo : les points tiennent dans l'espace déjà réservé par redb. Majorant tiré de l'essai sans passerelle : 0,5 Go par jour au plus, soit ~15 Go sur 30 jours ; taille du fichier à relever le 16/12 pour le confirmer. NeoMind ~148 Mo de RSS et ~0,2 % de CPU ; passerelle 24 Mo et ~0,2 % |
| Rétention | Réglable seulement pour toutes les données (`PUT /api/settings/retention`, `default_retention` en heures, 720 par défaut) : les exceptions par type existent dans le code, mais l'API ne les expose pas |
| Victron MPPT | NeoMind lit un seul topic JSON par appareil ; les MPPT publient une valeur par topic (`N/<portail>/solarcharger/<inst>/…`) : la passerelle les regroupe |

Retirer la passerelle : supprimer les 9 appareils dans NeoMind, puis `sudo systemctl disable --now
neomind-bridge && sudo rm /etc/systemd/system/neomind-bridge.service && sudo systemctl
daemon-reload && sudo rm -rf /opt/neomind-bridge`.

Retirer NeoMind (rien d'autre n'est touché ; retirer d'abord la passerelle et le relais,
commandes ci-dessus) :

```bash
sudo systemctl stop neomind
sudo rm -rf /etc/systemd/system/neomind.service /etc/systemd/system/neomind.service.d
sudo systemctl daemon-reload
sudo rm -rf /opt/neomind /mnt/nvme/neomind /mnt/nvme/neomind-dl
sudo userdel neomind
```

### 4.3 Suite décidée le 15/12/2026 : BLE puis Matter sans Home Assistant

Objectif de l'utilisateur : pouvoir retirer Home Assistant. Ordre retenu : le BLE d'abord (portes
XIAO en BTHome), reçu par le Pi5 (radio interne et dongle USB) et par les relais BLE ESPHome ;
Matter ensuite, avec [matter-rust](https://github.com/phunapps/matter-rust) sur le Pi5, une fois
le BLE en place. Les BMS et les MPPT restent dans NeoMind tels quels, sans autre travail pour
l'instant. Suivi détaillé du BLE : [TRANSITION-ble-pi5.md](TRANSITION-ble-pi5.md) ; de Matter :
[TRANSITION-matter-pi5.md](TRANSITION-matter-pi5.md).

| Élément | État relevé le 15/12 |
|---------|----------------------|
| Appareils BLE (dans HA) | 13 portes XIAO, intégration `bthome`, reçues par les 4 relais ESPHome `xiao-ble-proxy-1` à `-4` (192.168.1.31 à .34). Toutes ne sont pas alimentées |
| Trame des portes | BTHome v2 en clair (pas de clé), publicité classique non connectable, en-tête 0x44 : à chaque événement, plus un heartbeat par heure (firmware `xiao_door_sensor`, dépôt séparé) |
| Radios du Pi5 | `hci0` interne Cypress, Bluetooth 5.0 sur UART, LE 1M seulement. `hci1` dongle TP-Link UB500 (Realtek RTL8761BU, Bluetooth 5.1, USB), LE 1M, 2M et Coded, branché le 15/12 à 13:34 UTC, éteint par défaut. `bluetoothd` actif, aucun service ne s'en sert |
| Relais ESPHome | L'API native n'envoie les publicités BLE qu'à un seul abonné, le plus récent prenant la place (`bluetooth_proxy.cpp`, `subscribe_api_connection`) : le Pi5 ne peut pas les lire par cette voie tant que HA est branché |
| Appareils Matter (dans HA) | 26 sur Thread : IKEA KAJPLATS ×6, GRILLPLATS ×4 (mesure d'énergie), MYGGSPRAY ×10, MYGGBETT, BILRESA ; Nanoleaf ×2 ; serrure Sciener ; station météo Nordic (Thingy:53) |
| OpenThread sur le Pi5 | `otbr-agent` installé en juillet (`/usr/sbin`, configuré pour un RCP sur `/dev/ttyACM0`), arrêté et non lancé au démarrage : le laisser arrêté |

---

## 5. Méthode de travail

### 5.1 Compiler et tester (sur le Pi5)

`daly-bms-server` ne compile pas sous Windows (`sd-notify` est réservé à Unix). Les tests se
font dans un clone séparé du Pi5, sur le NVMe, avec son propre `target/` :
`/mnt/nvme/pi5-home/aev2-test`.

```bash
# PC : envoyer les commits locaux (base = un commit que le clone possède déjà)
git bundle create aev2.bundle <base>..<branche>
scp -i ~/.ssh/id_ed25519_pi5 aev2.bundle pi5compute@192.168.1.141:/mnt/nvme/pi5-home/
# Pi5 : récupérer la branche et tester (nice 19, 2 cœurs : la production continue)
cd /mnt/nvme/pi5-home/aev2-test
git fetch ../aev2.bundle <branche>:<branche-locale> && git checkout <branche-locale>
. ~/.cargo/env
nice -n 19 cargo test -p daly-bms-server -j 2
nice -n 19 cargo clippy --workspace --all-targets -j 2 -- -D warnings
```

Durées mesurées : premier `cargo test` du clone 4 min 30 ; `make build-arm` (release) 3 min 30,
`make build-energy-arm` 1 min 30. Lancer les commandes longues avec `nohup setsid … &` et un
fichier de code retour, pour qu'une coupure SSH ne les interrompe pas.

État au 14/12 : `7c5c2bf` (code de `main` @ `40c5dce`) : 116 tests réussis, clippy propre sur tout
le workspace.

État au 15/12, branche `feat/alertes-routage` @ `0351f66` (étape 3, A2b) : 136 tests réussis,
dont la validité de l'exemple `[routing]` de `contrib/alert-rules.toml`, et clippy propre sur
tout le workspace (`-D warnings`). Les commits de documentation qui suivent ne touchent pas au
code.

Le clone contient les branches `aev2` (`ce031e5`), `clippyfix` (`fa3396d`), `graph` (`c393968`),
`editeur` (`b998449`), `editeur-b` (`7c5c2bf`), `routage-b` (`1f1414b`) et `routage-c`
(`0351f66`). La branche `routage` (`f15fe10`, brouillon remplacé) est jetable.

Page Alertes : `scripts/alerts-page-bench/` (README) la rend comme Askama et sert les
bibliothèques embarquées. Il relaie au Pi5 les lectures (`GET`) et simule les points d'API
d'édition, de routage et de silences : aucune écriture n'atteint la production. `test.mjs` la
parcourt dans Chrome sans écran, en 124 vérifications :

- lecture, édition, erreurs rattachées aux nœuds ;
- enregistrement, versions, restauration ;
- onglets, thème sombre, recadrage en 420 px ;
- vue « routage », silences, édition du routage ;
- navigation par l'adresse.

Un nœud masqué par ReactFlow compte comme absent.

### 5.2 Déployer

1. Relever PID et RSS (§ 3.1).
2. Sauvegarder le binaire en service : `sudo cp -p /usr/local/bin/daly-bms-server /usr/local/bin/daly-bms-server.bak-<date>-<objet>`.
3. `make sync` puis `nice -n 10 make build-arm` (et `make build-energy-arm`) dans `~/Daly-BMS-Rust`.
4. Si le fichier de règles change : `sudo install -m 644 -o root -g root contrib/alert-rules.toml /etc/daly-bms/alert-rules.toml`.
5. Valider sous l'utilisateur du service, avec une copie du nouveau binaire dans `/tmp` :
   `sudo -u dalybms env DALY_CONFIG=/etc/daly-bms/config.toml /tmp/daly-bms-server-new --check-config`
   (attendu : « Config OK » et « Règles d'alerte PromQL OK : 14 règle(s) »).
6. `sudo bash scripts/deploy-pi5.sh --dry-run` : seul `daly-bms` doit être redéployé (binaire).
7. `sudo bash scripts/deploy-pi5.sh`, lancé en `nohup setsid` (une coupure SSH entre l'arrêt et le
   redémarrage laisserait sinon le service arrêté).
8. Vérifier : nouveaux PID, journal (« Règles d'alerte PromQL chargées »), `/api/v1/alerts/rules`
   (dernière évaluation récente, aucune erreur), `test-api.sh`.

Le script affiche parfois « metrics-store : init non détectée » alors que la ligne
« metrics-store ouvert » est bien au journal : vérifier le journal plutôt que ce message.

Étape Grafana (`scripts/fix-grafana.sh`) : « Dashboards visibles dans le dossier Daly-BMS : 23 »
attendu. Le compte filtre par `folderUIDs` (Grafana 13 ignore `folderIds`, qui donnait 0).

Piège : si le mot de passe admin de Grafana n'est plus `admin`, `fix-grafana.sh` échoue
(« Impossible de créer le dossier Daly-BMS », 401) et `deploy-pi5.sh` s'arrête avec rc=1 après
avoir redéployé les binaires. Les tableaux de bord restent en place (Grafana 13 les range dans
la table `resource`, pas dans `dashboard`), mais `test-api.sh`, le comptage des séries et les
43 métriques clés ne sont pas faits : les lancer à la main. `fix-grafana.sh` tente de remettre
le mot de passe à `admin` avec `grafana-cli` sans `--homepath`, ce qui échoue (« Could not find
config defaults ») : ne pas corriger ce seul point, sinon chaque déploiement remettrait le mot
de passe admin de Grafana à `admin`.

### 5.2 bis Versions des règles : déploiement et retour arrière

En plus de § 5.2, pour un binaire qui gère les versions des règles :

- Étape 5, sortie attendue : « Règles d'alerte PromQL OK : 14 règle(s), notify = false
  (/etc/daly-bms/alert-rules.toml, importé comme première version au démarrage) ».
- Après démarrage : `GET /api/v1/alerts/rules` → `version.id = 1`, origine `fichier` ; journal
  « Règles d'alerte PromQL chargées » avec `version=1` ; `/dashboard/alerts` (onglets Graphe et
  Journal), `/static/vendor/reactflow-11.11.4.umd.js` (200) ; `/dashboard/alerts/graph` → 308.
- Retour arrière vers le binaire précédent : il ignore la table `alert_rule_versions` et relit
  `/etc/daly-bms/alert-rules.toml`. Pour garder des règles modifiées dans l'éditeur, copier leur
  TOML (onglet Graphe, « Définition TOML ») dans ce fichier avant de revenir en arrière.

**Routage (étape 3) : retour arrière.** Le binaire en service (`40c5dce`) et les précédents
refusent toute clé inconnue du fichier de règles (`deny_unknown_fields`), donc une section
`[routing]`. Or `40c5dce` charge au démarrage la dernière version en base, et une erreur de
lecture y désactive l'évaluation PromQL ; les règles natives tournent toujours. Si une version
avec routage a été enregistrée après le déploiement de l'étape 3, voici la marche à suivre avant
de revenir à `40c5dce` :

1. Avec le binaire de l'étape 3 encore en service, restaurer une version sans routage, ou remettre
   le routage par défaut dans l'éditeur et enregistrer : aucune route, aucune inhibition, récepteur
   par défaut Telegram seul. Le routage par défaut n'est pas écrit dans le TOML.
2. Vérifier que `GET /api/v1/alerts/rules` renvoie `"routing": {"default_receivers": ["telegram"]}`
   (sans `route` ni `inhibit`), et que la « Définition TOML » ne contient pas `[routing]`.
3. Seulement ensuite, remettre l'ancien binaire.

Aucun binaire plus ancien que les versions n'est gardé.

Tant qu'aucun routage n'est enregistré, le retour arrière est le même qu'au § 5.2. La table
`alert_silences` est ignorée par l'ancien binaire.

---

## 6. Points ouverts

| Point | État |
|-------|------|
| `/etc/daly-bms/config.toml` en mode 777 | Lisible et modifiable par tout compte du Pi5, avec le jeton Telegram dedans. Non corrigé : vérifier d'abord quels services et scripts le lisent (et sous quel compte) avant de le passer en 640 |
| Fraîcheur des sources après redémarrage | Une source qui ne revient jamais après un redémarrage du service n'exporte plus d'âge : sa série disparaît au bout de 5 min et l'alerte `source_stale_*` s'efface. Piste : règle `absent_over_time` par source attendue |
| `metriques-promql-reference.md` § 16 | Décrit `rule_eval_total` de l'ancien moteur de règles retiré en 06/2026 : à vérifier puis retirer |
| Redémarrages brutaux du Pi5 | Coupures sans arrêt propre les 01/12, 02/12, 06/12, 07/12 et 14/12 (15:35 : coupure de l'alimentation, confirmée par l'utilisateur ; `vcgencmd get_rsts` = 0x1000, mise sous tension). Après chacune, redb répare `metrics.redb` (12 Go) en 18 à 21 min : règles PromQL, Grafana et requêtes PromQL sans données pendant ce temps ; les règles natives tournent. Cause des coupures antérieures au 14/12 non établie |
| Clone de test et fichiers sur le Pi5 | `/mnt/nvme/pi5-home/aev2-test` (réutilisable), `aev2.bundle`, `clippy.bundle`, `routage.bundle`, `routage2.bundle`, `aev2-test.log`, `aev2-clippy.log`, `clippy2.log`, `routage-test.log`, `routage-clippy.log` et leurs `.rc` dans `/mnt/nvme/pi5-home/` ; `~/aev2-build.log`, `~/aev2-deploy.log`, `~/routage-build.log`, `~/routage-deploy.log` (et `.rc`), `/tmp/daly-bms-server-new` : jetables |
| Plafonds mémoire systemd non appliqués | Le noyau du Pi5 démarre avec `cgroup_disable=memory` (`/proc/cmdline`, constaté le 15/12) : pas de contrôleur mémoire (`/sys/fs/cgroup/cgroup.controllers` = `cpuset cpu io pids`). Les `MemoryHigh`/`MemoryMax` déclarés pour `daly-bms` (256/512 Mo), `energy-manager` (100 Mo) et `neomind` ne s'appliquent donc pas. Rétablir : `cgroup_enable=memory` dans la ligne de commande du noyau, puis redémarrage du Pi5 (accord de l'utilisateur). En attendant, `neomind` a `OOMScoreAdjust=1000` |
| Crédit du compte Anthropic | La clé installée dans le relais Claude est valide (liste des modèles lue) mais le compte n'a pas de crédit : toute requête au modèle répond 400 « credit balance is too low ». Ajouter du crédit (et un plafond mensuel) dans la Console Claude, puis relancer les essais du relais (§ 4.2) |
| Clé Anthropic transmise dans une conversation | La clé a été donnée en clair dans la conversation avec Claude le 15/12. La remplacer par une nouvelle clé une fois le relais validé (commande au § 4.2, sans passer par une conversation) |
| Types d'appareils ignorés par NeoMind 1.5.0 à la réception MQTT | Contourné par la passerelle `neomind-bridge` (§ 4.2, « Appareils »). Tout nouvel appareil MQTT (BLE, Matter, autres) doit publier un JSON déjà réduit, sinon NeoMind stocke tous ses champs. Signaler le défaut au projet NeoMind : à décider |
| MPPT 289 à 292 effacés par Venus | Le 15/12 vers 13:26:00 UTC, toutes les valeurs suivies des MPPT 289 à 292 sont passées à `null` pendant 10 à 20 s (télémétrie NeoMind du 290 : valeurs jusqu'à 13:25:54, aucune à 13:26:04 et 13:26:14, reprise à 13:26:24) ; 273 et 288 non touchés ; rien dans les journaux de production. Effet sur les règles d'`energy-manager`, qui lit ces topics, non vérifié ; cause côté Cerbo non recherchée |
| `/favicon.ico` | Non servi (404) : le navigateur le demande d'office sur chaque page. Sans effet sur le fonctionnement ; déjà le cas avec `40c5dce` (aucune route `favicon`) |

---

## 7. Références

| Sujet | Où |
|-------|-----|
| Étude, architecture, étapes | [etude-moteur-flux-alertes.md](./etude-moteur-flux-alertes.md) |
| Moteur d'alertes (natif + PromQL), API, schéma SQLite | [alertes.md](./alertes.md) |
| Moteur PromQL du serveur (fonctions acceptées, catalogue) | [metriques-promql-reference.md](./metriques-promql-reference.md) |
| Déploiement Pi5 | [deploiement-exploitation.md](./deploiement-exploitation.md), `scripts/deploy-pi5.sh` |
| Commits | `ce031e5` (A2a), `fa3396d` (clippy) ; branche `feat/alertes-routage` : `0cdf779` (moteur de routage), `9d31a59` (vue « routage »), `1f1414b` (banc), `0351f66` (graphe invisible, adresse), `d5d7973` (documentation) : fusionnés sur `main` en avance rapide et déployés le 15/12 |
