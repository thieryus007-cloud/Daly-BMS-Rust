# Transition — home-rules, moteur de règles de la maison (GoRules ZEN)

Document de reprise pour une nouvelle conversation : il décrit l'état au 18/12/2026 et la
suite. Plan complet et règles de travail :
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (§ 0 = règles, à relire).
Énergie, chauffe-eau et climatiseurs Shorai en observation :
[PROPOSITION-home-rules-energie-shorai.md](PROPOSITION-home-rules-energie-shorai.md).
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
À faire : 1) passage en actif, un par un, des automatismes que l'utilisateur a validés
(§ 3.2) ; 2) relevé de chauffe-eau-observation (part « identique », écarts expliqués) ;
3) suite du § 6 du document de transition.
Document de transition à 85 % du contexte (local et GitHub).
```

Dépôt : `main` contient tout le travail (branche `feat/home-rules` fusionnée par avance
rapide, avec l'accord de l'utilisateur). Travailler dans `C:\Daly-home-rules` (arbre de
travail git séparé, branche `feat/home-rules`) ; `C:\Daly-BMS-Rust` reste sur `main` pour les
autres sessions. Toute fusion ou tout envoi sur `main`, et tout déploiement, avec l'accord de
l'utilisateur ; avant d'envoyer, `git log origin/main..` ne doit contenir que ses propres
commits.

## 1. Règles de travail (résumé ; le § 0 du plan fait foi)

- Réponses en français. Tests uniquement sur le Pi5 (`pi5compute@192.168.1.141`, clé
  `~/.ssh/id_ed25519_pi5`), dans la copie de travail `/mnt/nvme/pi5-home/home-rules`.
- Services de production à ne jamais casser : `daly-bms`, `energy-manager`,
  `mosquitto-broker`, `ble-gateway`, `matter-gateway`, `neomind`, `remootio-mqtt-rs`,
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
- En mode automatique, une commande qui manipule un secret ou redémarre un service peut être
  bloquée par le classificateur : préparer une commande unique et complète, que
  l'utilisateur approuve telle quelle.

## 2. Décisions de l'utilisateur

| Sujet | Décision |
|---|---|
| Liaisons boutons → lampes/prises | Faites par l'utilisateur dans l'éditeur (JSON ou graphe) ; rien de figé dans le code |
| Éditeur | Page séparée sur le port **8092**, lien « 🧩 Règles de la maison » dans le menu de `daly-bms-server` (en place) |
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
| Binaire | `/usr/local/bin/home-rules` (empreinte `c731730a…`, code de `main`). Prêt à installer : `498247415b87d953…` (branche `feat/home-rules` : objets MQTT, recherche ; commande au § 7) |
| Configuration | `/etc/home-rules/config.toml` = `config.example.toml` (sans ses sections `[[objets_mqtt]]` et `[mppt]`, à ajouter avec le nouveau binaire : fichier `/mnt/nvme/pi5-home/home-rules/objets-mqtt.toml`) + `[lieu]` (repris de `energy_manager.open_meteo`) + `[telegram] fichier_secret = "/run/credentials/home-rules.service/telegram"` ; aucun secret dans ce fichier |
| Secret Telegram | `/etc/home-rules/telegram.secret` (root 0600 : `jeton`, `conversation`, recopiés de `alerts.telegram_*` de `/etc/daly-bms/config.toml`) ; validé par `getChat` |
| Données | `/var/lib/home-rules/` : `automatismes/*.json` (+ `corbeille/`), `lieux.json`, `home-rules.db` (journal, versions, variables, minuteries) |
| Éditeur | `/usr/local/share/home-rules/ui` (copie de `ui/dist`, lu à chaque requête) |
| Adresses | `http://192.168.1.141:8092/` (éditeur), `/api/…` ; MQTT `santuario/home-rules/status` et `…/stats` |
| Sauvegardes | `/etc/home-rules/config.toml.bak-20261217-avant-telegram`, `/usr/local/bin/home-rules.bak-20261217-avant-409`, `/var/lib/home-rules/lieux.json.bak-20261217-avant-identifiants` ; à l'installation suivante : `*.bak-20261218-avant-objets-mqtt` (binaire, configuration, dossier `ui`) |

Garde-fous en place : `proprietaire` = lampes `matter:2`, `6`, `7`, `18`, `19`, `26` et prises
`matter:3`, `8`, `21`, `22`, `23`, `24`, `25` (seuls objets commandables) ; `proteges` =
`matter:8`, `matter:25` ; débits 60 évaluations/min par automatisme, 20 commandes/min par objet,
120/min au total ; cascade 3. 31 objets connus (Matter et BLE ; 40 avec le nouveau binaire :
8 objets MQTT et le MPPT global, § 3.6), `/api/sante` → `telegram: true`, `mqtt: true`,
`arme: true`.

Retour arrière complet : `sudo systemctl disable --now home-rules` (rien d'autre n'en dépend).

### 3.2 Automatismes

| Fichier (`id`) | État | Objets | Déclencheurs | Effet |
|---|---|---|---|---|
| `molette-b1-canal1` | **actif** | molette B1 `matter:27` canal 1 → Lumière Thiery `matter:2` | appui de bouton, canal 1 | ↻ +5 %/cran, ↺ −5 %/cran (1-100 %), appui = marche/arrêt |
| `bouton-chambre` | **actif** | BILRESA `matter:5` → `matter:2` | appui | bouton 1 marche/arrêt ; bouton 2 éteint les lampes de la pièce de la lampe (`zone = {{ objets.lampe.lieu }}`) |
| `bouilloire-arret` (A3) | observation | bouilloire `matter:21` | `power_w` > 1000 ; `power_w` < 5 pendant 120 s | coupe la prise après une chauffe (variable `chauffe`) ; il faut ensuite rallumer la prise |
| `lave-linge-fin` (A4) | observation | lave-linge `matter:3` | `power_w` > 50 ; `power_w` < 3 pendant 180 s | Telegram « 🧺 Lave-linge : cycle terminé. » (variable `en_cycle`) |
| `presence-sdb2` (A5) | observation | présence `matter:11`, éclairage SDB2 `matter:7` | `occupied` = true ; `occupied` = false pendant 600 s | allume si `illuminance_lx` < 30, éteint après 10 min sans présence |
| `surveillance-froid` (A6) | observation | Frigo 3 `matter:8`, P3 `matter:25` | `disponible` = false pendant 1800 s ; `power_w` < 1 pendant 7200 s | Telegram, jamais de commande |
| `chauffe-eau-observation` | à créer en observation après l'installation (`POST /api/automatismes`) | SmartShunt, MultiPlus, irradiance, chauffe-eau LG, MPPT global | toutes les 300 s ; changement de `mode` du chauffe-eau | décision de la règle d'`energy-manager` refaite en table GoRules, comparée au mode relu ; aucune action (PROPOSITION § 2) |

A3 à A6 et `chauffe-eau-observation` sont aussi dans `contrib/home-rules/exemples/` avec leurs
cas de test (27 sur 27 avec `home-rules verifier exemples/*.json`). Boutons et molette en actif : validés par
l'utilisateur ; une exécution et une commande par geste, évaluation 0,2 à 0,6 ms.

Bilan de l'observation au 18/12 09:40 (journal et historique de `daly-bms-server`) et
proposition faite à l'utilisateur ; aucun passage en actif sans son accord :

| Automatisme | Constat | Proposition |
|---|---|---|
| `surveillance-froid` (A6) | Aucun déclenchement ; aucun faux positif possible : Frigo 3 jamais sous 4,6 W, P3 jamais sous 1,9 W, coupures de 15 s au plus | Actif en premier : sans commande, premier vrai message Telegram du service |
| `bouilloire-arret` (A3) | 2 chauffes (20:20, 4 min ; 00:31, 2,5 min) : `off` décidé 2 min après chaque fin, prise allumée, `chauffe` remise à faux | Actif en deuxième, si l'utilisateur accepte de rallumer la prise (bouton de la prise ou page Matter) avant chaque chauffe |
| `presence-sdb2` (A5) | Lampe SDB2 allumée sans interruption au moins du 17/12 17:38 au 18/12 09:40 : `off` décidé à 20:39, 06:42 et 09:36 ; à 09:19-09:26, 5 arrivées rapprochées sans extinction (attente remise à zéro). Le 17/12 entre 17:56 et 18:28, trous de détection de 586 s et 716 s entre deux présences | `pendant_s` de 600 à 900 s, puis actif ; à confirmer : la lampe doit-elle rester allumée la nuit ? |
| `lave-linge-fin` (A4) | Aucun cycle depuis l'installation (au plus 0,8 W) | Observation jusqu'au premier cycle |

### 3.3 Lieux

Identifiants : un étage ou un extérieur prend son nom (`jardin-4`), une pièce d'un étage
`<étage>-<nom>` (`etage-3-cuisine`). Ils ne changent plus ensuite, sauf par « Recalculer les
identifiants » dans la page Lieux. Aucun graphe ne les écrit en dur.

| Étage (niveau) | Pièces |
|---|---|
| `cantina` (0) | `cantina-sejour` |
| `etage-1` (1) | `etage-1-sejour`, `etage-1-salle-de-bain` |
| `etage-2` (2) | `etage-2-cuisine`, `etage-2-salle-de-bain`, `etage-2-chambre` |
| `etage-3` (3) | `etage-3-cuisine`, `etage-3-salle-de-bain`, `etage-3-chambre-1`, `etage-3-chambre-2`, `etage-3-couloir` |
| `etage-4` (4) | `etage-4-cuisine`, `etage-4-salle-de-bain`, `etage-4-chambre-1`, `etage-4-chambre-2`, `etage-4-terrasse` |
| Extérieurs | `jardin-2`, `jardin-3`, `jardin-4` |

16 objets rangés (par l'utilisateur), dont Lumière Thiery `matter:2` et le bouton BILRESA
`matter:5` dans `etage-3-chambre-1`, l'éclairage SDB2 `matter:7` et sa présence `matter:11`
dans `etage-2-salle-de-bain`. Les autres objets restent à ranger par l'utilisateur.

### 3.4 Éditeur (`contrib/home-rules/ui`)

Vite 8, React 18.3, TypeScript 5.9, `@gorules/jdm-editor` 1.52.0, Monaco chargé localement.

| Page (`#/…`) | Contenu |
|---|---|
| `automatismes` | Recherche (plusieurs mots, sans accents : nom, identifiant, description, rôles, objets, déclencheurs), filtres état, genre des objets et lieu, « Relire », compteur « N sur M », filtres gardés pendant la session ; état (inactif/observation/actif, confirmation avant actif), déclencheurs, rôles, activité ; création depuis un modèle ou par duplication ; corbeille |
| `automatisme/<id>` | Onglets Graphe (palette « Maison » de 5 nœuds, panneau Objets, simulateur sur `/api/simuler`), Rôles et déclencheurs, Tests, Versions (comparaison), Journal, JSON |
| `lieux` | Étages, pièces, extérieurs, objets par étage et par pièce, objets sans lieu, « Recalculer les identifiants » |
| `objets` | Catalogue, état (résumé lisible des objets d'énergie et des climatiseurs, nombres arrondis), lieu modifiable sur place |
| `journal` | Exécutions, filtre, détails (entrée, trace, actions et décisions) |

### 3.5 Objets en lecture seule tirés de MQTT

Décrits dans la configuration, sans code propre à chaque appareil (`src/sources.rs`) :
`[[objets_mqtt]]` associe une clé à un sujet (`+` admis, `sujet#/pointeur` pour une partie
d'un JSON, clé `"*"` pour fusionner un objet JSON, `{"value": x}` de Venus ramené à `x`),
`disponibilite` (sujet `online`/`Online`), `moyennes` (fenêtres en s, `<clé>_moy_<N>s`,
pondérées par le temps, nulles tant que la fenêtre n'est pas couverte à 90 %). `[mppt]` réunit
les chargeurs Victron en un objet. Aucun n'est commandable (famille non Matter).

| Objet | Valeurs principales |
|---|---|
| `victron:smartshunt` (batterie 274) | `soc_pct`, `power_w`, `current_a`, `voltage_v`, `time_to_go_s`, `power_w_moy_60s`, `power_w_moy_300s` |
| `victron:multiplus` (VE.Bus 276) | `ignore_ac_in` (0 = réseau connecté) |
| `capteur:irradiance` (PRALRAN) | `irradiance_wm2`, `irradiance_wm2_moy_300s` |
| `lg:chauffe-eau` | `mode` (0 VACATION, 1 HEAT_PUMP, 2 TURBO, relu par `energy-manager`), `temp_c`, `cible_c`, `power_w` (Tongou « LG »), `relais`, `energie_jour_kwh` |
| `victron:mppt` (MPPT global : 273, 288 à 292) | `pv_w`, `rendement_jour_kwh`, `nb`, `nb_frais` (< 90 s), `bridees`, `suivi_mpp`, `pleins`, `chargeurs[]`, `pv_w_moy_300s` |
| `toshiba:Shorai-31`, `-32`, `-33` | état de l'unité, `regle` (statut de la règle d'hiver), `reglage` (créneaux, priorité, mode), `temp_piece_c` |
| `toshiba:budget` | `power_w` (unité extérieure), `power_w_moy_900s`, `moy15_regle_w`, `budget_w`, `saison`… |

Validé sur l'instance d'essai (18/12) : 40 objets aux valeurs réelles ; simulation de
`chauffe-eau-observation` correcte, note comprise.

### 3.6 Autour du service

- `daly-bms-server` (`crates/daly-bms-server/templates/base.html`) : entrée « 🧩 Règles de
  la maison » du menu Principal, adresse posée en JavaScript (même hôte, port 8092) ;
  déployée et vérifiée.
- `/etc/daly-bms/config.toml` : 640 `pi5compute:dalybms` (lu par `daly-bms`, utilisateur
  `dalybms`, et `energy-manager`, utilisateur `pi5compute`) ; ses copies `config.toml.*` et
  l'ancien `Config.toml` : 600 root.
- Instance d'essai du banc : `/mnt/nvme/pi5-home/home-rules/essai/` (port 8093,
  `client_id` `home-rules-essai`, `proprietaire = []`, passerelle injoignable), **arrêtée** ;
  lancement dans `scripts/home-rules-page-bench/README.md`. Son ancienne configuration
  `config.toml.ancien-17-12` reprend le `client_id` du service : ne jamais la relancer.

## 4. Code

`contrib/home-rules/src/` :

| Fichier | Rôle |
|---|---|
| `main.rs` | service ; `home-rules verifier FICHIER.json…` (hors ligne : structure, graphe, tests) ; `home-rules mesurer FICHIER.json [N]` |
| `config.rs` | configuration (exemple : `config.example.toml`) |
| `objets.rs` | catalogue : états Matter (`santuario/matter/node/<id>/state`) et BLE (`santuario/ble/<id>/state`) ; appuis normalisés (molette : `canal`, `geste`, `crans`) |
| `lieux.rs` | étages, zones (`piece`/`exterieur`), affectations ; `lieux.json` |
| `automatisme.rs` | format (JDM + clé `santuario`), validation (Function et sous-graphes refusés), comparaison des tests |
| `moteur.rs` | zen-engine 2.1.8 sur un thread dédié ; nœuds personnalisés `appareil.commande`, `appareil.etat`, `minuterie`, `variable`, `notification` (effets relevés dans la trace) |
| `runtime.rs` | déclencheurs, contexte, garde-fous, envoi, journal, requêtes de l'API ; tests comparés à la sortie et aux effets |
| `executeur.rs` | commandes Matter par l'API de `matter-gateway` (:8091) ; Telegram |
| `journal.rs` | SQLite : exécutions, versions, variables, minuteries |
| `api.rs` | API :8092 et fichiers de l'éditeur |
| `soleil.rs` | lever et coucher du soleil |
| `sources.rs` | objets MQTT de la configuration, moyennes glissantes, MPPT global |

18 tests unitaires. `ui/src/` : `pages/` (Automatismes, Editeur, Lieux, Objets, Journal),
`editeur/` (Graphe, noeuds, Parametres, Tests, Versions, JsonBrut), `composants/`,
`modeles.ts`, `api.ts`, `types.ts`. Banc : `scripts/home-rules-page-bench/test.mjs`
(44 vérifications, contre l'instance d'essai ; refuse le port 8092).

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

API :8092 : `GET /api/sante`, `/api/objets`, `/api/lieux` (+ `PUT`), `/api/automatismes`
(+ `POST`, **409** si l'identifiant existe), `/api/automatismes/{id}` (+ `PUT`, `DELETE` →
corbeille), `POST /api/automatismes/{id}/etat`, `GET /api/automatismes/{id}/versions[/{v}]`,
`POST /api/automatismes/{id}/restaurer`, `POST /api/tester`, `POST /api/simuler`
`{contenu, declencheur?, entree?}` (rien n'est envoyé), `POST /api/relire`,
`GET /api/journal?automatisme=&limite=&details=`. Passer en `actif` exige que tous les tests
réussissent. Variables et minuteries s'appliquent aussi en observation ; commandes et
messages seulement en actif.

## 6. Suite

1. **Installer** le binaire `498247415b87d953…`, les sections `[[objets_mqtt]]`/`[mppt]` et
   l'éditeur à recherche (commande au § 7, bloquée en mode automatique : l'utilisateur
   l'approuve telle quelle), puis créer `chauffe-eau-observation` en observation
   (`POST /api/automatismes` du fichier d'exemple). Attendu : 40 objets, PID de production
   inchangés.
2. **Passage en actif un par un**, avec l'accord de l'utilisateur pour chacun (§ 3.2) : A6,
   puis A3, puis A5 (après `pendant_s` 900 s), A4 au premier cycle observé (vérifier que le
   message serait parti à la vraie fin, pas pendant une pause du programme ; sinon allonger
   les 180 s).
3. **Chauffe-eau en parallèle** : après 3 à 7 jours, part d'« identique » et écarts expliqués
   par les simplifications (PROPOSITION § 2) ; un écart inexpliqué = graphe à corriger ou
   comportement d'`energy-manager` à éclaircir.
4. **Shorai** : proposition d'une règle par unité en observation (PROPOSITION § 3), à valider
   (source des créneaux : A, configuration de la page Toshiba, recommandé ; ou B, table du
   graphe). Puis décision de l'utilisateur « GoRules ou autre » sur les relevés (PROPOSITION
   § 4).
5. Liaisons des autres boutons (B1 canaux 2-3, B2 `matter:28`, B3 `matter:29`) : choix de
   l'utilisateur, dans l'éditeur (dupliquer `molette-b1-canal1`, changer canal et lampe).
6. Étape 6 du plan — **consommations** : les données d'énergie sont dans le catalogue (§ 3.5) ;
   reste à fixer avec l'utilisateur les prises non essentielles (P1 `matter:22`, P2
   `matter:23`, P4 `matter:24`) et les seuils (délestage la nuit sous un SOC, marche sur
   surplus) ; le chauffe-eau d'`energy-manager` reste prioritaire sur le surplus.
7. Étape 7 du plan — extension, une famille à la fois : portes BLE (déclencheurs), Tasmota non
   critiques, nouveaux appareils Matter (capteurs Toshiba : faits, § 3.5). Pour chaque nouvel
   actionneur : vérifier qu'aucun autre pilote ne le commande (HA, `energy-manager`,
   NeoMind), puis l'ajouter à `proprietaire`.
8. Règles d'`energy-manager` : non migrées ; seulement sur décision de l'utilisateur, après
   les relevés de parité.

## 7. Opérations courantes

- État : `systemctl status home-rules`, `sudo journalctl -u home-rules -n 50 -o cat`,
  `curl -s 127.0.0.1:8092/api/sante`, `curl -s '127.0.0.1:8092/api/journal?details=true&limite=20'`.
- Compiler (Pi5) : `tar` de `C:\Daly-home-rules\contrib\home-rules` (sans `ui/` ni `target/`)
  vers `/mnt/nvme/pi5-home/home-rules`, puis `. ~/.cargo/env && nice -n 19 cargo test --release -j 2
  && nice -n 19 cargo build --release -j 2` (≈ 4 min) ;
  `./target/release/home-rules verifier exemples/*.json`.
- Installation du 18/12 en attente (binaire, configuration, éditeur ; une seule commande,
  sur le Pi5, depuis `/mnt/nvme/pi5-home/home-rules`) : sauvegardes
  `*.bak-20261218-avant-objets-mqtt` de `/usr/local/bin/home-rules`, `/etc/home-rules/config.toml`
  et `/usr/local/share/home-rules/ui` ; `cat objets-mqtt.toml >> /etc/home-rules/config.toml` ;
  `install -m 755 target/release/home-rules /usr/local/bin/home-rules` ; contenu de `ui-dist/`
  copié dans `/usr/local/share/home-rules/ui` (root) ; `systemctl restart home-rules` ; relevé
  des PID avant et après. Retour arrière : remettre les trois sauvegardes et redémarrer.
- Installer un binaire (accord de l'utilisateur) : sauvegarde
  `/usr/local/bin/home-rules.bak-AAAAMMJJ-avant-…`, `sudo install -m 755
  target/release/home-rules /usr/local/bin/home-rules`, `sudo systemctl restart home-rules`
  (boutons sans effet ≈ 5 s ; déclencheurs armés 5 s après la connexion MQTT).
- Éditeur (PC) : `cd contrib/home-rules/ui && npm ci && npm run build`, puis copie de `dist/`
  (commande dans `contrib/home-rules/README.md`) ; pas de redémarrage.
- Banc : relancer l'instance d'essai, copier `dist/` dans `essai/ui`, `node test.mjs shots`
  (`scripts/home-rules-page-bench/README.md`) ; l'arrêter après.
- Déployer `daly-bms-server` (accord de l'utilisateur, depuis `main`) : sur le Pi5,
  `cd ~/Daly-BMS-Rust && bash scripts/deploy-pi5.sh --dry-run`, puis sans `--dry-run`, détaché
  (`setsid nohup … < /dev/null &`, journal dans `~/`). `energy-manager` redémarre avec
  `daly-bms` (`PartOf`) ; le script s'arrête à l'étape Grafana (401, connu) après le
  déploiement des binaires ; son avertissement « metrics-store : init non détectée » est une
  fausse alerte si `metrics-store ouvert` figure au journal de `daly-bms`.

## 8. Pièges

- `pgrep -f MOTIF` lancé par `ssh … 'commande'` trouve aussi le shell distant, dont la ligne
  de commande contient le motif : `kill $(pgrep -f …)` peut tuer sa propre session, et une
  boucle `while pgrep -f …` ne finit jamais (PID 380411, reste du déploiement du 17/12).
  Utiliser `ps -eo pid,args | grep "[m]otif"` ou `systemctl show -p MainPID`.
- Moyennes des objets MQTT (`*_moy_300s`) nulles pendant les 5 premières minutes après un
  redémarrage : `chauffe-eau-observation` conserve alors le mode (« données manquantes »),
  comme `energy-manager` qui saute son évaluation.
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
- Par SSH, lancer un processus de fond avec `setsid nohup … < /dev/null &`, sinon la session
  reste ouverte.

## 9. Mesures de référence

| Mesure | Valeur |
|---|---|
| Compilation à froid / après modification | 8 min 05 s / ≈ 4 min (tests + binaire LTO) |
| Évaluation du graphe de la molette (7 nœuds) | médiane 110 µs, p99 167 µs |
| Mémoire du service | ≈ 14 Mo (31 objets) |
| Binaire | 28,9 Mo |

Calibrage des seuils (historique `daly-bms-server` `/api/v1/matter/nodes/<id>/history`,
23 h au 17/12) : bouilloire ≈ 1368 W pendant 1,5 à 11 min puis 0 W ; lave-linge en veille 0
à 1,6 W, aucun cycle observé, indisponible jusqu'à 13 min ; Frigo 3 jamais sous 1,4 W,
compresseur arrêté (< 5 W) jusqu'à 88 min ; P3 à 0 W au plus 29,8 min ; présences SDB2 de
0,4 à 1,7 min.
