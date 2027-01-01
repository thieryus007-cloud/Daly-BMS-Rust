# Transition — home-rules, moteur de règles de la maison (GoRules ZEN)

Document de reprise pour une nouvelle conversation : il décrit l'état au 25/12/2026 et la
suite. Plan complet et règles de travail :
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (§ 0 = règles, à relire).
Énergie, chauffe-eau et climatiseurs Shorai (proposition d'origine) :
[PROPOSITION-home-rules-energie-shorai.md](PROPOSITION-home-rules-energie-shorai.md) ;
composants à ajouter et bilan d'une bascule sur GoRules seul :
[ETUDE-bascule-gorules-chauffe-eau-shorai.md](ETUDE-bascule-gorules-chauffe-eau-shorai.md) ;
plan révisé « décision (ZEN) + régulation (Logic-Mesh) dans home-rules », phases 0 à 7
(0 à 3 en production, 4 en cours, § 6) : [PLAN-decision-et-regulation.md](PLAN-decision-et-regulation.md).
Code : `contrib/home-rules/` (service Rust, éditeur `ui/`, exemples), banc de l'éditeur
`scripts/home-rules-page-bench/`.

## 0. Pour ouvrir la nouvelle conversation

Message à coller (compléter « À faire » au besoin) :

```text
Reprendre le projet home-rules (moteur de règles de la maison, GoRules ZEN), dépôt
Daly-BMS-Rust. Lire d'abord EN ENTIER, dans l'arbre de travail C:\Daly-home-rules (branche
feat/home-rules, identique à main ; ne pas changer la branche de C:\Daly-BMS-Rust, utilisé
par d'autres sessions) : docs/TRANSITION-home-rules.md, puis docs/PLAN-moteur-regles-maison.md
(§ 0 règles). Répondre en français.
À faire : 1) relevé des automatismes passés en actif le 18/12 (A6, A3 : coupure après 4 min
de chauffe et rallumage 60 s après, A5 : extinctions et messages au journal) et d'A4 au
premier cycle de lavage ; 2) relevé des automatismes en parallèle d'energy-manager
(chauffe-eau-observation, shorai-31/32/33-observation : part « identique », écarts
expliqués), puis décision « GoRules, logic-mesh ou autre » avec l'utilisateur
(docs/ETUDE-bascule-gorules-chauffe-eau-shorai.md, § 5 et § 6 ; plan révisé
docs/PLAN-decision-et-regulation.md, phase 0 sur accord de l'utilisateur) ;
3) suite du § 6 du document de transition.
Document de transition à 85 % du contexte (local et GitHub).
```

**Travail en parallèle** : home-rules se développe dans `C:\Daly-home-rules` (`feat/home-rules`), la
musique dans `C:\Daly-musique` (`feat/musique`, `contrib/musique` et `docs/PLAN-musique.md`
seulement). Avant de pousser vers `main` : `git fetch` puis `git rebase origin/main`.

Dépôt : `main` contient tout le travail (branche `feat/home-rules` fusionnée par avance
rapide, avec l'accord de l'utilisateur). Travailler dans `C:\Daly-home-rules` (arbre de
travail git séparé, branche `feat/home-rules`) ; `C:\Daly-BMS-Rust` reste sur `main` pour les
autres sessions. Fusion, envoi sur `main` et déploiement suivent la règle d'accord du § 1 ;
avant d'envoyer, `git log origin/main..` ne doit contenir que ses propres commits.

## 1. Règles de travail (résumé ; le § 0 du plan fait foi)

- **Accord : un par tâche, pas par étape** (méthode de `~/.claude/CLAUDE.md`, décision de
  l'utilisateur du 27/12). L'accord sur une tâche vaut pour toute sa chaîne. Une demande comme
  « corrige, installe et pousse » couvre le code, les tests et la compilation sur le Pi,
  l'installation (`installer-binaire.sh`, sauvegarde et commande de retour) et le push sur
  `main`. Chaque étape est annoncée en une ligne, sans redemander.
  - Accord à redemander : sortie du périmètre ; action destructrice ou irréversible ; OTA ou
    action physique sur un appareil ; résultat qui change le plan (tests en échec,
    production dégradée). Une installation qui dégrade la production est défaite tout de
    suite avec sa commande de retour, puis signalée.
  - Contrôles toujours faits, sans demande : `git log origin/main..` ne contient que ses
    propres commits, recherche de secrets dans ce qui part, PID avant et après.
- Réponses en français. Tests uniquement sur le Pi5 (`pi5compute@192.168.1.141`, clé
  `~/.ssh/id_ed25519_pi5`), dans la copie de travail `/mnt/nvme/pi5-home/home-rules`.
- Services de production à ne jamais casser : `daly-bms`, `energy-manager`,
  `mosquitto-broker`, `ble-gateway`, `matter-gateway`, `remootio-mqtt-rs`,
  `mqtt-homekit-sensors`. Relever les PID avant et après chaque action.
- `home-rules` ne redémarre jamais `matter-gateway`. Pas d'investigation sur les
  déconnexions d'appareils Matter.
- Dépôt public : aucun secret, aucune adresse MAC (les identifiants d'objets BLE `ble:<…>`
  en dérivent : jamais dans un document ni un commit). Les numéros de nœud Matter ne sont pas
  des secrets.
- Un seul pilote par actionneur ; jamais `deploy-pi5.sh --apply-config`, jamais un second
  `daly-bms-server`.
- Compilation : copie du NVMe, `nice -n 19`, `-j 2`, jamais en même temps qu'un
  `make build-arm` de production.
- Chaque étape : annoncer avant d'agir le résultat attendu et ce que chaque issue prouverait.
- Graphes : chacun complet sur une seule page de l'éditeur, nœuds en colonnes (disposition
  de l'utilisateur, celle de `shorai-31-observation` : colonnes à x ≈ 30, 410, 760, 1 095,
  pas de ≈ 120 en y), jamais déroulés sur une seule ligne.
- En mode automatique, une commande qui manipule un secret ou redémarre un service peut être
  bloquée par le classificateur : préparer une commande unique et complète, que
  l'utilisateur approuve telle quelle.

## 2. Décisions de l'utilisateur

| Sujet | Décision |
|---|---|
| Liaisons boutons → lampes/prises | Faites par l'utilisateur dans l'éditeur (JSON ou graphe) ; rien de figé dans le code |
| Éditeur | Page séparée sur le port **8092**, nommée « Automatismes » ; s'ouvre sur deux onglets : graphes et tables de décision, programmes Logic-Mesh. Lien « 🧩 Automatismes » dans le menu de `daly-bms-server` (le serveur en service affiche encore « Règles de la maison » jusqu'à son prochain déploiement) |
| Appareils | Comme l'ajout d'un appareil dans Home Assistant : nom et lieu choisis dans la fiche de l'appareil ; ses composants sont les valeurs qu'il publie ; étages et pièces dans l'onglet « Lieux ». La fiche donne la chronologie du jour : courbes des séries de l'appareil (export du socle, pas de 60 s, une carte par unité, traits verticaux aux commandes, décisions et réglages, lien CSV) au-dessus des événements du collecteur ; un clic sur une courbe explique cet instant |
| Mot de passe | Non, pas pour le moment |
| Notifications | Bot Telegram existant |
| Objets protégés | Frigo 3 (`matter:8`) et P3 congélateur (`matter:25`) : jamais `off` ni `toggle` par un automatisme |
| Lieux | Comme Home Assistant : étages, pièces, extérieurs ; saisis par l'utilisateur |
| Passage en actif | Un automatisme à la fois, après observation, avec l'accord de l'utilisateur |
| Plus tard | Des points exclus du projet pourront y entrer quand il sera mûr |

## 3. État en place sur le Pi5

### 3.1 Service `home-rules`

