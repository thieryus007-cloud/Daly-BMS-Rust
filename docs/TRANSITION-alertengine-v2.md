# Transition — AlertEngine v2 (règles d'alerte PromQL) : reprise du projet

Document de reprise pour une nouvelle session de travail. Il donne l'état en production,
l'étape en cours, la méthode de travail et la suite.

**État** : version A2a en production depuis le 14/12/2026 à 10:54 UTC, **en observation**
(journal et série `alerts_firing`, aucune notification Telegram des règles PromQL). L'étape en
cours est A3 : sept jours de comparaison avec les règles natives (§3).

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
| Décisions | Fusion sur `main`, push, déploiement en production, passage à `notify = true`, toute installation sur le Pi5 (EdgeLinkd) : accord explicite de l'utilisateur |
| Hors périmètre | Migration des appareils BLE et Matter/Thread de Home Assistant vers le Pi5 : chantier séparé, à ne pas commencer ici |

Brief d'origine (local, hors dépôt) : `C:\Pi5-projet-global\BRIEF-moteur-flux-alertes.md`.

---

## 1. État en production

| Élément | État |
|---------|------|
| Binaire `daly-bms-server` | Compilé depuis `main` @ `ce5c23a`, déployé le 14/12/2026 (service redémarré à 14:17:31 UTC). Contient A2a (règles PromQL) et la page « Règles en graphe » |
| `main` sur GitHub | Code identique au binaire en service (`ce5c23a`) ; les commits suivants ne touchent que la documentation |
| Dépôt du Pi5 | `~/Daly-BMS-Rust` sur `main` @ `ce5c23a` |
| Page « Règles en graphe » | En service : `/dashboard/alerts/graph` (lecture seule), lien « Voir en graphe » sur `/dashboard/alerts`. Voir § 4.1 |
| Fichier de règles | `/etc/daly-bms/alert-rules.toml` (root, 644) = copie de `contrib/alert-rules.toml` : 14 règles, `interval_secs = 15`, `notify = false`. Clé `rules_file` absente de `config.toml` → chemin par défaut |
| Base SQLite des alertes | `/var/lib/daly-bms/alerts.db` : colonnes `origin`, `labels` ajoutées ; table `alert_state` créée ; événements antérieurs conservés (origine `bms`) |
| Retour arrière | `sudo systemctl stop daly-bms && sudo cp /usr/local/bin/<sauvegarde> /usr/local/bin/daly-bms-server && sudo systemctl start daly-bms` (energy-manager suit : `PartOf` / `Wants`). Sauvegardes : `daly-bms-server.bak-20261214-avant-graphe` (A2a sans la page en graphe) ; `daly-bms-server.bak-20261214-avant-aev2` (avant AlertEngine v2). `energy-manager.bak-20261214-avant-aev2` est identique au binaire en service |
| Désactiver seulement PromQL | Supprimer `/etc/daly-bms/alert-rules.toml` puis redémarrer `daly-bms` (le relire par l'API ne suffit pas : un fichier absent est refusé et les règles en vigueur restent) |

Vérifié au démarrage : règles chargées (« Règles d'alerte PromQL chargées … rules=14
notify=false »), évaluation toutes les 15 s en 5 à 9 ms, aucune erreur de règle, aucun WARN ni
ERROR, `test-api.sh` 22/22, page `/dashboard/alerts` servie avec le panneau des règles, RSS
64 Mo à 12 min (référence 76 Mo, § 3.3).

Déploiement de la page (14:17:31 UTC) : `test-api.sh` réussi, aucun WARN ni ERROR au journal,
14 règles chargées, évaluation en 4 ms, aucune erreur de règle, conditions des 9 règles natives
exposées par l'API (seuils identiques aux `pq_*`), `/dashboard/alerts/graph` servie (200).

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

Non livré (reste de A2, devient A2b, § 4) : silences, inhibition, groupement, routage MQTT.

---

## 3. Étape en cours : A3 — observation (7 jours, jusqu'au 21/12/2026 environ)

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

---

## 4. Suite

| Étape | Contenu | Remarques |
|-------|---------|-----------|
| A2b | Silences (table SQLite, API, page), inhibition (`soc_critical` masque `soc_low`, et leurs `pq_`), groupement (attente avant notification), routage MQTT `santuario/alerts/…` | Sur une branche, tests sur le Pi5 (§ 5.1). Les sources du routage MQTT : `AppState` est déjà passé à `run_promql_alerts` |
| A4 | Passer `notify = true` dans `/etc/daly-bms/alert-rules.toml`, puis `POST /api/v1/alerts/rules/reload` | Accord de l'utilisateur. Décider alors si les `pq_*` remplacent les natives ou si l'on retire les `pq_*` (sinon notifications en double) |
| Déploiement du fichier de règles | `deploy-pi5.sh` n'installe pas `alert-rules.toml` (copie manuelle aujourd'hui). Proposition : l'installer seulement s'il est absent, comme `config.toml` | À proposer, pas fait |
| B1 | Essai d'EdgeLinkd 5.0.9 sur le Pi5 (processus séparé, compte sans `dialout`, flux MQTT de test) | **Installation : accord explicite requis.** Attendu : RSS 15 à 40 Mo, PID de `daly-bms` et `energy-manager` inchangés |
| B2 | Reprise des premiers automatismes non critiques de Home Assistant | Après B1 |
| Éditeur en nœuds | Règles d'alerte en graphe dans une page du Pi5 (§ 4.1) | Choisi par l'utilisateur le 14/12 (option 1 : éditeur intégré, pas Node-RED ni Grafana) |

