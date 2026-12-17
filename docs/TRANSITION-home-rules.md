# Transition — home-rules, moteur de règles de la maison (GoRules ZEN)

Document de reprise pour une nouvelle conversation. Plan complet :
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (à lire d'abord, § 0 = règles de
travail). Code : `contrib/home-rules/`. Branche `feat/home-rules` **fusionnée dans `main`** le 17/12
(avance rapide, accord de l'utilisateur) ; la suite peut se faire sur `main` ou sur une
nouvelle branche.

État au 17/12/2026, 18:35Z : **étapes 1 à 4 du plan faites, étape 5 installée en
observation.** Le service `home-rules` est
installé en service systemd sur le Pi5 ; **l'éditeur est servi par le service** sur
`http://192.168.1.141:8092/`. L'utilisateur a saisi les lieux et passé les deux automatismes
des boutons en **actif** : appuis et molette fonctionnent (étape 3 validée par
l'utilisateur et par le journal). **Étape 5** : nouveau binaire, Telegram et position
installés avec l'accord de l'utilisateur (18:27Z) ; A3 à A6 enregistrés **en observation**
(rien n'est envoyé). Le lien « 🧩 Règles de la maison » du menu de `daly-bms-server` est
déployé (§ 2.7).

## 1. Décisions de l'utilisateur (17/12/2026)

| Question du plan (§ 7) | Réponse |
|---|---|
| Liaisons boutons → lampes/prises | **Faites dans l'éditeur de règles**, par JSON ou dans le graphe : rien de figé dans le code. Les exemples (molette B1 → Lumière Thiery) ne sont que des exemples |
| Éditeur | Page séparée sur le port **8092**, lien depuis le menu de `daly-bms-server` |
| Mot de passe | Non, pas pour le moment |
| Notifications | Par le **bot Telegram existant** |
| Objets protégés | Frigo 3 (`matter:8`) et P3 congélateur (`matter:25`), pour le moment |
| Lieux | Système comme Home Assistant : **étages**, **pièces**, **espaces extérieurs**, pour voir les objets par étage et par pièce. La maison : 4 étages, une cantina, 3 espaces extérieurs ; chaque étage a au moins une cuisine, une salle de bain, une ou deux chambres. Noms à saisir par l'utilisateur dans l'éditeur |
| Nom | `home-rules` |

Le 17/12 au soir, l'utilisateur a saisi les étages (Cantina niveau 0, Étages 1 à 4), les
pièces et extérieurs (19), rangé une partie des objets, passé `molette-b1-canal1` et
`bouton-chambre` en actif, et constaté que boutons et molette fonctionnent très bien.

Autres consignes du 17/12 :
- Préparer un document de transition quand le contexte atteint 85 %, mis à jour en local et
  sur GitHub.
- Des points exclus de ce projet pourront être intégrés plus tard, quand il sera mûr.
- Des appareils Matter peuvent se déconnecter tant que les liaisons boutons → lampes ne sont
  pas en place : **pas d'investigation sur ce sujet**.

## 2. Ce qui est fait

### 2.1 Étape 1 — essai du moteur (Pi5, copie `/mnt/nvme/pi5-home/home-rules`)

| Critère | Prévu | Mesuré |
|---|---|---|
| Compilation à froid (`nice -n 19`, `-j 2`, release) | 8 à 15 min | 8 min 05 s, 389 crates |
| Compilation après une modification | — | 27 s (tests), 3 min 38 s (binaire, LTO) |
| Évaluation, graphe de la molette (7 nœuds) | < 1 ms | médiane 110 µs, p99 167 µs |
| Aller-retour par le thread du moteur | — | médiane 135 µs |
| Mémoire résidente | < 40 Mo | 12,4 Mo (mesure), 14,3 Mo (service lancé, 31 objets) |
| Taille du binaire | non prévue | 28,9 Mo (QuickJS, swc, reqwest embarqués par zen-engine) |

Les deux exemples passent `home-rules verifier` (graphe valide, 7 cas de test sur 7) avec le
vrai moteur : nœuds personnalisés, gabarits `{{ … }}`, opérateur `??`, `min([…])`/`max([…])`,
aiguillages par `sourceHandle`.

### 2.2 Service `home-rules` (code)

`contrib/home-rules/src/` :

| Fichier | Rôle |
|---|---|
| `main.rs` | service ; `home-rules verifier FICHIER.json…` (hors ligne : structure, graphe, tests) ; `home-rules mesurer FICHIER.json [N]` |
| `config.rs` | `/etc/home-rules/config.toml` (exemple : `config.example.toml`) |
| `objets.rs` | catalogue : états Matter (`santuario/matter/node/<id>/state`) et BLE (`santuario/ble/<id>/state`) → objets `matter:N`, `ble:<id>` ; appuis normalisés (molette BILRESA : `canal`, `geste` `rotation_horaire`/`rotation_antihoraire`/`appui`…, `crans`) |
| `lieux.rs` | étages, zones (`piece`/`exterieur`), affectations objet → zone ; `lieux.json` |
| `automatisme.rs` | format du fichier (JDM + clé `santuario`), validation (nœuds Function et sous-graphes refusés), comparaison des tests |
| `moteur.rs` | zen-engine 2.1.8 sur un thread dédié ; nœuds personnalisés purs (`appareil.commande`, `appareil.etat`, `minuterie`, `variable`, `notification`), effets relevés dans la trace |
| `runtime.rs` | acteur : déclencheurs (`evenement`, `etat` avec condition et `pendant_s`, `heure`, `soleil`, `intervalle`, minuteries), contexte, garde-fous, envoi, journal, requêtes de l'API |
| `executeur.rs` | commandes Matter par l'API de `matter-gateway` ; Telegram (`sendMessage`) |
| `journal.rs` | SQLite `home-rules.db` : exécutions, versions, variables, minuteries |
| `api.rs` | API sur :8092 et fichiers de l'éditeur, en-têtes COOP/COEP |
| `soleil.rs` | lever et coucher du soleil |

Tests : 12 tests unitaires réussis (`cargo test --release -j 2` sur le Pi5), compilation sans
avertissement.

Contrat des graphes (le plan § 3.4 donnait une première version ; c'est celle-ci qui fait
foi) :
- Entrée : `declencheur` (`type`, `objet` = rôle, `objet_id`, puis selon le type : `bouton`,
  `canal`, `geste`, `evenement`, `appuis`, `crans` ; `cle`, `valeur`, `avant` ; `id` d'une
  minuterie ; `cause` si une commande d'un autre automatisme l'a provoqué), `maintenant`
  (`iso`, `date`, `heure`, `minute`, `jour` 1-7, `ts`), `soleil` (`jour`, `lever`, `coucher`
  ou `null`), `objets` (rôle → valeurs de la passerelle + `id`, `nom`, `genre`, `disponible`,
  `age_s`, `lieu`, `etage`), `variables`, `maison`, `automatisme`.
- Sortie : `actions` (`objet` ou `zone` + `genre`, `action`, `valeur`, `forcer`),
  `minuteries` (`id`, `dans_s`), `annuler_minuteries`, `variables`, `maison`,
  `notifications`, `note` ; les nœuds personnalisés ajoutent leurs effets.
- Actions admises : lampes `on`, `off`, `toggle`, `brightness` (1-100 %), `color_temp` (K),
  `color` (`teinte`, `saturation`) ; prises `on`, `off`, `toggle`. Seule la famille Matter est
  pilotable ; le reste est en lecture seule.

API (port 8092) : `GET /api/sante`, `/api/objets`, `/api/lieux` (+ `PUT`),
`/api/automatismes` (+ `POST`), `/api/automatismes/{id}` (+ `PUT`, `DELETE` → corbeille),
`POST /api/automatismes/{id}/etat` `{"etat": "inactif|observation|actif"}`,
`GET /api/automatismes/{id}/versions[/{v}]`, `POST /api/automatismes/{id}/restaurer`,
`POST /api/tester`, `POST /api/simuler` `{"contenu", "declencheur"?, "entree"?}` (trace,
actions jugées par les garde-fous, rien n'est envoyé), `POST /api/relire`,
`GET /api/journal?automatisme=&limite=&details=`. Passer en `actif` exige que tous les tests
réussissent.

### 2.3 Étape 2 — service en observation (Pi5)

- **Service systemd** `home-rules.service`, activé et démarré le 17/12 à 16:07:49Z :
  utilisateur système `home-rules` (UID 979, `/usr/lib/sysusers.d/home-rules.conf`), binaire
  `/usr/local/bin/home-rules` (compilé depuis 6b72fbd), configuration
  `/etc/home-rules/config.toml` (= `config.example.toml` + `[lieu]` et `[telegram]`, sans
  secret ; § 2.5), données `/var/lib/home-rules/` (`automatismes/`, `home-rules.db`,
  `lieux.json` quand les lieux seront saisis). L'éditeur est servi sur `/` depuis
  `/usr/local/share/home-rules/ui` (§ 2.4) ; l'API est joignable depuis le réseau local
  (`http://192.168.1.141:8092/api/sante`).
- `/mnt/nvme/pi5-home/home-rules/essai/` : **instance d'essai du banc de l'éditeur**, arrêtée
  (port 8093, `client_id` `home-rules-essai`, `proprietaire = []`, passerelle injoignable :
  aucune commande possible ; configuration et lancement dans
  `scripts/home-rules-page-bench/README.md`). Son binaire est une copie de celui du service.
  L'ancienne configuration de l'essai, qui reprenait le `client_id` `home-rules` du service,
  est gardée en `config.toml.ancien-17-12` : ne pas la relancer.
- 31 objets connus, déclencheurs armés 5 s après la connexion, statut `online` sur
  `santuario/home-rules/status`, compteurs sur `santuario/home-rules/stats` (conservés),
  14 Mo de mémoire.
- Automatismes chargés, **tous deux actifs** (passés en actif par l'utilisateur vers
  18:06Z) : `molette-b1-canal1` (B1 `matter:27` canal 1 → Lumière Thiery `matter:2`) et
  `bouton-chambre` (BILRESA chambre `matter:5` : bouton 1 marche/arrêt, bouton 2 tout
  éteindre dans la pièce de la lampe).
- Journal à 18:09Z : 29 évaluations (23 en observation, 6 en actif), 4 commandes envoyées,
  1 ignorée (« déjà dans l'état demandé »), 0 refusée, 0 erreur ; une exécution et une
  commande par geste, uniquement sur `matter:2` ; évaluation 0,2 à 0,6 ms. La molette
  n'émet qu'un `multi_press_complete` par geste terminé (`appuis` = crans), rien pendant la
  rotation : la lampe change une fois la rotation finie. Un double appui sur le bouton de la
  molette (`double_appui`) ne fait rien dans ce graphe.
- Contrôles : `systemctl status home-rules`, `sudo journalctl -u home-rules -n 50 -o cat`,
  `curl -s 127.0.0.1:8092/api/sante`, `curl -s '127.0.0.1:8092/api/journal?details=true'`.
- Mise à jour du binaire : compiler dans la copie du NVMe, `sudo install -m 755
  target/release/home-rules /usr/local/bin/home-rules`, `sudo systemctl restart home-rules`
  (garder l'ancien en `/usr/local/bin/home-rules.bak-AAAAMMJJ-avant-…`).
- Simulation sur l'état réel (`/api/simuler`) : molette +2 crans sur la lampe à 32 % →
  `brightness` 42, décision `simulee` ; même graphe lié à Frigo 3 → refusé (« objet
  protégé ») ; lié à un bouton → refusé (« non autorisé »).
- PID de production inchangés pendant l'essai et l'installation (`daly-bms` 333977,
  `energy-manager` 333997, `mosquitto-broker` 1061, `ble-gateway` 120284, `matter-gateway`
  348421, `neomind` 128911, `remootio-mqtt-rs` 1078, `mqtt-homekit-sensors` 1293).
- Retour arrière complet : `sudo systemctl disable --now home-rules` (rien d'autre ne dépend
  du service).

### 2.4 Étape 4 — éditeur (`contrib/home-rules/ui`)

Vite 8, React 18.3, TypeScript 5.9, `@gorules/jdm-editor` 1.52.0 (antd 5.21, reactflow 11),
Monaco 0.52 chargé localement (aucun CDN). Construit sur le PC (`npm ci && npm run build`,
`dist/` ≈ 16 Mo dont 6,9 Mo de script principal), installé sur le Pi5 par copie de `dist/`
dans `/usr/local/share/home-rules/ui` (le service lit les fichiers à chaque requête : pas de
redémarrage).

| Page (`#/…`) | Contenu |
|---|---|
| `automatismes` | Liste : état (bascule inactif/observation/actif, confirmation avant `actif`), déclencheurs résumés, rôles, dernier déclenchement, erreurs ; création depuis un modèle (vide, bouton → lampe, molette → lampe) ou par duplication ; corbeille |
| `automatisme/<id>` | Éditeur : onglets Graphe, Rôles et déclencheurs, Tests, Versions, Journal, JSON ; Tester, Annuler, Enregistrer (« modifié » par comparaison canonique du JSON) |
| `lieux` | Étages (nom, niveau), pièces par étage ou sans étage, extérieurs ; objets par étage et par pièce, objets sans lieu à ranger. Identifiant tiré du nom au premier enregistrement, puis fixe |
| `objets` | Catalogue, état résumé, filtre, lieu modifiable sur place |
| `journal` | Exécutions (filtre par automatisme, détails : entrée, trace, actions et décisions) |

Graphe : palette « Maison » de 5 nœuds personnalisés (`createJdmNode` + rendu propre :
résumé avec le nom de l'objet, alerte « lecture seule » / « protégé », formulaire repliable
avec sélecteur de rôles et d'objets) ; nœuds Function et sous-graphes retirés de la palette ;
panneau Objets (rôles, « + lire », « + commander », catalogue « + rôle ») ; simulateur
branché sur `POST /api/simuler` (moteur Rust ; requête JSON5 éditable avec le déclencheur
et l'état réel), trace affichée par l'éditeur GoRules, bandeau des actions et décisions,
« ajouter comme test ». Renommer un rôle le renomme partout (nœuds, gabarits
`objets.<rôle>`, déclencheurs, tests).

Banc : `scripts/home-rules-page-bench` (Chrome sans écran, contre l'instance d'essai) —
**36 vérifications sur 36** le 17/12. Critère du plan vérifié : un automatisme créé
entièrement dans la page et le même écrit à la main donnent le même fichier (aux
identifiants et positions de nœuds près) et les mêmes décisions ; enregistrer sans rien
modifier ne crée pas de version. Contrôle en lecture seule sur le service en place (8092) :
5 pages ouvertes, aucune erreur JavaScript, aucune requête d'écriture. PID de production
inchangés.

### 2.5 Étape 5 — A3 à A6 (en observation depuis le 17/12, 18:30Z)

Fichiers dans `contrib/home-rules/exemples/`, tous en `observation`, 18 cas de test sur 18
avec le nouveau binaire (`home-rules verifier exemples/*.json`) ; contre-essai : un message
ou une variable attendus faux font bien échouer le test. Seuils calibrés sur l'historique
de `daly-bms-server` (`/api/v1/matter/nodes/<id>/history`, disponible depuis le 16/12
19:11 seulement, soit 23 h) :

| Fichier | Objets | Déclencheurs | Effet | Mesuré sur 23 h |
|---|---|---|---|---|
| `bouilloire-arret` (A3) | bouilloire `matter:21` | `power_w` > 1000 (variable `chauffe`) ; `power_w` < 5 pendant 120 s | prise coupée si `chauffe` ; il faut ensuite rallumer la prise avant la chauffe suivante | 5 chauffes à ≈ 1368 W de 1,5 à 11 min, retour direct à 0 W |
| `lave-linge-fin` (A4) | lave-linge `matter:3` | `power_w` > 50 (variable `en_cycle`) ; `power_w` < 3 pendant 180 s | message Telegram « cycle terminé » | aucun cycle ; veille 0 à 1,6 W ; indisponible jusqu'à 13 min. Les 3 min sont à confirmer au premier cycle observé |
| `presence-sdb2` (A5) | présence `matter:11`, éclairage SDB2 `matter:7` (même pièce) | `occupied` = true ; `occupied` = false pendant 600 s | allumer si `illuminance_lx` < 30 ; éteindre | ce capteur relève toujours 0 lx (la condition est toujours vraie) ; présences de 0,4 à 1,7 min |
| `surveillance-froid` (A6) | Frigo 3 `matter:8`, P3 congélateur `matter:25` | `disponible` = false pendant 1800 s ; `power_w` < 1 pendant 7200 s (chacun) | message Telegram, jamais de commande | Frigo 3 jamais sous 1,4 W (compresseur arrêté < 5 W jusqu'à 88 min) ; P3 à 0 W au plus 29,8 min ; indisponibles au plus 2,6 min |

Simulation de A6 sur l'état réel (service en place, rien d'envoyé) : « ⚠️ Prise 401 Frigo 3
injoignable depuis 30 min. » (le gabarit `objets[declencheur.objet].nom` est rendu par le
moteur).

Installé le 17/12 à 18:27Z avec l'accord de l'utilisateur (binaire `c731730a…`, 12 tests
unitaires ; `home-rules` seul redémarré, PID 367876 → 378959, PID de production
inchangés) :
- `POST /api/automatismes` refuse un identifiant existant (409) au lieu de le remplacer ;
- les cas de test comparent `variables`, `maison`, `notifications`, `minuteries` et
  `annuler_minuteries` à ce qui est réellement retenu (sortie du graphe **et** effets des
  nœuds personnalisés) ; avant, seule la sortie brute était comparée, et un test ne pouvait
  pas vérifier une notification ou une variable posée par un nœud ;
- éditeur : « Ajouter la dernière simulation » reprend aussi les variables d'entrée et les
  notifications et variables produites ;
- Telegram : secret `/etc/home-rules/telegram.secret` (root 0600, recopié par script depuis
  `alerts.telegram_token` / `alerts.telegram_chat_id` de `/etc/daly-bms/config.toml`, sans
  affichage), passé au service par
  `/etc/systemd/system/home-rules.service.d/telegram.conf` (`LoadCredential`) ;
  `/api/sante` → `telegram: true` ; jeton et conversation validés par `getChat` (lecture
  seule, aucun message envoyé). Aucun message n'est encore parti : le premier viendra d'A4
  ou A6 une fois actifs ;
- `[lieu]` repris de `energy_manager.open_meteo` : contexte `soleil` = lever 07:58,
  coucher 16:52 le 17/12 ;
- sauvegardes : `/etc/home-rules/config.toml.bak-20261217-avant-telegram`,
  `/usr/local/bin/home-rules.bak-20261217-avant-409`. Retour arrière : les remettre,
  retirer le fichier complémentaire, `daemon-reload`, redémarrer `home-rules`.

Vérifié sur le service en place : `POST` de `bouton-chambre` existant → 409, aucune
version ajoutée ; A3 à A6 créés en observation, 11 cas de test sur 11 ; `/api/sante` :
6 automatismes (2 actifs, 4 en observation).

### 2.6 Lieux et configuration (17/12, accord de l'utilisateur)

- **Identifiants des lieux** : une pièce rattachée à un étage prend
  `<étage>-<nom>` (`etage-3-cuisine`), un étage ou un extérieur son nom (`jardin-4`).
  Bouton « Recalculer les identifiants » dans la page Lieux (changements listés avant
  d'appliquer, objets rangés aux mêmes endroits, rien d'écrit avant « Enregistrer »). Appliqué
  aux lieux saisis : 18 identifiants changés (ex. `chambre-1-2` → `etage-3-chambre-1`,
  `jardin-2` → `jardin-4`), 16 affectations reprises ; sauvegarde
  `/var/lib/home-rules/lieux.json.bak-20261217-avant-identifiants`. Aucun graphe n'écrivait
  d'identifiant de lieu en dur (`bouton-chambre` passe par `{{ objets.lampe.lieu }}` : la
  simulation du bouton 2 vise `etage-3-chambre-1`, développée en `matter:2`). Banc : 38/38.
- **`/etc/daly-bms/config.toml`** (jeton Telegram, clés) : était en 777 ; maintenant 640
  `pi5compute:dalybms` (lu par `daly-bms`, utilisateur `dalybms`, et `energy-manager`,
  utilisateur `pi5compute` ; illisible pour les autres utilisateurs de service). Ses copies
  `config.toml.*` et l'ancien `Config.toml` : 600 root. Aucun service redémarré. Une copie
  faite avec `cp -a` depuis un fichier venu de Windows remettrait 777 : utiliser `cp` (garde
  les droits de la cible) ou `install -m 640 -o pi5compute -g dalybms`.

### 2.7 Fusion et déploiement du lien du menu (17/12, accord de l'utilisateur)

- `main` avancé de `0746b43` à `47e2d7a` (6 commits home-rules, sans commit de fusion) ;
  `C:\Daly-BMS-Rust` avancé de même (sa branche et ses fichiers non suivis intacts).
- Entre `be9cb2b` (code en production) et `main`, rien d'autre ne touchait `crates/`,
  `Cargo.*`, `Makefile` ni les unités : le déploiement n'a ajouté que `base.html`.
  `contrib/home-rules` n'est pas membre de l'espace de travail Cargo.
- `bash scripts/deploy-pi5.sh` (sans `--apply-config`) sur le Pi5 à 18:42Z, journal
  `/home/pi5compute/deploy-20261217-menu-home-rules.log` : `daly-bms` redéployé (binaire),
  arrêt gracieux puis relance en 1 s, `metrics-store` ouvert aussitôt (l'avertissement
  « init non détectée » du script est une fausse alerte : la ligne est au journal), 3 BMS en
  ligne, bilan Telegram de 21:00 envoyé. `energy-manager` : binaire inchangé, mais relancé
  avec `daly-bms` (son unité est `PartOf=daly-bms.service`) — normal à chaque déploiement de
  `daly-bms`. Le script s'arrête ensuite à l'étape Grafana (401 sur l'API Grafana, connu),
  après le déploiement des binaires ; `grafana-server` relancé. Aucun avertissement ni erreur
  dans `daly-bms` et `energy-manager` depuis. Autres PID de production inchangés.
- Vérifié dans Chrome sur `http://192.168.1.141:8080/dashboard` : entrée « 🧩 Règles de la
  maison » (menu Principal), lien `http://192.168.1.141:8092/`, ouvre l'éditeur.

## 3. Suite

1. **Observer A3 à A6** dans le journal (page Journal ou
   `GET /api/journal?automatisme=…&details=true`) : premier cycle de lave-linge (le message
   serait-il parti au bon moment, sans fin de cycle prématurée ?), chauffes de la
   bouilloire, entrées et sorties de la salle de bain SDB2 ; puis les passer en actif un
   par un avec l'utilisateur. A6 (surveillance seule) peut passer en actif dès que
   l'utilisateur le souhaite : c'est lui qui enverra le premier message Telegram.
2. Liaisons des autres boutons (B1 canaux 2-3, B2, B3) : choix de l'utilisateur, dans
   l'éditeur (dupliquer `molette-b1-canal1`).
3. Étapes 6 et 7 du plan.

## 4. Pièges relevés

- `br"…"` (chaînes d'octets) n'accepte pas les accents : la première compilation des tests a
  échoué pour cela.
- Un gabarit `{{ niveau }}` d'un nœud personnalisé peut rendre du texte : `runtime::extraire`
  ramène une `valeur` numérique en texte à un nombre.
- Le moteur zen ne transmet un effet de nœud personnalisé que par la trace : l'évaluation
  demande donc toujours la trace (coût inclus dans les mesures ci-dessus).
- Copie de travail du Pi5 alimentée par `tar` depuis `C:\Daly-home-rules\contrib\home-rules`
  (arbre de travail git séparé, branche `feat/home-rules`, pour ne pas changer la branche des
  autres sessions dans `C:\Daly-BMS-Rust`).
- Éditeur servi en `http://` (origine non sécurisée) : `crypto.randomUUID` absent (utilisé
  par `jdm-editor`) → remplacé dans `src/amorce.ts` ; l'en-tête COOP est ignoré par Chrome
  (avertissement en console, attendu) ; le WASM de l'éditeur n'a pas besoin de
  `SharedArrayBuffer`.
- `jdm-editor` appelle `renderPanel({})` comme une fonction : elle doit rendre un élément
  (`() => <Panneau />`), sinon erreur React n° 310 à l'ouverture d'un panneau.
- Le `DiffEditor` de `@monaco-editor/react` libère ses modèles avant que Monaco ne les
  détache : modèles gardés au démontage puis libérés juste après (`Versions.tsx`).
- `DecisionGraph` appelle `onChange` au montage et à chaque mesure de nœud : la détection
  de modification compare le JSON canonique (clés triées), pas les appels.
- Les nœuds GoRules ont une largeur fixe de 220 px ; le nœud Function est masqué dans la
  palette par CSS (`nth-child(5)`, à revérifier à chaque mise à jour de `jdm-editor`) et
  retiré du graphe s'il y est déposé.
- Le serveur écrit les fichiers avec les clés triées (serde_json sans `preserve_order`) :
  comparer des automatismes par JSON canonique.
- Lancer un processus en arrière-plan par SSH : `setsid nohup … < /dev/null &`, sinon la
  session SSH reste ouverte.
- Les attentes « tenu pendant `pendant_s` » sont en mémoire : un redémarrage du service les
  efface, et un état déjà vrai au démarrage ne déclenche pas (les messages conservés
  établissent l'état sans déclencher). Exemple : une prise déjà injoignable au redémarrage
  ne produit pas le message d'A6 tant qu'elle n'est pas revenue puis repartie.
- Les cas de test ne voyaient que la sortie brute du graphe : les effets des nœuds
  Variable et Notification n'y figurent pas (corrigé dans le binaire `c731730a…`).