| Élément | Emplacement |
|---|---|
| Unité | `/etc/systemd/system/home-rules.service` (= `contrib/home-rules/home-rules.service`) + `home-rules.service.d/telegram.conf` (`LoadCredential=telegram:/etc/home-rules/telegram.secret`) ; utilisateur système `home-rules` |
| Binaire | `/usr/local/bin/home-rules` (empreinte `ce7dd5b6f3278797…`, 1a859ef, installé le 31/12 : menu commun à jour, batteries, départs, compteurs et alarmes en cours mènent à l'application ; sauvegardes `*.bak-20261231-doublons` ; interface de 6b495d5, habillage et menu communs (`docs/PLAN-socle-supervision.md`, phase 7) ; comprend dd54125 : lampes et prises commandables d'après l'autorisation de la page Matter, départs du tableau commandables par daly-bms-server ; comprend f1bc971 : action « annoncer » de l'enceinte, entrée `texte` du bloc `Musique`, modèle « annonce à voix haute » ; avant : 267ed1b : objet `musique:enceinte`, blocs `Declencheur` et `Musique`, modèles musicaux ; avant : 02d38d9, installé le 27/12 08:22 UTC : bilan du soir, « décision inchangée » pour une décision republiée sans changement, écarts brefs et durables, `ecart` des blocs qui ne comparent pas ignoré ; avant : a1311a7, installé le 26/12 20:50 UTC depuis la conversation de la musique : page `/musique/` relayée vers santuario-musique, `[socle] musique` ; avant : e190fbf, installé le 26/12 17:14 UTC : historique des clés sans série des objets de la configuration, rejeu des programmes plus rapide et avertissement des plans partiels ; avant : 26e03ab : rejeu des programmes Logic-Mesh ; avant : 4597fe6 : traces des décisions reprises après un arrêt de moins de 10 min ; avant : 1da0c8e : `trace_id` dans chaque décision ; avant : 7ba704c : moyennes glissantes reprises au redémarrage, dernier document `Publication` publié au passage en actif ; avant : dff4df7 : une table n'est évaluée qu'une fois son programme chargé ; avant : 0baa853 : bloc `Publication` et `[publication] sujets`, objets sur les sujets Matter et BLE, `[[relais]]` ; avant : eb6c67d : programmes Logic-Mesh, phases 1 à 7, éditeur graphique des programmes F14 et F15, page « Automatismes » sur deux onglets, page « Appareils » avec noms choisis et onglet « Registre des points », bloc `Decision` et règles prioritaires, registre du socle avec les points de daly-bms-server et l'âge réel de leurs sources, export `/api/v1/socle/…`, blocs `Plan` et `Notification`, courbes sur 24 h, consignes publiées comme changements, modèles à copier, icônes dans la barre du socle, historique des états Matter et BLE, rejeu des graphes, brouillons de l'IA, pré-listes de la fenêtre « Nouveau » et besoins en direct, déclencheurs du soleil au bon jour, bilan du jour `/api/bilan` et verdict d'observation des brouillons), compilé sur le Pi5 (`~/emmc-rust`, sources `git archive` de `contrib/home-rules` et `crates/socle`), installé le 25/12 20:31 UTC ; migration de la base faite au démarrage (colonne `trace`, table `etats_blocs`) |
| Configuration | `/etc/home-rules/config.toml` = `config.example.toml` (sections `[[objets_mqtt]]` et `[mppt]` comprises, ajoutées en fin de fichier) + 18 objets de daly-bms-server et d'energy-manager en fin de fichier (`bms:1` à `3`, `et112:7` à `9`, 10 prises `tasmota:<id>`, `ats:chint`, `energie:bilan` ; identifiants Tasmota seulement sur le Pi, modèle dans `config.example.toml`) + `[lieu]` (repris de `energy_manager.open_meteo`) + `[telegram] fichier_secret = "/run/credentials/home-rules.service/telegram"` ; aucun secret dans ce fichier |
| Secret Telegram | `/etc/home-rules/telegram.secret` (root 0600 : `jeton`, `conversation`, recopiés de `alerts.telegram_*` de `/etc/daly-bms/config.toml`) ; validé par `getChat` |
| Données | `/var/lib/home-rules/` : `automatismes/*.json` (+ `corbeille/`), `lieux.json`, `series.json` (séries des prises Tasmota du registre, `tasmota_*{id}` : chauffe-eau id 6, climatisation id 1 et les 10 objets `tasmota:<id>`, 34 entrées), `home-rules.db` (journal, versions, variables, minuteries, état des blocs à mémoire), `historique.db` (états des objets Matter et BLE, clés sans série des objets de la configuration, appuis et plans reçus sur `santuario/plan/<appareil>` (objet `plan:<appareil>`, clé `plan`, tenus depuis le 26/12), 14 jours, pour le rejeu) |
| Éditeur | `/usr/local/share/home-rules/ui` (copie de `ui/dist`, lu à chaque requête ; éditeur graphique des programmes dans `ui/programmes/`) |
| Adresses | `http://192.168.1.141:8092/` (page « Automatismes »), `http://192.168.1.141:8092/programmes?id=<programme>` (éditeur de blocs des programmes, ouvert par le nom d'un programme dans l'onglet Programmes Logic-Mesh), `/api/…` ; MQTT `santuario/home-rules/status` et `…/stats` |
| Sauvegardes | On garde seulement la dernière par fichier (binaires de `/usr/local/bin`, `home-rules.db`, `lieux.json`, `series.json`, dossier `ui`), choix de l'utilisateur du 27/12 : `installer-binaire.sh` efface les plus anciennes une fois la nouvelle version vérifiée (service actif, empreinte, santé), sinon il les garde ; les sauvegardes de configuration de `/etc` sont toutes gardées. Retour de home-rules : `*.bak-20261231-doublons` (binaire, `home-rules.db`, `lieux.json`) ; dossier `ui` : `ui.bak-20261231-habillage`. `home-rules.db` est copiée par l'API de sauvegarde SQLite |

Garde-fous en place : objets commandables = lampes et prises autorisées dans la page Matter
(`control` publié par la passerelle), `musique:enceinte` et les départs du tableau (`tasmota:<id>`,
`shelly:1`) de la liste `proprietaire`, qui sert aussi de secours si la passerelle ne publie pas
l'autorisation. Un départ se commande par daly-bms-server (`[socle] historique`), `on` ou `off`
seulement ; une action de zone et les pré-listes ne le visent jamais. `proteges` =
`matter:8`, `matter:25`, `tasmota:1`, `tasmota:3`, `tasmota:4`, `tasmota:6`, `tasmota:8` (jamais coupés par un
automatisme ; 1 et 6 : climatiseurs et chauffe-eau, réglés par leurs programmes) ; débits 60 évaluations/min par automatisme, 20 commandes/min par objet,
120/min au total ; cascade 3. 40 objets connus (Matter, BLE, 8 objets MQTT et le MPPT global,
§ 3.5), `/api/sante` → `telegram: true`, `mqtt: true`,
`arme: true`. Décisions publiées (retenues) sur `santuario/home-rules/decision/lg:chauffe-eau`
et `…/toshiba:Shorai-31`, `-32`, `-33` (§ 5) : `energy-manager` applique celles des trois
Shorai (`toshiba_ac.pilotes` : les trois unités en `automatismes`, programmes actifs) et celle
du chauffe-eau (`water_heater.pilote` sur `automatismes` depuis le 25/12 09:01 UTC, programme actif).

Retour arrière complet : `sudo systemctl disable --now home-rules` (rien d'autre n'en dépend).

### 3.2 Automatismes

| Fichier (`id`) | État | Objets | Déclencheurs | Effet |
|---|---|---|---|---|
| `molette-b1-canal1` | **actif** | molette B1 `matter:27` canal 1 → Lumière Thiery `matter:2` | appui de bouton, canal 1 | ↻ +5 %/cran, ↺ −5 %/cran (1-100 %), appui = marche/arrêt |
| `bouton-chambre` | **actif** | BILRESA `matter:5` → `matter:2` | appui | bouton 1 marche/arrêt ; bouton 2 éteint les lampes de la pièce de la lampe (`zone = {{ objets.lampe.lieu }}`) |
| `bouilloire-programme` (A3) | **actif** (depuis le 23/12 08:33 UTC ; version 73) | bouilloire `matter:21` | programme : `power_w` au-dessus du curseur « Seuil de chauffe » (1000 W) tenu pendant le curseur « Délai avant coupure » (5 min, `OnDelayP`) et au-dessus du curseur « réglage puissance » (1300 W) à ce moment → `off` ; impulsion du curseur « Attente avant rallumage » (5 min, `OneShotP`) → `on` à sa fin ; affichages : graphe et valeur de la puissance, voyants « En chauffe », « Coupure demandée », « Attente du rallumage » | coupe la prise après 5 min de chauffe, la rallume 5 min plus tard (demande de l'utilisateur du 23/12 : le temps de revenir couper la bouilloire, sans cycle de chauffe inutile) ; coupe aussi si la puissance passe 1300 W plus tard sans redescendre sous 1000 W. Délai et impulsion repris après un redémarrage (état des blocs) |
| `bouilloire-arret` (ancien A3, graphe) | inactif | bouilloire `matter:21` | `power_w` > 1000 pendant 300 s ; minuterie `rallumer` | remplacé par `bouilloire-programme` : son déclencheur tenu garde la valeur du franchissement, son test « > 1300 W » portait donc sur le premier relevé au-dessus de 1000 W (sous 1300 W au début d'une chauffe : pas de coupure) ; gardé pour retour arrière |
| `lave-linge-fin` (A4, graphe) | **actif** depuis le 27/12 08:21 UTC (choix de l'utilisateur) | lave-linge `matter:3` | `power_w` > 50 ; `power_w` < 3 pendant 180 s | message de fin, en plus de celui de `lave-linge-programme` : deux messages par cycle, voulu (utilisateur, 27/12) |
| `lave-linge-programme` | **actif** (version 109) | lave-linge `matter:3` ; plan `santuario/plan/lave-linge` | programme continu | bloc `Plan` (fenêtre de départ conseillée), verrou « cycle en cours » (`FlipFlopP` : plus de 50 W ; moins de 3 W pendant 3 min, trois curseurs), table `lave-linge-conseil` version 60 : situation (cycle dans ou hors du créneau conseillé, départ conseillé, attente, pas de conseil) journalisée avec le texte du plan ; bloc `Notification` : « 🧺 Lave-linge : départ conseillé maintenant (créneau …). » à l'ouverture du créneau, machine à l'arrêt, au plus une fois par intervalle du curseur (12 h) ; bloc `Notification` « Fin de cycle » : « 🧺 Lave-linge : cycle terminé. » à la retombée du verrou (front descendant : 3 min sous 3 W après plus de 50 W) ; affichages : graphe et valeur de la puissance, voyants « Cycle en cours », « Créneau conseillé ouvert », « Départ conseillé maintenant » (créneau ouvert et machine à l'arrêt : blocs `Not` et `And`), situation, texte du plan ; conseil seulement, la prise n'est pas commandée |
| `lave-linge-conseil` | inactif (table de `lave-linge-programme`) | idem | — | 7 cas de test |
| `presence-sdb2` (A5) | **actif** | présence `matter:11`, éclairage SDB2 `matter:7` | `occupied` = true ; `occupied` = false pendant 900 s | allume si `illuminance_lx` < 30 (toujours vrai : capteur à 0 lx), éteint après 15 min sans présence, la nuit comprise (choix de l'utilisateur) |
| `surveillance-froid` (A6) | **actif** | Frigo 3 `matter:8`, P3 `matter:25` | `disponible` = false pendant 1800 s ; `power_w` < 1 pendant 7200 s | Telegram, jamais de commande |
| `chauffe-eau-programme` (prioritaire) | **actif** depuis le 25/12 09:01 UTC (version 124 depuis le 26/12) | SmartShunt, MultiPlus, irradiance, chauffe-eau LG, MPPT global ; plan `santuario/plan/chauffe-eau` | programme continu | bloc `Plan` (créneau du planificateur) et bloc `DecisionTable` → table `chauffe-eau-observation` version 123 : règle d'`energy-manager` (voulu ; écart avec la cible de ses propres règles, verrou compris, lue sur `santuario/em/water_heater/regle`), puis plan (hors créneau, HEAT_PUMP devient VACATION) ; journal : décision, raison, écart, texte du plan ; bloc `Decision` : décision publiée sur `…/decision/lg:chauffe-eau`, appliquée par `energy-manager` (garde-fous de sa règle gardés) ; bloc `Publication` : seuils des curseurs publiés, retenus, sur `santuario/em/water_heater/seuils`, appliqués par `energy-manager` à sa règle (`seuils_pilote = "automatismes"` depuis le 26/12 10:35 UTC) ; aucune action du programme ; curseurs SOC minimum, irradiance minimale, cuve chaude, entrée et maintien du TURBO, case « Suivre le plan » ; affichages : jauges SOC et cuve, irradiance, graphe SOC et cuve, voyants du plan, de l'écart et des seuils d'energy-manager identiques, mode publié, raison, note, texte des seuils d'energy-manager |
| `chauffe-eau-observation` (prioritaire) | inactif (table de `chauffe-eau-programme`) | idem | toutes les 300 s ; changement de `mode` du chauffe-eau | 22 cas de test (dont 5 avec le plan, 5 avec les réglages) ; réglages des curseurs du programme (entrée `reglage`), sinon 90 %, 200 W/m², 60 °C, 95 / 92 % ; sorties `seuils` (document publié pour energy-manager), `reglages_em` (curseurs égaux aux seuils en service d'energy-manager, lus dans `regle.seuils`) et `seuils_texte` ; seuils différents notés au journal ; donne aussi `mode_voulu` (décision publiée) en texte |
| `shorai-31-programme`, `shorai-32-programme`, `shorai-33-programme` (prioritaires) | **actif** (depuis le 25/12 : Shorai-33 08:26, Shorai-31 08:32, Shorai-32 08:36 UTC ; décision appliquée par `energy-manager`, garde-fous de sa règle gardés) | `clim` = l'unité, `autre1`/`autre2` = les deux autres, `budget` = `toshiba:budget` | programme continu | versions 74, 75, 76 ; table `shorai-decision` v67 → `DeadbandP` (relance, état repris au redémarrage) → même table, avec le bloc `Plan` (plan `santuario/plan/shorai`) : décision (action et réglages comme `energy-manager` ; pendant un créneau de préchauffage, consigne du curseur, 22 °C, dans un créneau de marche à consigne plus basse ; case « Préchauffage du plan »), comparaison avec son texte (journal : écart, consigne, décision, délestage ; note avec le texte du plan) ; bloc `Decision` : publiée sur `…/decision/toshiba:Shorai-3x` ; aucune action ; affichages : jauge et graphe de la température de régulation avec les seuils du créneau, voyants relance, préchauffage, écart, délestage, décision, puissance des trois Shorai sur 15 min (jauge et graphe) ; seuils et créneaux réglés sur la page Toshiba |
| `shorai-decision` (prioritaire) | inactif (table des trois programmes Shorai) | idem | — | 28 cas de test (dont 8 avec le plan) ; consigne de préchauffage et préchauffage suivi des curseurs du programme (entrée `reglage`), sinon 22 °C et oui ; sorties `t_regulee`, `seuil_bas`, `seuil_haut` pour les affichages |
| `toshiba-reglages-programme` | **actif** depuis le 26/12 09:07 UTC (version 115 ; seul auteur de la configuration des règles Toshiba, onglet « Règles » de la page Toshiba retiré) | `s31`, `s32`, `s33` = `toshiba:Shorai-31` à `33` (suspension reprise de la configuration retenue) | programme continu | saisies début et fin d'hiver, curseurs budget, démarrage sous, stabilisation, arrêt minimal, pilotage (liste) et priorité (curseur) de chaque unité → bloc `DecisionTable` → table `toshiba-reglages` version 113 → bloc `Publication` sur `santuario/toshiba_rules/config` ; affichages : voyant « Configuration conforme », contrôle, réglages en vigueur, remises ; journal : chaque publication avec l'écart (« publié sur santuario/toshiba_rules/config : /settle_min : 15 → 16 ») et chaque consigne avec son auteur |
| `toshiba-reglages` | inactif (table du programme `toshiba-reglages-programme`) | idem | — | 9 cas de test (configuration en service le 26/12 reproduite à l'identique) ; créneaux de Shorai-31, 32, 33 (une table par unité), composition au schéma d'energy-manager, mêmes contrôles ; sortie `config_publiee` nulle si non conforme |
| `toshiba-budget-programme` (prioritaire) | **actif** depuis le 26/12 10:06 UTC (version 122 ; décision appliquée par `energy-manager`, `budget_pilote = "automatismes"`) | `budget` = `toshiba:budget` | programme continu | bloc `DecisionTable` → table `toshiba-budget` version 116 → bloc `Decision` : `{delester, demarrer}` publiée sur `…/decision/toshiba:budget` ; journal : raison, écart et note de comparaison avec le choix d'energy-manager (`regle`) ; affichages : jauge et graphe de la moyenne 15 min avec le budget et le seuil de démarrage, puissance de l'unité extérieure, voyants « au-dessus du budget », « stabilisation en cours », « écart », décision, comparaison, mesure et réglages, état des unités ; budget et seuil réglés dans `toshiba-reglages-programme` |
| `deye-reglages-programme` | **actif** depuis le 26/12 11:21 UTC (version 127 ; réglages appliqués par `energy-manager`, `deye.reglages_pilote = "automatismes"` depuis 11:23 UTC) | `deye` = `deye:relais`, `onduleur` = `victron:inverter-rs`, `shelly` = `shelly:1` | programme continu | curseurs coupure au-dessus de (50,5 à 51,4 Hz), coupure immédiate (50,6 à 51,45 Hz), délai avant coupure (0 à 30 s), délai avant remise en marche (10 à 600 s), case coupure quand la batterie est pleine (MPPT) → bloc `DecisionTable` → table `deye-reglages` version 125 → bloc `Publication` sur `santuario/em/deye/reglages` ; affichages : voyants DEYE en marche, fréquence au-dessus du seuil, batterie pleine, réglages identiques, réglages dans les bornes ; textes des réglages d'energy-manager et de l'état des DEYE ; jauge et graphe 12 h de la fréquence AC-2, graphe de la puissance des DEYE ; journal : chaque publication avec l'écart et chaque consigne avec son auteur |
| `deye-reglages` | inactif (table du programme `deye-reglages-programme`) | idem | — | 11 cas de test ; curseurs (entrée `reglage`), sinon 51 / 51,3 Hz, 3 / 45 s, non ; bornes d'energy-manager (`valide` faux : rien publié) ; sorties `reglages` (document publié), `identiques` (curseurs égaux aux réglages en service lus dans `regle.reglages`), textes et voyants |
| `toshiba-budget` | inactif (table du programme `toshiba-budget-programme`) | idem | — | 16 cas de test ; entrées : valeur `regle_budget` de `toshiba:budget` (statut d'energy-manager lu avant ses commandes) et réglages publiés ; délestage de l'unité automatique en marche la moins prioritaire (jamais la plus prioritaire en marche) au-dessus du budget, stabilisé ; démarrage d'une seule unité, la plus prioritaire en attente, sous le seuil, stabilisé, mesure exploitable ; raison sans valeur mesurée |
| `shorai-31-observation`, `-32-`, `-33-`, `shorai-32-regulation` | inactif | idem | — | anciens graphes et ancienne table de Shorai-32, remplacés par les programmes ; gardés pour retour arrière |
| `presence-sdb3` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | Présence-sdb-3 `matter:16`, Lumière SDB3 `matter:18` | `occupied` = true ; `occupied` = false pendant 300 s | allume si `illuminance_lx` < 50, éteint |
| `molette-b2-canal1` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | molette B2 vert `matter:28` canal 1 → Éclairage SDB2 `matter:7` (aussi piloté par `presence-sdb2`) | appui de bouton, canal 1 | comme `molette-b1-canal1` |
| `molette-b3-canal1` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | molette B3 rouge `matter:29` canal 1 → Lumière Viviana `matter:6` | appui de bouton, canal 1 | comme `molette-b1-canal1` |
| `molette-b2-musique` | **actif** depuis le 27/12 (sur demande de l'utilisateur) | molette B2 vert `matter:28` canal 2 → `musique:enceinte` | appui de bouton, canal 2 | rotation = volume, appui = lecture ou pause, double appui = titre suivant, appui long = arrêt en douceur |
| `annonce-lave-linge`, `annonce-batterie` | **actif** depuis le 27/12 (sur demande de l'utilisateur) | `matter:3` ; `victron:smartshunt` → `musique:enceinte` | comme `lave-linge-fin` ; SOC < 25 % pendant 5 min, 08:00 | phrase dite par l'enceinte (`docs/PLAN-musique.md` § 13) |
| `veilleuse-nanoleaf` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | Nanoleaf L1 `matter:26` | coucher du soleil ; 23:30 | `brightness` 30 ; `off` |
| `piles-faibles` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | 10 détecteurs de présence (`matter:4`, `9` à `17`), 3 capteurs BLE | `battery_pct` < 15 ; `battery_low` = 1 | Telegram, au plus un par capteur et par jour (variable `pile_<rôle>`) |
| `chambre2-froid-nuit` (rédigé par l'IA) | **actif** depuis le 26/12 17:53 UTC (sur demande de l'utilisateur) | Temperature-32 `matter:30` | `temperature_c` < 12 ; 22:00 | Telegram entre 22:00 et 07:00, au plus un en 12 h (variable `dernier_message_ts`) |

A3 à A6, les tables et les programmes ci-dessus sont aussi dans `contrib/home-rules/exemples/`
avec leurs cas de test (38 fichiers dont 13 modèles, 193 tests sur 193 avec `home-rules verifier exemples/*.json`) ;
le service en a 31 (13 actifs, 6 en observation : les brouillons de l'IA, 12 inactifs ;
les brouillons ne sont pas dans `exemples/`). Une seule règle en service par
fonction (décision de l'utilisateur du 23/12) : pour la bouilloire, le chauffe-eau, les trois
Shorai et le lave-linge, le programme est gardé, le graphe passé inactif (table du programme
ou retour arrière).
Règles d'`energy-manager` reprises (décision de l'utilisateur du 23/12 : chauffe-eau LG et
Shorai seulement, règles d'`energy-manager` gardées en secours) : les programmes publient leur
décision ; `energy-manager` l'applique avec ses garde-fous (interrupteurs du chauffe-eau et des
Shorai sur `automatismes` depuis le 25/12, retour automatique à ses règles sans décision fraîche). Boutons et molette en actif : validés par
l'utilisateur ; une exécution et une commande par geste, évaluation 0,2 à 0,6 ms.

Passages en actif du 18/12, avec l'accord de l'utilisateur, sur le relevé de l'observation
(journal et historique de `daly-bms-server`) : A6 (aucun faux positif possible : Frigo 3
jamais sous 4,6 W, P3 jamais sous 1,9 W), A3 (`off` décidé 2 min après chacune des 2
chauffes), A5 (délai porté de 600 à 900 s : trous de détection de 586 et 716 s entre deux
présences). Message de fin du lave-linge (A4, repris par `lave-linge-programme`, mêmes
seuils) : premier cycle relevé le 25/12, « cycle terminé » noté une seule fois, 3 min après la
vraie fin (creux du programme de lavage à 7-8 W, au-dessus des 3 W ; un seuil plus haut
annoncerait la fin pendant ces creux).

### 3.3 Lieux

Identifiants : un étage ou un extérieur prend son nom (`jardin-4`), une pièce d'un étage
`<étage>-<nom>` (`etage-3-cuisine`). Ils ne changent plus ensuite, sauf par « Recalculer les
identifiants » dans l'onglet Lieux de la page Appareils. Aucun graphe ne les écrit en dur.

| Étage (niveau) | Pièces |
|---|---|
| `cantina` (0) | `cantina-sejour` |
| `etage-1` (1) | `etage-1-sejour`, `etage-1-salle-de-bain` |
| `etage-2` (2) | `etage-2-cuisine`, `etage-2-salle-de-bain`, `etage-2-chambre` |
| `etage-3` (3) | `etage-3-cuisine`, `etage-3-salle-de-bain`, `etage-3-chambre-1`, `etage-3-chambre-2`, `etage-3-couloir` |
| `etage-4` (4) | `etage-4-cuisine`, `etage-4-salle-de-bain`, `etage-4-chambre-1`, `etage-4-chambre-2`, `etage-4-technique` |
| Extérieurs | `jardin-2`, `jardin-3`, `jardin-4`, `escalier-1`, `escalier-2`, `escalier-3`, et `etage-4-terrasse` (garde son étage) |

16 objets rangés (par l'utilisateur), dont Lumière Thiery `matter:2` et le bouton BILRESA
`matter:5` dans `etage-3-chambre-1`, l'éclairage SDB2 `matter:7` et sa présence `matter:11`
dans `etage-2-salle-de-bain`. Les autres objets restent à ranger par l'utilisateur.

### 3.4 Éditeur (`contrib/home-rules/ui`)

Vite 8, React 18.3, TypeScript 5.9, `@gorules/jdm-editor` 1.52.0, Monaco chargé localement.

| Page (`#/…`) | Contenu |
|---|---|
| `automatismes` | Page d'ouverture, deux onglets (`?onglet=graphes` ou `programmes`, dernier ouvert gardé pendant la session). Graphes et tables de décision : le nom ouvre l'éditeur de graphe ; création depuis un modèle (`ui/src/modeles.ts` : vide, bouton → marche/arrêt avec toutes les touches ou une touche 1 à 5, molette → lampe avec son canal, présence → lampe ; objets choisis à la création). Programmes Logic-Mesh : le nom ouvre l'éditeur de blocs (`/programmes?id=`), ⚙ les réglages (`#/automatisme/<id>`) ; « Nouveau programme » en crée un, vide ou depuis un modèle (présence → lampe, tiré de `exemples/modele-presence-lampe.json` : curseurs « Allumer sous » et « Éteindre après », case « Seulement s'il fait sombre », voyants), en observation, et ouvre l'éditeur de blocs. Pour un autre bouton, une autre touche ou une autre prise : dupliquer, puis changer les objets. Communs : recherche (plusieurs mots, sans accents : nom, identifiant, description, rôles, objets, déclencheurs), filtres état, genre des objets et lieu, « Relire », compteur « N sur M », filtres gardés pendant la session ; état (inactif/observation/actif, confirmation avant actif), rôles, activité ; duplication ; corbeille |
| `automatisme/<id>` | Onglets Graphe (palette « Maison » de 5 nœuds, panneau Objets, simulateur sur `/api/simuler`), Rôles et déclencheurs, Tests, Versions (comparaison), Journal, JSON |
| `appareils` | Liste des appareils (lieu, état lisible, nombre de composants, disponibilité, pilotage, nombre d'automatismes qui l'utilisent ; filtres genre et lieu ; appareils sans lieu signalés). Fiche (`?appareil=<id>`) : nom choisi (vide : nom de la passerelle), lieu avec création d'une pièce sur place, composants et leurs valeurs, automatismes qui l'utilisent (rôle), état brut. `#/objets` y mène |
| `appareils/lieux` | Étages, pièces, extérieurs, appareils par étage et par pièce (un clic ouvre la fiche), appareils sans lieu, « Recalculer les identifiants ». `#/lieux` y mène |
| `journal` | Exécutions, filtre, détails (entrée, trace, actions et décisions) |

### 3.5 Objets en lecture seule tirés de MQTT

Décrits dans la configuration, sans code propre à chaque appareil (`src/sources.rs`) :
`[[objets_mqtt]]` associe une clé à un sujet (`+` admis, `sujet#/pointeur` pour une partie
d'un JSON, clé `"*"` pour fusionner un objet JSON, `{"value": x}` de Venus ramené à `x`),
`disponibilite` (sujet `online`/`Online`), `moyennes` (fenêtres en s, `<clé>_moy_<N>s`,
pondérées par le temps, nulles tant que la fenêtre n'est pas couverte à 90 % ; séries écrites
dans `moyennes.json` du dossier de données à l'arrêt du service et reprises au démarrage si
l'arrêt est plus court que la fenêtre, le temps d'arrêt ne comptant pas ; le même fichier garde
les traces des dernières décisions, reprises si l'arrêt a duré moins de 10 min). Les sujets des
passerelles Matter et BLE sont admis (température de pièce des Shorai lue sur Temperature-31
et Temperature-32 : `santuario/matter/node/<n>/state#/values/temperature_c`). `[mppt]` réunit
les chargeurs Victron en un objet. Aucun n'est commandable (famille non Matter).

`[[relais]]` (`objet`, `cle`, `sujet`) republie une valeur numérique d'objet, retenue, sur un
sujet MQTT, à chaque relevé de l'objet et au plus une fois par minute si elle ne change pas ;
sujets des passerelles et de home-rules refusés. En service : Temperature-31 →
`santuario/toshiba_rules/room/Shorai-31`, Temperature-32 → `…/Shorai-32` (energy-manager,
daly-bms-server).

`[publication] sujets` : sujets où un bloc `Publication` peut publier (mêmes refus que les
relais, et jamais le sujet d'un relais) ; ces sujets sont aussi suivis (document retenu).

| Objet | Valeurs principales |
|---|---|
| `victron:smartshunt` (batterie 274) | `soc_pct`, `power_w`, `current_a`, `voltage_v`, `time_to_go_s`, `power_w_moy_60s`, `power_w_moy_300s` |
| `victron:multiplus` (VE.Bus 276) | `ignore_ac_in` (0 = réseau connecté) |
| `capteur:irradiance` (PRALRAN) | `irradiance_wm2`, `irradiance_wm2_moy_300s` |
| `lg:chauffe-eau` | `mode` (0 VACATION, 1 HEAT_PUMP, 2 TURBO, relu par `energy-manager`), `temp_c`, `cible_c`, `power_w` (Tongou « LG »), `relais`, `energie_jour_kwh`, `regle` (état de la règle d'energy-manager, seuils en service compris) |
| `victron:mppt` (MPPT global : 273, 288 à 292) | `pv_w`, `rendement_jour_kwh`, `nb`, `nb_frais` (< 90 s), `bridees`, `suivi_mpp`, `pleins`, `chargeurs[]`, `pv_w_moy_300s` |
| `toshiba:Shorai-31`, `-32`, `-33` | état de l'unité, `regle` (statut de la règle d'hiver), `reglage` (créneaux, priorité, mode), `temp_piece_c` |
| `toshiba:budget` | `power_w` (unité extérieure), `power_w_moy_900s`, `moy15_regle_w`, `budget_w`, `saison`, `regle_budget` (budget du statut d'energy-manager, depuis le 26/12)… |
| `deye:relais` | `regle` (état de la règle de coupure d'energy-manager : relais voulu, conditions de coupure, réglages en service et leur source) |
| `victron:inverter-rs` (réseau AC-2) | `frequence_hz`, `power_w` |

En service depuis le 18/12 11:04 (validé d'abord sur l'instance d'essai : valeurs réelles,
simulation de `chauffe-eau-observation` correcte, note comprise).

### 3.6 Autour du service

- `daly-bms-server` (`crates/daly-bms-server/templates/base.html`) : entrée « 🧩 Règles de
  la maison » du menu Principal, adresse posée en JavaScript (même hôte, port 8092) ;
  déployée et vérifiée.
- `/etc/daly-bms/config.toml` : 640 `pi5compute:dalybms` (lu par `daly-bms`, utilisateur
  `dalybms`, et `energy-manager`, utilisateur `pi5compute`) ; ses copies `config.toml.*` et
  l'ancien `Config.toml` : 600 root.
- Instance d'essai des programmes : `~/emmc-rust/essai/` sur l'eMMC, port 8093, `client_id`
  `home-rules-essai`, préfixe `santuario/home-rules-essai`, passerelle injoignable
  (`127.0.0.1:9`), objets en lecture seule de la production, sans Telegram,
  `proprietaire = ["matter:21"]` (vide pour `test.mjs`, voir le README du banc) ; arrêtée (à
  relancer pour les bancs) ; `~/emmc-rust/essai/essai.sh demarrer|arreter|etat`
  (arrêt par SIGTERM : l'état des blocs est enregistré) ; journal
  `~/emmc-rust/essai/service.log` ; tests `~/emmc-rust/tester.sh`, installation
  `~/emmc-rust/installer-prod.sh` (sauvegardes, PID avant et après). Chaîne
  Rust 1.94.1 dans `~/emmc-rust/{rustup,cargo}`, compilation `~/emmc-rust/compiler.sh`
  (sources `~/emmc-rust/src` par `git archive`, cible `~/emmc-rust/target`, `nice 15 -j 3`,
  ≈ 12 min à froid, ≈ 4 min après modification) ; à retirer (`rm -rf ~/emmc-rust`) une fois la
  chaîne remise sur le NVMe. L'ancienne instance du banc (`/mnt/nvme/pi5-home/home-rules/essai/`)
  est sur l'ancien NVMe ; sa configuration `config.toml.ancien-17-12` reprend le `client_id`
  du service : ne jamais la relancer.

## 4. Code

`contrib/home-rules/src/` :

| Fichier | Rôle |
|---|---|
| `main.rs` | service ; `home-rules verifier FICHIER.json…` (hors ligne : structure, graphe, tests) ; `home-rules mesurer FICHIER.json [N]` |
| `config.rs` | configuration (exemple : `config.example.toml`) |
| `objets.rs` | catalogue : états Matter (`santuario/matter/node/<id>/state`) et BLE (`santuario/ble/<id>/state`) ; appuis normalisés (molette : `canal`, `geste`, `crans`) |
| `lieux.rs` | étages, zones (`piece`/`exterieur`), affectations, noms choisis des appareils ; `lieux.json` |
| `automatisme.rs` | format (JDM + clé `santuario`), validation (Function et sous-graphes refusés), comparaison des tests |
| `moteur.rs` | zen-engine 2.1.8 sur un thread dédié ; nœuds personnalisés `appareil.commande`, `appareil.etat`, `minuterie`, `variable`, `notification` (effets relevés dans la trace) |
| `programme.rs` | programmes Logic-Mesh 2.1.1 sur le thread `moteur-lm` (un moteur par programme) ; blocs `santuario` : `Entree`, `Plan`, `Action`, `Notification` (remise au service : `Message::Notification`), `Declencheur`, `Musique`, `Decision`, `Publication` (`Message::Publication`, document comparé au document retenu dans `runtime.rs`), `OnDelayP`, `OffDelayP`, `OneShotP`, `IntegratorP`, `DeadbandP`, `FlipFlopP` (état enregistré, rendu au chargement), `DecisionTable` (requête au thread de `moteur.rs`, jamais attendue dans le moteur ; évaluée seulement une fois le programme chargé, ses broches fixes écrites), affichages et commandes (`mod ui`, consignes : `ecrire_consigne`, `verifier_consigne`) ; analyse (blocs admis : `admis`, `BLOCS_CORE_ECARTES`), préparation (rôles résolus, entrées reliées vidées, valeur de départ des commandes) |
| `runtime.rs` | déclencheurs, contexte, garde-fous, envoi, journal, requêtes de l'API ; tests comparés à la sortie et aux effets |
| `executeur.rs` | commandes Matter par l'API de `matter-gateway` (:8091) ; Telegram |
| `journal.rs` | SQLite : exécutions (avec la trace des tables), versions, variables, minuteries, état des blocs à mémoire (`etats_blocs`) |
| `api.rs` | API :8092 et fichiers de l'éditeur |
| `soleil.rs` | lever et coucher du soleil |
| `sources.rs` | objets MQTT de la configuration, moyennes glissantes, MPPT global |
| `historique.rs` | `historique.db` (SQLite, WAL) : états des objets Matter et BLE, et clés des objets de la configuration que le registre décrit sans série de daly-bms-server (moyennes glissantes exclues ; liste recalculée à chaque clé nouvelle et chaque heure avec `series.json`) (changement au-delà d'un seuil par clé : puissance 5 % ou 2 W, température 0,2 °C, lux 10 %, autonomie 5 % ou 60 s… ; valeur rafraîchie toutes les 15 min ; identité, RSSI et compteurs ignorés) et appuis de boutons ; écrit chaque seconde, purgé chaque heure (`[donnees] jours_historique`, 14 jours ; la dernière valeur de chaque clé est gardée) |
| `rejeu.rs` | rejeu d'un graphe sur 14 jours au plus, hors de la tâche du runtime (un à la fois, moteur partagé) : états de `historique.db` et séries de daly-bms-server (`query_range`), appuis, heures, soleil, intervalles, minuteries, attentes `pendant_s`, modes d'exécution, garde-fou de débit ; décision de chaque action (envoyée, refusée : objet protégé, non commandable, hors des rôles) ; collecte des données, partagée avec le rejeu des programmes |
| `rejeu_programme.rs` | rejeu d'un programme Logic-Mesh dans le processus `home-rules rejeu-programme` (horloge virtuelle) : travail préparé par le service, exécution, résultat |

95 tests unitaires et 2 d'intégration (`cargo test --release` ; `tests/rejeu_programme.rs` : un programme rejoué par le binaire à l'heure virtuelle, délais et moyenne glissante aux minutes attendues, et sept jours), dont `exemple_bouilloire_comme_a3` (le fichier d'exemple livré, délais
raccourcis), `donnee_absente_sans_action` (comparaison inconnue, délai non
parti, sur un objet jamais reçu), un programme bout à bout sur `moteur-lm` ;
`table_comme_le_graphe_seul` (les 126 cas de test des neuf tables d'exemple : chauffe-eau, trois
Shorai, décision Shorai, conseil du lave-linge, réglages et budget Toshiba, réglages DEYE, rejoués par un bloc
`DecisionTable`, sorties identiques à l'attendu et au graphe seul) ;
`reprise_apres_redemarrage` (délai, verrou, hystérésis et intégrale rechargés avec leur état,
comparés à un témoin chargé sans état). `ui/src/` : `pages/`
(Automatismes, Editeur, Appareils, Lieux, Journal), `editeur/` (Graphe, noeuds, Parametres,
Tests, Versions, JsonBrut, Programme), `composants/`,
`modeles.ts`, `etat.ts` (résumé lisible d'un état), `api.ts`, `types.ts`. `editeur-programmes/` : éditeur graphique des
programmes (F14 et F15, d'après l'éditeur de Logic-Mesh, BSD-3), servi sous `/programmes`
(`docs/PLAN-F14-editeur-graphique.md`). Bancs : `scripts/home-rules-page-bench/test.mjs`
(49 vérifications) et `programmes.mjs` (93 à 98), contre l'instance d'essai ; refusent le
port 8092.

## 5. Contrat des graphes et API

Entrée d'un graphe :
- `declencheur` : `type`, `objet` (rôle), `objet_id`, puis selon le type : `bouton`, `canal`,
  `geste`, `evenement`, `appuis`, `crans` ; `cle`, `valeur`, `avant` ; `id` d'une minuterie ;
  `cause` si une commande d'un autre automatisme l'a provoqué ;
- `maintenant` (`iso`, `date`, `heure`, `minute`, `jour` 1-7, `ts`), `soleil` (`jour`,
  `lever`, `coucher`) ;
- `objets` : rôle → valeurs de la passerelle (objets MQTT : leurs clés, § 3.5) + `id`, `nom`,
  `genre`, `disponible`, `age_s`, `lieu`, `etage` ;
- `variables` (de l'automatisme), `maison` (partagées), `automatisme`.

Sortie : `actions` (`objet` ou `zone` + `genre`, `action`, `valeur`, `forcer`),
`minuteries` (`id`, `dans_s`), `annuler_minuteries`, `variables`, `maison`,
`notifications`, `note` ; les nœuds personnalisés ajoutent leurs effets. Actions : lampes
`on`, `off`, `toggle`, `brightness` (1-100), `color_temp` (K), `color` (`teinte`,
`saturation`) ; prises `on`, `off`, `toggle`. Seul Matter est pilotable.

Déclencheurs (`santuario.declencheurs`) : `evenement` (`objet`, `canal`, `bouton`, `geste`,
`evenements` ; par défaut gestes terminés), `etat` (`objet`, `cle`, `egal` / `au_dessus` /
`en_dessous`, `pendant_s` ; déclenche au passage de faux à vrai), `heure` (`a` HH:MM,
`jours`), `soleil` (`lever`/`coucher`, `decalage_min`), `intervalle` (`secondes`).
`execution` : `file`, `unique` ou `redemarrer`.

**Programmes Logic-Mesh** (au lieu de `nodes`/`edges`, une clé `programme` au format de
Logic-Mesh 2.1.1 : `version`, `blocks` (UUID → `name`, `lib`, `label`, `inputs`), `links`).
Un programme tourne en continu : pas de `declencheurs` ni (pour l'instant) de `tests`. Blocs
admis (F15) : tous les blocs `core` sauf `ExternalIn`, `ExternalOut`, `Request`, `OnDelay`,
`OffDelay`, `OneShot`, `Integrator`, `Deadband`, `FlipFlop` (les blocs `core` à mémoire
repartent de zéro au rechargement ; heure réelle pour `Schedule`, `Sun`, `Calendar`, `Now`) ;
les six comparaisons sont exécutées par des équivalents `santuario` de mêmes noms et
broches, substitués au chargement, dont la sortie reste inconnue tant qu'une entrée est
inconnue — les blocs d'origine rendent alors vrai pour `>`, `>=` et `!=`) et `santuario` : `Entree` (`objet` rôle fixe, `cle`, `age_max_s` → `valeur`,
`texte`, `age_s`, `valide`), `Plan` (`appareil` fixe, `age_max_s` → `marche`, `valeur`,
`texte`, `prochain_s`, `age_s`, `valide`), `Action` (`declencher`, `front` `montant`/`descendant`,
`objet` rôle fixe, `action`, `valeur`, `forcer` → `envois`), `Notification` (`declencher`,
`front`, `message`, `intervalle_min_s` → `envois`), affichages `Display`, `Label`,
`Led`, `Gauge`, `Bar`, `Chart`, `MultiChart` (`in`, `in1`…`in3` → `out` ; `Chart` et
`MultiChart` gardent 24 h de points en mémoire, un par changement, au plus un toutes les 10 s,
perdus au redémarrage du service), commandes `Slider`,
`Input`, `Checkbox`, `Button`, `ComboBox`, `Table` (→ `out` ; consigne de l'éditeur, valeur
de départ dans `editor.widget.config.value`), `OnDelayP`, `OffDelayP`
(`delay` ms), `OneShotP` (`width` ms) (durée inconnue, par exemple reliée à un curseur pas
encore lu : jamais écoulée, l'impulsion en cours continue), `IntegratorP` (`in`, `reset` → `out`, unité de `in` ×
s), `DeadbandP` (`in`, `high`, `low` → `out`), `FlipFlopP` (`set`, `reset` → `out`). Une action de
programme suit le même chemin qu'une action de graphe (garde-fous, observation, journal ;
déclencheur `{type: programme, bloc, front}`) ; un passage d'« inconnu » à « vrai » n'est pas
un front. Un changement d'état ne recharge pas le programme ; un changement du programme ou
des rôles le recharge. Un programme **actif** est refusé à l'enregistrement (et un passage en
actif aussi) si une entrée sans laquelle la sortie resterait inconnue n'est ni reliée ni
fixée : `in1`/`in2` des comparaisons, de `And`, `Or`, `Xor` ; `in` de `Not` ; `in` et
`delay`/`width` d'`OnDelayP`, `OffDelayP`, `OneShotP` ; `in`, `high`, `low` de `DeadbandP` ;
`declencher` d'`Action` ; `declencher` et `message` de `Notification`. Un brouillon en observation ou inactif s'enregistre. Un bloc (UUID) n'appartient qu'à un programme. Exemples :
`exemples/bouilloire-programme.json` (A3 en blocs, avec sa condition « plus de 1300 W » ;
écart connu dans sa description) et `exemples/chauffe-eau-programme.json` (table du
chauffe-eau dans un bloc `DecisionTable` ; `version` = identifiant de version de
`chauffe-eau-observation` sur l'instance) ; `exemples/shorai-32-programme.json` avec sa table
`exemples/shorai-32-regulation.json` (inactive seule ; 12 tests) : table → bande d'hystérésis
du créneau (température changée de signe : `bande_entree` = −t, `bande_haut` = 0,01 − seuil
bas, `bande_bas` = −seuil haut, hors régulation −1000 / 1000 / −999) → `DeadbandP` (relance
sous le seuil bas, tenue jusqu'au seuil haut, état enregistré) → même table avec la relance
(entrée `relance`) : consigne, préréglage, délestage, écart avec energy-manager. Elle
remplace la variable `relance` de `shorai-32-observation` par l'état du bloc.

**État des blocs à mémoire** (`OnDelayP`, `OffDelayP`, `OneShotP`, `IntegratorP`, `DeadbandP`,
`FlipFlopP`, le dernier état de `declencher` d'`Action`, et celui de `Notification` avec l'heure
de sa dernière notification) : enregistré dans `home-rules.db`
(table `etats_blocs`, une ligne par bloc avec l'empreinte du programme) dans la seconde qui
suit chaque changement, une fois par minute pour une intégrale, et en entier à l'arrêt du
service ; rendu au chargement suivant du programme s'il a la même empreinte. Les horodatages
sont des échéances UTC : un délai en cours au redémarrage échoit à l'heure prévue (ou dès la
reprise si elle est passée) ; verrou, hystérésis et intégrale reprennent leur valeur dès le
chargement ; la durée de l'arrêt n'est pas intégrée. Une entrée inconnue ne change jamais
l'état. L'état est effacé quand le programme est supprimé, passe inactif, est suspendu ou
modifié (seul un redémarrage du service le conserve). `Action` ne compare rien pendant les
10 s qui suivent le chargement ni tant que les déclencheurs ne sont pas armés ; ensuite,
l'état courant de `declencher` est comparé à celui d'avant le redémarrage, et un front survenu
entre-temps (délai échu, impulsion finie) est envoyé une fois.

**Bloc `DecisionTable`** : évalue une version figée d'un graphe de home-rules (la table,
éditée dans l'éditeur JDM) et pose ses résultats sur des broches. Broches fixes (non
reliables) :
- `table` : identifiant du graphe ; `version` : numéro de version (`GET
  /api/automatismes/{id}/versions`) ; modifier la table ne change pas ce que le programme
  évalue tant que `version` n'est pas changé ;
- `objets` : rôles du programme séparés par des virgules (`batterie, chauffe_eau`), passés à
  la table sous `objets.<rôle>` avec les valeurs du catalogue (même forme que pour un graphe ;
  un objet absent : `{id, disponible: false, inconnu: true}`) ;
- `contexte` : objet JSON fusionné au premier niveau de l'entrée ;
- `entrees` : jusqu'à 16 chemins pointés, un par broche `in0`…`in15` (`objets.batterie.soc_pct`,
  `seuil`) ; une broche reliée exige son chemin ;
- `sorties` : 1 à 8 chemins dans la sortie de la table → `out0`…`out7` (tableaux et objets en
  texte JSON) ; `ok` est faux tant qu'une broche reliée est vide ou que l'évaluation échoue ;
- `journal` : chemins de la sortie dont le changement écrit une entrée au journal (vide : ceux
  de `sorties`) ; y laisser une valeur qui varie sans cesse (moyenne, puissance) donne une
  entrée par minute.

Entrée de la table : celle d'un graphe (`declencheur` `{type: programme}`, `maintenant`,
`soleil`, `objets`), avec `variables` et `maison` vides et `automatisme` = la table
elle-même. Évaluation à chaque changement des entrées (heure et âges exclus) et toutes les
10 s. Les effets de la table (actions, minuteries, variables, notifications) sont ignorés :
seuls les blocs `Action` et `Notification` agissent. Journal : une entrée quand les valeurs suivies
(`journal`) ou l'erreur changent, au plus une par minute et par bloc (un changement plus
rapproché est écrit à l'évaluation suivante, avec les valeurs de ce moment), déclencheur
`{type: table, bloc, table, version}`, avec l'entrée, la sortie, la trace (nœuds dans
l'ordre : `nom`, `ordre`, `duree`, `donnees`) et la durée ; rien tant que les déclencheurs
ne sont pas armés ni quand le programme est inactif. Une table introuvable, une version
absente ou qui n'est pas un graphe empêche le chargement du programme (`erreur_chargement` à
l'enregistrement).

**Bloc `Decision`** (règles reprises d'`energy-manager`) : `appareil` (rôle ou identifiant,
fixe, lettres, chiffres et `:_.-`), `valeur` (texte, nombre, ou objet JSON écrit en texte
comme une sortie de `DecisionTable`), `raison` (texte), `valide` (faux → rien n'est publié) →
`publications`. Le service publie, retenu, QoS 1, sur `<prefixe>/decision/<appareil>`
(`santuario/home-rules/decision/lg:chauffe-eau`, `…/toshiba:Shorai-31`) :
`{appareil, valeur, raison, automatisme, etat, ts, periode_s: 60, trace_id}` — `etat` = celui
de l'automatisme (`observation` ou `actif`), `ts` en ms Unix, `trace_id` = `hr-<ts>-<n>`,
nouveau quand la valeur change, repris aux rappels (energy-manager le reprend dans ses
événements de décision et de commande Toshiba) ; à chaque changement de valeur ou
de raison (une entrée au journal, déclencheur `{type: decision, appareil}`) et toutes les 60 s
sinon. Rien d'un programme inactif ou suspendu, ni d'une valeur inconnue : sans décision
fraîche, `energy-manager` garde ses propres règles. Valeurs : chauffe-eau `VACATION`,
`HEAT_PUMP` ou `TURBO` ; Shorai `{action: on|off|free, mode, preset, power_level,
target_temp, fan}` (réglages absents = non imposés, `free` hors saison ou sans créneau,
préréglage après relance). Suspension, mode manuel, délestage, démarrages échelonnés, durée
minimale entre deux bascules de régulation, préparation et garde-fous du chauffe-eau
(coupure rapide, verrou, grâce au démarrage) restent chez `energy-manager`. Chauffe-eau :
`energy-manager` applique la décision si son interrupteur `water_heater.pilote` vaut
`automatismes`, si `etat` = `actif` et si elle a au plus 180 s ; sinon ses propres règles
(retour automatique, docs/app-energy-manager.md § 4.4). Shorai : `energy-manager` applique la
décision d'une unité mise en `automatismes` dans `toshiba_ac.pilotes`, si `etat` = `actif` et si
elle a au plus 180 s, à la place de son créneau (garde-fous de la règle gardés) ; sinon son
créneau (retour automatique, toshiba-mise-en-service-shorai.md § 8.2).

**Bloc `Publication`** (phase 9 du socle) : `sujet` (fixe, sans joker), `valeur` (objet JSON
écrit en texte, comme une sortie de `DecisionTable` ; nul ou autre chose qu'un objet → rien),
`valide` (faux → rien) → `publications`. Remis au service à chaque changement et toutes les
60 s. Le service n'accepte que les sujets de `[publication] sujets` (autre sujet : une entrée
au journal et une alerte, rien publié). Il s'abonne à ces sujets et garde le document retenu
de chacun. Il compare après normalisation : entiers sans décimale (`900.0` = `900`), clés
nulles retirées (nul = absent), ordre des tableaux gardé. Programme actif : publication
retenue, QoS 1, seulement si le document diffère (une entrée au journal avec l'écart).
Observation : rien publié ; une entrée au journal à chaque changement de constat (« identique
au document retenu » ou « observation : écart … »). Inactif ou suspendu : rien. En place :
`toshiba-reglages-programme` → `santuario/toshiba_rules/config` (configuration des règles
Toshiba lue par energy-manager et daly-bms-server), composée par la table `toshiba-reglages`
(créneaux des trois unités, une table par unité ; saison, budget, délais, pilotage et priorité
depuis les curseurs et listes du programme ; contrôles d'energy-manager : une configuration
non conforme donne `config_publiee` nul, donc rien publié) ; `chauffe-eau-programme` →
`santuario/em/water_heater/seuils` (cinq seuils des curseurs, table `chauffe-eau-observation`,
suivis par energy-manager) ; `deye-reglages-programme` → `santuario/em/deye/reglages` (cinq
réglages de la coupure DEYE, table `deye-reglages`, suivis par energy-manager). Passage
d'observation à actif : le dernier document du bloc (s'il a moins de deux rappels) est publié
aussitôt.

**Bloc `Plan`** (phase 6 du socle) : lit le plan d'un appareil publié par le planificateur,
retenu, sur `santuario/plan/<appareil>` (schéma `santuario.plan.appareil/1` :
`{appareil, emis_ts, pas_s, debut_ts, fin_ts, creneaux: [{debut_ts, fin_ts, puissance_w,
ecretage_evite_wh}], …}`, secondes Unix, créneaux `[debut_ts, fin_ts[`) ; le service s'abonne
à `santuario/plan/+` (sauf `prevision` et `energie`), un message vide, illisible ou d'un autre
schéma efface le plan. Broches : `appareil` (fixe, lettres, chiffres et `_.-`), `age_max_s`
(défaut 3 600 s) → `marche` (instant dans un créneau), `valeur` (puissance du créneau, 0
dehors), `texte` (`créneau 12:15–14:00`, `hors créneau, prochain à 15:00`, `hors créneau,
aucun autre prévu`, `plan absent`, `plan illisible`, `plan trop vieux`, `hors de l'horizon du
plan` ; heures locales), `prochain_s` (0 dans un créneau, inconnu s'il n'y en a plus),
`age_s` (depuis `emis_ts`), `valide` (plan présent, assez récent, instant dans l'horizon).
Hors validité, `marche` et `valide` sont faux : l'automatisme revient à ses seuils. Relu toutes
les secondes. Sujets publiés aujourd'hui : `santuario/plan/chauffe-eau` (créneaux de chauffe,
placés selon les seuils de la règle ; un jour sans chauffe possible dans le plan a un créneau
`libre` sur toute sa fenêtre, où la règle seule décide),
`santuario/plan/lave-linge` (`nature = "depart"` : les créneaux sont des fenêtres de départ
conseillées, `marche` = bon moment pour lancer un cycle) et `santuario/plan/shorai`
(`nature = "prechauffage"` : créneaux de préchauffage des Shorai, au plus un par jour ; un
préchauffage commencé reste dans le plan jusqu'à sa fin, PLAN-socle-supervision.md § Shorai).

**Bloc `Declencheur`** : transmet à un programme les `declencheurs` de sa section `santuario`
(mêmes types que pour un graphe) ; impulsion d'une seconde, avec le type, le geste, les crans et la
valeur ; filtre facultatif. Un programme actif qui a des déclencheurs sans ce bloc est refusé.

**Bloc `Musique`** : ordre à l'enceinte sur un front de `declencher` : `objet`, `action`, `liste`,
`volume`, `duree_min`. `musique:enceinte` doit être dans `[controle] proprietaire`. Voir
PLAN-musique § 13.

**Bloc `Notification`** : sur un front de `declencher` (`front` `montant` par défaut ou
`descendant` ; un passage d'« inconnu » n'est pas un front), remet `message` au service, lu
après 200 ms au plus (les autres sorties d'une table arrivent une à une) ; message vide ou
absent : rien ; `intervalle_min_s` : pas de nouvelle notification avant ce délai. Le service
l'envoie sur Telegram si le programme est actif ; en observation, le journal la note
(`{notification, decision: observation}`), déclencheur `{type: programme, bloc, front}` ;
comptée dans la limite d'évaluations par minute. Dernier état de `declencher` et heure du
dernier envoi repris au redémarrage : pas de renvoi.

**Règle prioritaire** (`santuario.prioritaire: true`, règles d'énergie) : en tête de la liste
avec l'étiquette « prioritaire » ; confirmation avant tout changement d'état et avant tout
enregistrement (deux éditeurs) ; alerte (journal du service et Telegram), au plus une par
30 min et par sujet, quand elle ne se charge pas, que son évaluation ou sa table échoue,
qu'elle est suspendue, ou qu'un de ses blocs `Decision` n'a rien publié depuis 5 min (10 min
après un chargement ; puis « décision rétablie ») ; rien pour une règle inactive.

Noms choisis : `lieux.json` porte `noms` (appareil → nom, 80 caractères au plus) ; ce nom
remplace celui de la passerelle partout (`nom` de `/api/objets`, de l'état lu par les graphes
et les programmes) ; `/api/objets` garde le nom d'origine dans `nom_source`.

API :8092 : `GET /api/sante`, `/api/objets`, `/api/lieux` (+ `PUT`), `/api/automatismes`
(+ `POST`, **409** si l'identifiant existe), `/api/automatismes/{id}` (+ `PUT`, `DELETE` →
corbeille), `POST /api/automatismes/{id}/etat`, `GET /api/automatismes/{id}/direct`
(programme tel qu'il tourne, valeurs des broches ; 409 s'il n'est pas chargé),
`PUT /api/automatismes/{id}/consignes/{bloc}` `{valeur}` (consigne d'un bloc de commande du
programme en service, gardée au redémarrage, journal `{type: consigne}` avec l'auteur,
`changement` du socle ; 404 bloc absent du programme enregistré, 422 pas une commande ou
mauvais type, 409 programme non chargé), `GET /api/automatismes/{id}/courbes/{bloc}` (points
gardés d'un bloc `Chart` ou `MultiChart` : `[ms, in, in1, in2, in3]`),
`GET /api/programmes/blocs` (palette de l'éditeur),
`GET /api/automatismes/{id}/versions[/{v}]`,
`POST /api/automatismes/{id}/restaurer`, `POST /api/tester`, `POST /api/simuler`
`{contenu, declencheur?, entree?}` (rien n'est envoyé), `POST /api/relire`,
`GET /api/journal?automatisme=&debut=&fin=&limite=&details=` (période en ms Unix, fin exclue),
`GET /api/historique?objet=&cle=&debut=&fin=&limite=` (états gardés d'un objet Matter ou BLE,
24 h par défaut), `POST /api/rejeu` `{id | contenu, jours (7, au plus 14) | debut, fin, pas_s}`
(rejeu d'un graphe ou d'un programme ; 429 si un rejeu est en cours ; rien n'est envoyé : déclenchements, actions
et décision de chacune, par heure et par jour, suspension, objets partagés, couverture des
données par rôle, avertissements ; pour un programme, voir « Rejeu d'un programme » ci-dessous), `POST /api/brouillons` `{contenu, demande, explication}`
(brouillon de l'IA, depuis santuario-mcp : imposé en observation et non prioritaire,
`santuario.brouillon` `{auteur: "ia", demande, explication, cree_ms}` gardé avec la version
d'origine `ia` ; 422 objet inconnu ou protégé, cas de test en échec ; 409 identifiant d'un
automatisme qui n'est pas un brouillon en attente, ou 20 brouillons en attente ; un
brouillon passe en `actif` seulement depuis une page : 403 sinon ; la fiche d'un brouillon en
observation porte `observation` `{verdict, raison, evaluations, derniere_ms}` sur le journal
depuis sa création, 14 jours au plus : `pret` = évalué sans erreur, sans commande refusée ni
objet indisponible, `a_observer` = jamais évalué, `a_revoir` sinon ; affiché sur la page et
dans la fenêtre d'activation), `GET /api/bilan?debut=&fin=` (ms Unix, depuis minuit par
défaut, 422 si `debut` ≥ `fin` : par automatisme évaluations, décisions publiées,
comparaisons, écarts et écarts brefs (suivis d'une comparaison identique du même bloc en moins
de 5 min ; l'`ecart` d'un bloc `DecisionTable` qui ne le déclare ni en sortie ni en clé suivie
n'est pas compté), commandes par décision, messages, erreurs, alertes ; verdict des
brouillons ; `texte` = section « 🤖 Automatismes » du rapport du soir (23:55) de daly-bms-server,
HTML de Telegram : « décision inchangée » pour un programme prioritaire dont la décision est
republiée sans changement, ⚠️ si elle n'est plus publiée ou si un écart est durable),
`GET /api/v1/socle/registre|valeurs|export`
(registre des points du socle, valeurs qualifiées, historique d'une journée en CSV :
`docs/contrats-socle.md` § 2.2). Passer en `actif` exige que tous les tests
réussissent. Variables et minuteries s'appliquent aussi en observation ; commandes et
messages seulement en actif.

**Rejeu d'un programme** (`POST /api/rejeu` avec l'identifiant d'un programme ;
`rejeu_programme.rs`). Le service prépare le travail (programme, tables de ses blocs
`DecisionTable`, consignes en service des curseurs et cases, états des objets lus tirés de
`historique.db` et des séries de daly-bms-server, plans gardés, lever et coucher du soleil de
chaque jour) et le passe sur l'entrée standard de `home-rules rejeu-programme`, processus
séparé (`nice -n 15`, 15 min au plus) : les programmes du service ne sont pas touchés. Le
programme y tourne sur une horloge virtuelle (temps de tokio suspendu), à partir de 30 min
avant le début de la période pour chauffer les moyennes glissantes, recalculées comme dans le
service. Résultat : changements de chaque bloc `Decision` (heure, valeur, raison ; 300 au
plus par appareil), publications, actions et décision de chacune (envoyée, refusée),
notifications, tables évaluées et en erreur, couverture des données par objet,
avertissements ; la page Automatismes les montre sous le bouton « rejouer » et dans la
fenêtre d'activation d'un brouillon. Limites, rappelées dans les avertissements : les valeurs
rejouées sont celles mesurées (l'effet des décisions n'y est pas) ; les blocs à mémoire
partent vides ; une clé sans série ni historique garde sa valeur actuelle ; plans gardés
depuis le 26/12 16:39 UTC et clés sans série des objets de la configuration depuis le 26/12
17:14 UTC (avertissement quand les plans ne couvrent pas le début de la période ; la
couverture donne pour chaque objet sa source et `cles_historique`). Précision :
blocs réveillés toutes les 5 s virtuelles au plus, tables réévaluées toutes les 60 s (sans
trace), moyennes recalculées toutes les 30 s.

## 6. Suite

1. **Relevé des automatismes actifs** (A3 = `bouilloire-programme`, A5, A6) : chaque `off`
   envoyé au bon moment, aucun refus inattendu ; pour A3, chaque coupure suivie d'un `on` 300 s
   après, y compris une chauffe dont le premier relevé est sous 1300 W. Lave-linge : deux
   messages « cycle terminé » par cycle, l'un de `lave-linge-programme` (bloc « Fin de
   cycle »), l'autre de `lave-linge-fin` (voulu par l'utilisateur, 27/12).
2. **Chauffe-eau en parallèle** : après 3 à 7 jours, part d'« identique » et écarts expliqués
   par les simplifications (PROPOSITION § 2) ; un écart inexpliqué = graphe à corriger ou
   comportement d'`energy-manager` à éclaircir.
3. **Shorai en parallèle** (une règle par unité, option A retenue par l'utilisateur :
   créneaux lus dans la configuration de la page Toshiba) : après quelques jours, part
   d'« identique » ; écarts attendus et non attendus dans PROPOSITION § 3.4. Puis décision
   de l'utilisateur « GoRules ou autre » sur les relevés (PROPOSITION § 4) ; composants à
   ajouter, avantages, inconvénients et recommandation (décision dans GoRules, exécution
   gardée en Rust dans `energy-manager` devenu pilote) : ETUDE-bascule-gorules-chauffe-eau-shorai.md ;
   alternative proposée par l'utilisateur, logic-mesh (moteur de blocs à état), et essai
   proposé : même document, § 6. Plan de l'utilisateur révisé (ZEN dans un bloc
   `DecisionTable` de Logic-Mesh, le tout dans home-rules et non dans `energy-manager`,
   `energy-manager` pilote avec interrupteur `energy-manager`/`moteur`) :
   PLAN-decision-et-regulation.md ; phase 0 : PHASE0-decision-regulation.md (liste F1–F15) ;
   phases 1 (socle, § 5 « Programmes Logic-Mesh »), 2 (bloc `DecisionTable`, § 5) et 3
   (état des blocs à mémoire, § 5) validées et installées en production le 22/12 (§ 3.1).
   **Phase 4** : les programmes remplacent les graphes (§ 3.2) — `bouilloire-programme`
   et `shorai-31/32/33-programme` actifs (`energy-manager` applique la décision des Shorai
   avec ses garde-fous), `chauffe-eau-programme` actif (même principe ; décisions publiées :
   point 7). Reste : les métriques vers Grafana (quand le nouvel ordinateur
   sera là). Heure d'été (vérifié dans le code le 27/12) : aucun programme n'a de bloc
   `Schedule` (décalage UTC fixe) ; les tables lisent `maintenant`, à l'heure locale du Pi5
   (base des fuseaux du système), comme les créneaux du retour d'`energy-manager` ; un
   déclencheur horaire ne part qu'une fois dans une minute répétée à l'automne (clé
   date-heure-minute) et ne part pas, ce jour-là, dans l'heure absente du printemps
   (02:00–02:59 le dernier dimanche de mars) : aucun déclencheur en service dans cette plage
   (22:00, 23:30, coucher du soleil). Éditeur graphique des programmes (F14,
   `docs/PLAN-F14-editeur-graphique.md`) en production depuis le 22/12 16:04 UTC : prise en
   main par l'utilisateur, ajustements ensuite d'après l'usage. F15 (palette complète,
   affichages et commandes, barre d'outils, icône d'onglet ; PLAN-F14 § 4) en production
   depuis le 23/12 08:32 UTC.
4. Liaisons des autres boutons : B2 vert → Éclairage SDB2 et B3 rouge → Lumière Viviana
   (décision de l'utilisateur du 25/12), `molette-b2-canal1` et `molette-b3-canal1`
   actifs (§ 3.2) ; B1 canaux 2-3 : sans liaison, choix non nécessaire pour le moment (utilisateur, 27/12).
5. Étape 6 du plan — **consommations** : les données d'énergie sont dans le catalogue (§ 3.5) ;
   prises non essentielles P1 `matter:22`, P2 `matter:23`, P4 `matter:24` (cochées le
   25/12) ; délestage et surplus se créent depuis la pré-liste (item 8), seuils à régler avec
   l'utilisateur dans l'automatisme créé ; le chauffe-eau d'`energy-manager` reste prioritaire
   sur le surplus.
6. Étape 7 du plan — extension, une famille à la fois : portes BLE (déclencheurs), Tasmota non
   critiques, nouveaux appareils Matter (capteurs Toshiba : faits, § 3.5). Pour chaque nouvel
   actionneur : vérifier qu'aucun autre pilote ne le commande (HA, `energy-manager`),
   puis l'autoriser dans la page Matter (d'office pour tout appareil ajouté).
7. **Règles d'`energy-manager` reprises** (chauffe-eau LG, Shorai ; DEYE, courant de charge et
   ATS restent dans `energy-manager`) — plan : PLAN-decision-et-regulation.md phases 5 et 6.
   Fait : décisions publiées en observation (§ 3.2, contrat § 5) ; chauffe-eau : plan du
   planificateur dans la décision (bloc `Plan`) et interrupteur `water_heater.pilote` dans
   `energy-manager` (sur `automatismes` depuis le 25/12 09:01 UTC, essai de retour réussi ;
   décision appliquée seulement si `etat` = `actif`
   et de moins de 180 s, garde-fous gardés, retour automatique à ses règles sinon ;
   docs/app-energy-manager.md § 4.4) ; Shorai : plan de préchauffage dans la décision (bloc
   `Plan`) et interrupteur par unité `toshiba_ac.pilotes` (les trois unités en
   `automatismes` depuis le 25/12, essai de retour réussi pour chacune ; mêmes conditions,
   garde-fous de la règle gardés ; toshiba-mise-en-service-shorai.md § 8.2). Ensuite :
   relevé de parité, 3 jours sans écart inexpliqué par appareil (journal des programmes :
   `ecart` ; un écart de régulation de moins de 20 min vient de la durée minimale entre deux
   bascules d'`energy-manager`) ; chauffe-eau et Shorai : 7 jours actifs sans écart inexpliqué, consommation suivie
   (palier compris) ; règles d'`energy-manager` gardées en secours. Relevé du 26/12 00:00 au
   27/12 09:00 : aucun écart durable ; chauffe-eau 5 écarts brefs (seuil du SOC ou de
   l'irradiance franchi entre deux relevés, les deux règles comparant de la même façon ;
   données manquantes aux redémarrages d'installation, avant la reprise des moyennes de
   7ba704c), Shorai-31 et Shorai-32 2 chacun (délai d'un cycle au début et à la fin du
   préchauffage du plan, 13:00 et 16:00), Shorai-33, budget, réglages Toshiba, DEYE,
   bouilloire et lave-linge aucun. Consigne des Shorai : le firmware
   `toshiba-suzumi-rs` relisait un réglage 100 ms après l'avoir écrit, trop tôt pour l'unité
   (pas de réponse) : la consigne publiée restait celle lue au démarrage de la carte.
   Correctif 1b42166 (relecture 500 ms après l'écriture, réglages relus toutes les 30 s)
   installé par OTA sur les trois unités le 23/12 : **Shorai-31** à 17:05 UTC
   (`1b42166@1798045306`, slot `ota_0`), **Shorai-32** à 17:36 UTC et **Shorai-33** à
   17:38 UTC (`fb1059d@1798047246`, même code ; slots `ota_0` et `ota_1`) ; consigne publiée
   0,63 s après l'écriture. Retour d'une unité : OTA de
   `/srv/ota/toshiba/Shorai-3x.bin.bak-20261223-avant-relecture`. `energy-manager`
   (binaire de 201bddb installé le 23/12 16:12 UTC) ne renvoie un réglage non relu qu'une fois
   toutes les 30 min (toshiba-mise-en-service-shorai.md § 8.2) ; parité home-rules
   « identique ».
8. **Pré-listes** (demande de l'utilisateur du 25/12 ; ETUDE-pre-listes-automatismes.md) : en
   production depuis le 25/12 13:38 UTC (39a1221 ; 0f038b5 depuis 16:28 UTC).
   - Fenêtre « Nouveau » de la page Automatismes, trois départs : **Modèle** (bouton, molette,
     présence → lampe, veilleuse, extinction à heure fixe, fin de cycle, froid la nuit,
     humidité) ; **Reprendre un automatisme en place** (graphe, table ou programme ; chaque
     rôle se relie à un objet du même genre ; cas de test gardés) ; **Besoin proposé**
     (`GET /api/besoins`, calculé à l'ouverture d'après le catalogue, les lieux, les prises non
     essentielles et les automatismes en place ; grisé : en essai, bloqué, ou déjà couvert par
     un automatisme en observation ; un besoin couvert par un automatisme actif disparaît).
     Création toujours en observation.
   - Modèles `exemples/modele-*.json` vérifiés par `cargo test` (`modeles_passent_leurs_tests`) ;
     modèles à plusieurs objets (rôles `capteur1…N`, `prise1…N`) proposés seulement depuis un
     besoin : injoignables, pile faible, capteurs BLE muets (âge de la dernière valeur, toutes
     les 15 min), délestage la nuit (SOC < 40 % entre 21:00 et 07:00, remise à 08:00), marche
     sur surplus (SOC ≥ 95 % et chargeurs bridés ; arrêt sous 90 % ou en décharge).
   - Prises non essentielles : `non_essentiels` de `lieux.json`, case « Non essentielle » de la
     fiche d'une prise commandable et non protégée (page Appareils) ; P1, P2, P4 cochées le
     25/12 (décision de l'utilisateur) : délestage et surplus « possibles », veille « à
     préciser ». Sans prise cochée, délestage et surplus sont « bloqués ».
   - Besoin « maison vide » : couvert seulement par un automatisme qui suit au moins la moitié
     des détecteurs, et au moins trois ; une pièce ou un passage à deux détecteurs
     (`presence-sdb2`, escalier) ne le couvre pas.
   - Modèle **Maison vide** (`exemples/modele-maison-vide.json`, rôles `capteur1…N`) : heure
     de la dernière présence retenue ; toutes les 15 min, aucune présence depuis 2 h : un
     message, une seule fois jusqu'à la présence suivante ; aucune commande. Proposé depuis le
     besoin « maison vide » (tous les détecteurs, déclencheurs compris). Modèles servis par
     `GET /api/modeles` et `/api/modeles/{id}` (fichiers embarqués ; bouton → lampe et
     molette → lampe renvoient à `bouton-chambre` et `molette-b1-canal1`) pour les outils MCP
     `lister_besoins` et `lire_modele`.
   - Modèle **Passage** (`exemples/modele-passage.json` ; rôles `detecteur1`, `detecteur2`,
     `lampe1`, `lampe2`) : dès qu'un des deux détecteurs voit quelqu'un et qu'il fait sombre,
     les deux lampes s'allument, en montant comme en descendant ; plus personne des deux côtés
     depuis 2 min : extinction. Besoin « Passage éclairé » pour deux zones « escalier » qui se
     suivent (Escalier 1 ↔ 2, 2 ↔ 3), « à préciser » tant qu'une zone n'a pas de lampe
     commandable (lampes choisies à la création).
   - Un binaire antérieur à 39a1221 refuse un `lieux.json` qui contient `non_essentiels` ;
     les sauvegardes gardées (§ 3.1) sont toutes postérieures.

## 7. Opérations courantes

- État : `systemctl status home-rules`, `sudo journalctl -u home-rules -n 50 -o cat`,
  `curl -s 127.0.0.1:8092/api/sante`, `curl -s '127.0.0.1:8092/api/journal?details=true&limite=20'`.
- Compiler (Pi5) : `tar` de `C:\Daly-home-rules\contrib\home-rules` (sans `ui/` ni `target/`)
  vers `/mnt/nvme/pi5-home/home-rules`, puis `. ~/.cargo/env && nice -n 19 cargo test --release -j 2
  && nice -n 19 cargo build --release -j 2` (≈ 4 min) ;
  `./target/release/home-rules verifier exemples/*.json`.
- Installation avec configuration (modèle du 18/12, une seule commande à faire approuver en
  mode automatique) : sauvegardes `*.bak-AAAAMMJJ-avant-…` du binaire, de
  `/etc/home-rules/config.toml` et de `/usr/local/share/home-rules/ui`, ajout des sections,
  `install -m 755`, copie de l'éditeur, `systemctl restart home-rules`, PID relevés avant et
  après. Retour arrière : remettre les sauvegardes et redémarrer.
- Installer un binaire compilé dans `~/emmc-rust` (règle d'accord du § 1) : `sh
  ~/emmc-rust/installer-binaire.sh <service> <commit> <suffixe> [--ui] [--essai]`
  (`scripts/installer-binaire-pi5.sh` ; home-rules, daly-bms-server, energy-manager,
  santuario-planificateur, santuario-mcp, santuario-musique) : SOURCE-COMMIT et date du binaire vérifiés,
  sauvegardes `*.bak-AAAAMMJJ-<suffixe>` jamais écrasées (binaire ; pour home-rules aussi
  `lieux.json`, `home-rules.db` et, avec `--ui`, l'interface), refus si la bouilloire chauffe
  ou si le lave-linge tourne, PID avant et après, empreinte, avertissements du journal,
  commande de retour ; `--essai` ne change rien (boutons sans effet ≈ 5 s après un
  redémarrage de home-rules ; déclencheurs armés 5 s après la connexion MQTT).
- Relevé des critères de sortie :
  - phases 6 et 9 (7 jours sans écart inexpliqué) : `curl -s
    '127.0.0.1:8092/api/bilan?debut=<ms Unix>'`, par programme `comparaisons`, `ecarts` et
    `ecarts_brefs` (suivis d'une comparaison identique du même bloc en moins de 5 min : délai
    d'application d'une nouvelle décision, seuil franchi entre deux relevés) ; écarts durables =
    `ecarts` − `ecarts_brefs`, à expliquer un par un dans
    `/api/journal?automatisme=<id>&debut=<ms>&details=true&limite=5000` (`sortie.note`) ;
  - phase 3 : `expliquer_decision` de santuario-mcp pour `toshiba:Shorai-31` à des minutes
    prises au hasard sur les 7 jours (contexte et traces) ;
  - phases 4 et 5 : `prevision` (`jours_qualite` 14 : `mae_w`, `biais_w` du PV et de la
    consommation) et `plan_energie` (`jours_ombre` 14 : `sous_reserve` toujours faux) ;
    masque d'horizon : rejeu sur une copie de la base (`contrib/planificateur/README.md`,
    test ignoré `rejeu_masque_horizon`, sources dans `~/emmc-rust/src-plan/planificateur`,
    cible `~/emmc-rust/target-plan`).
- Éditeurs (PC) : `cd contrib/home-rules/ui && npm ci && npm --prefix ../editeur-programmes ci
  && npm run build` (les deux éditeurs, `dist/` et `dist/programmes/`), puis copie de `dist/`
  (commande dans `contrib/home-rules/README.md`) ; pas de redémarrage.
- Bancs : relancer l'instance d'essai, copier `dist/` dans `essai/ui`, `node test.mjs shots`,
  `node programmes.mjs shots` (`scripts/home-rules-page-bench/README.md`) ; l'arrêter après.
- Déployer `daly-bms-server` (règle d'accord du § 1, depuis `main`) : sur le Pi5,
  `cd ~/Daly-BMS-Rust && bash scripts/deploy-pi5.sh --dry-run`, puis sans `--dry-run`, détaché
  (`setsid nohup … < /dev/null &`, journal dans `~/`). `energy-manager` redémarre avec
  `daly-bms` (`PartOf`) ; le script s'arrête à l'étape Grafana (401, connu) après le
  déploiement des binaires ; son avertissement « metrics-store : init non détectée » est une
  fausse alerte si `metrics-store ouvert` figure au journal de `daly-bms`.

## 8. Pièges

- `pgrep -f MOTIF` lancé par `ssh … 'commande'` trouve aussi le shell distant, dont la ligne
  de commande contient le motif : `kill $(pgrep -f …)` peut tuer sa propre session, et une
  boucle `while pgrep -f …` ne finit jamais.
  Utiliser `ps -eo pid,args | grep "[m]otif"` ou `systemctl show -p MainPID`.
- Moyennes des objets MQTT (`*_moy_300s`) nulles pendant les 5 premières minutes après un
  redémarrage : `chauffe-eau-observation` conserve alors le mode (« données manquantes »),
  comme `energy-manager` qui saute son évaluation.
- Une clé de sortie nulle (`null` dans un nœud Expression) n'apparaît pas dans la sortie :
  un test ne peut pas attendre `null`, il échoue (« attendu null, obtenu null »). Tester une
  autre clé ou une valeur texte.
- Un déclencheur `etat` sans condition sur une valeur qui change chaque seconde (puissance,
  PV) dépasse 60 évaluations par minute : l'automatisme est suspendu. Mettre une condition ou
  un `intervalle`.

- Les attentes « tenu pendant `pendant_s` » sont en mémoire : un redémarrage les efface, et
  un état déjà vrai au démarrage ne déclenche pas (une prise déjà injoignable ne produit le
  message d'A6 qu'après être revenue puis repartie).
- La molette n'émet qu'un `multi_press_complete` par geste terminé (`appuis` = crans) : la
  lampe change une fois la rotation finie. `double_appui` n'est pas traité par le graphe.
- Le capteur de présence SDB2 (`matter:11`) relève toujours 0 lx ; celui de SDB3
  (`matter:16`) mesure vraiment (jusqu'à 582 lx).
- Un gabarit `{{ … }}` rend du texte : `runtime::extraire` ramène une `valeur` numérique en
  nombre ; dans la configuration d'un nœud, garder les nombres en nombres (`dans_s: 600`).
- Les effets des nœuds personnalisés ne passent que par la trace : l'évaluation demande
  toujours la trace.
- Le serveur écrit les fichiers avec les clés triées : comparer des automatismes par JSON
  canonique.
- Éditeur en `http://` : `crypto.randomUUID` remplacé (`src/amorce.ts`) ; l'avertissement COOP
  de Chrome est attendu. `jdm-editor` appelle `renderPanel({})` comme une fonction (rendre
  `() => <Panneau />`, sinon erreur React n° 310). Le `DiffEditor` Monaco garde ses modèles au
  démontage (`Versions.tsx`). Nœuds GoRules larges de 220 px ; nœud Function masqué par CSS
  (`nth-child(5)`, à revérifier à chaque mise à jour de `jdm-editor`).
- `/etc/daly-bms/config.toml` : ne pas le recopier avec `cp -a` depuis un fichier venu de
  Windows (remettrait 777) ; `cp` garde les droits de la cible.
- `br"…"` (chaînes d'octets Rust) n'accepte pas les accents.
- Programmes : `Add` et `Mul` (blocs d'origine) ignorent une entrée inconnue (comptée 0 dans
  une somme, 1 dans un produit) ; relier aussi la sortie `valide` des `Entree` concernées
  quand une somme partielle ne doit pas servir. Les comparaisons, `And`, `Or`, `Not`, `Sub`,
  `Min`, `Max`, `Abs` ne produisent rien tant qu'une entrée est inconnue.
- 200 versions gardées par automatisme : une version de table référencée par un bloc
  `DecisionTable` peut être élaguée après 200 enregistrements de la table ; le programme ne se
  charge plus (erreur au journal). Remonter `version` dans le programme.
- Par SSH, lancer un processus de fond avec `setsid nohup … < /dev/null &`, sinon la session
  reste ouverte.

## 9. Mesures de référence

| Mesure | Valeur |
|---|---|
| Compilation à froid / après modification | 8 min 05 s / ≈ 4 min (tests + binaire LTO) |
| Évaluation du graphe de la molette (7 nœuds) | médiane 110 µs, p99 167 µs |
| Mémoire du service | ≈ 14 Mo (31 objets) |
| Binaire | 28,9 Mo |
| Rejeu d'un programme sur le Pi5 | Shorai-31 : 9,6 s pour 1 jour, 59 s pour 7 jours ; chauffe-eau : 4,2 s pour 1 jour |
| Rejeu du chauffe-eau comparé au service (24 h au 26/12) | passage en TURBO et retour en VACATION à 20 s et 34 s près ; écart HEAT_PUMP de 12:09 à 13:00 (le service était « hors créneau du plan », plan absent du rejeu avant le 26/12 16:39 UTC) |

Calibrage des seuils (historique `daly-bms-server` `/api/v1/matter/nodes/<id>/history`,
23 h au 17/12) : bouilloire ≈ 1368 W pendant 1,5 à 11 min puis 0 W (7 chauffes du 17/12 au
18/12 : 1,3 / 2,4 / 3,6 / 4,0 / 4,2 / 5,9 / 10,8 min ; relevés toutes les 60 s environ ;
premier relevé d'une chauffe deux fois sous 1300 W : 1212 et 1261 W) ; lave-linge en veille 0
à 1,6 W, aucun cycle observé, indisponible jusqu'à 13 min ; Frigo 3 jamais sous 1,4 W,
compresseur arrêté (< 5 W) jusqu'à 88 min ; P3 à 0 W au plus 29,8 min ; présences SDB2 de
0,4 à 1,7 min.
