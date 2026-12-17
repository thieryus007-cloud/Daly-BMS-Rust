# Transition — home-rules, moteur de règles de la maison (GoRules ZEN)

Document de reprise pour une nouvelle conversation. Plan complet :
[PLAN-moteur-regles-maison.md](PLAN-moteur-regles-maison.md) (à lire d'abord, § 0 = règles de
travail). Code : `contrib/home-rules/`, branche `feat/home-rules` (une seule branche, fusion
dans `main` avec l'accord de l'utilisateur).

État au 17/12/2026, fin de journée : **étapes 1 et 2 du plan faites**. Le service
`home-rules` est **installé en service systemd sur le Pi5** (accord de l'utilisateur du
17/12), tous ses automatismes en observation : aucune commande n'a été envoyée à un appareil.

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
  `/usr/local/bin/home-rules` (compilé depuis 48cfc0e), configuration
  `/etc/home-rules/config.toml` (= `config.example.toml`, sans secret, sans `[lieu]` ni
  `[telegram]`), données `/var/lib/home-rules/` (`automatismes/`, `home-rules.db`,
  `lieux.json` quand les lieux seront saisis). Pas de page encore : `/` répond par une page
  d'attente, l'API est joignable depuis le réseau local (`http://192.168.1.141:8092/api/sante`).
- L'essai lancé à la main (15:52Z, `/mnt/nvme/pi5-home/home-rules/essai/`) est arrêté ; son
  dossier reste comme copie de test.
- 31 objets connus, déclencheurs armés 5 s après la connexion, statut `online` sur
  `santuario/home-rules/status`, compteurs sur `santuario/home-rules/stats` (conservés),
  14 Mo de mémoire.
- Automatismes chargés, **tous deux en observation** : `molette-b1-canal1` (B1 `matter:27`
  canal 1 → Lumière Thiery `matter:2`) et `bouton-chambre` (BILRESA chambre `matter:5`).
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

## 3. Suite

1. **Fin de l'étape 2** : appuis réels sur la molette B1 canal 1 et le BILRESA chambre (par
   l'utilisateur) ; attendu dans `GET /api/journal?details=true` : une exécution par geste
   terminé, `decision: observation`, 0 commande envoyée. Relever aussi quels événements la
   molette émet pendant une rotation (`multi_press_ongoing` ?) dans le journal de la
   passerelle ou `mosquitto_sub -t 'santuario/matter/node/27/event'`.
2. **Telegram et soleil** : secret Telegram dans un fichier root 0600 lu par
   `LoadCredential` (jeton et conversation copiés depuis la configuration du bot existant,
   jamais dans le dépôt ni dans le chat), section `[telegram]` ; `[lieu]` (latitude,
   longitude) pour les déclencheurs « soleil », jamais dans le dépôt.
3. **Étape 4 — éditeur** (`contrib/home-rules/ui`, Vite + React 18 + `@gorules/jdm-editor`
   1.52.0) servi par le service depuis `[http] ui` :
   - liste des automatismes (état, dernier déclenchement, erreurs, bascule
     inactif/observation/actif) ;
   - éditeur de graphe avec palette des nœuds personnalisés (`createJdmNode`, sélecteur
     d'objets et de rôles tiré de `/api/objets`), panneau des rôles et des déclencheurs,
     schéma JSON de l'entrée pour la complétion ;
   - simulateur branché sur `POST /api/simuler` (moteur Rust, pas le WASM de l'éditeur) ;
   - tests, versions, journal ;
   - **lieux** : étages, pièces, extérieurs, affectation des objets, vue des objets par étage
     et par pièce (`/api/lieux`).
   Puis le lien dans le menu de `daly-bms-server`.
4. Étape 3 (boutons actifs) quand l'utilisateur aura fait ses liaisons dans l'éditeur.
5. Étapes 5 à 7 du plan.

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