### 4.1 Éditeur de règles en nœuds

Principe : le graphe est une façon d'éditer les règles, pas un second moteur. À l'enregistrement,
la page produira le même fichier de règles, validé par le même code que `--check-config`, puis
rechargé à chaud. Une maquette cliquable des trois étapes existe (artefact privé de l'utilisateur
sur claude.ai, hors dépôt).

| Étape | Contenu | État |
|-------|---------|------|
| 1. Lecture seule | `/dashboard/alerts/graph` : liste des règles avec état, règle en nœuds (métrique, opération, seuil, alerte, sorties), propriétés du nœud, valeurs en direct par série, définition. API : condition des règles natives, `for_secs`, `cooldown_secs`, `telegram` (docs/alertes.md § 10 et § 14.6) | En service depuis le 14/12 (14:17 UTC). Script de la page vérifié hors navigateur contre l'API réelle du Pi5 |
| 2. Édition des règles PromQL | Champs modifiables, validation en direct, enregistrement versionné, rechargement | Trois décisions préalables : authentification de l'API (`api_key` jamais appliquée, CORS ouvert) ; emplacement d'écriture (le service `dalybms` ne peut pas écrire `/etc/daly-bms/alert-rules.toml`, propriété de root) avec historique des versions ; React et ReactFlow embarqués dans le binaire plutôt que chargés par CDN |
| 3. Routage | Nœuds silence, inhibition, groupement, route, récepteur | Avec A2b |

L'étape 1 n'utilise aucune bibliothèque externe (JavaScript simple) ; ReactFlow, déjà utilisé par
la page Visualisation, ne servira qu'à partir de l'étape 2 (déplacer et relier des nœuds).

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

État au 14/12 : 112 tests réussis, clippy propre sur tout le workspace. Le clone contient
les branches `aev2` (`ce031e5`), `clippyfix` (`fa3396d`) et `graph` (`c393968`).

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

« Dashboards visibles dans le dossier Daly-BMS : 0 » (étape Grafana, `scripts/fix-grafana.sh`)
est un faux compte : Grafana 13 ignore le filtre `folderIds` du script ; filtré par
`folderUIDs=daly-bms-folder`, le dossier contient bien les 23 dashboards (vérifié le 14/12).

---

## 6. Points ouverts

| Point | État |
|-------|------|
| `/etc/daly-bms/config.toml` en mode 777 | Lisible et modifiable par tout compte du Pi5, avec le jeton Telegram dedans. Non corrigé : vérifier d'abord quels services et scripts le lisent (et sous quel compte) avant de le passer en 640 |
| Fraîcheur des sources après redémarrage | Une source qui ne revient jamais après un redémarrage du service n'exporte plus d'âge : sa série disparaît au bout de 5 min et l'alerte `source_stale_*` s'efface. Piste : règle `absent_over_time` par source attendue |
| `metriques-promql-reference.md` § 16 | Décrit `rule_eval_total` de l'ancien moteur de règles retiré en 06/2026 : à vérifier puis retirer |
| Clone de test et fichiers sur le Pi5 | `/mnt/nvme/pi5-home/aev2-test` (réutilisable), `aev2.bundle`, `clippy.bundle`, `aev2-test.log`, `aev2-clippy.log`, `clippy2.log` dans `/mnt/nvme/pi5-home/` ; `~/aev2-build.log`, `~/aev2-deploy.log` : jetables |

---

## 7. Références

| Sujet | Où |
|-------|-----|
| Étude, architecture, étapes | [etude-moteur-flux-alertes.md](./etude-moteur-flux-alertes.md) |
| Moteur d'alertes (natif + PromQL), API, schéma SQLite | [alertes.md](./alertes.md) |
| Moteur PromQL du serveur (fonctions acceptées, catalogue) | [metriques-promql-reference.md](./metriques-promql-reference.md) |
| Déploiement Pi5 | [deploiement-exploitation.md](./deploiement-exploitation.md), `scripts/deploy-pi5.sh` |
| Commits | `ce031e5` (A2a), `fa3396d` (clippy) |
