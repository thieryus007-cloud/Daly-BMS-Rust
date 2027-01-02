# home-rules

Moteur de règles de la maison sur le Pi5 : chaque automatisme est un graphe de décision
GoRules (format JDM, crate `zen-engine` 2.1.8), déclenché par les états et les appuis publiés
sur MQTT par `matter-gateway` et `ble-gateway`, et par les objets en lecture seule décrits dans
la configuration (`[[objets_mqtt]]` : énergie Victron, chauffe-eau, irradiance, climatiseurs ;
`[mppt]` : chargeurs solaires réunis ; `[[relais]]` : valeurs republiées sur MQTT ;
`[publication] sujets` : sujets où un bloc `Publication` publie un document, voir
`config.example.toml`). Un automatisme = un fichier
JSON (le graphe et la clé `santuario` : rôles, déclencheurs, état, tests), écrit à la main ou
dans l'éditeur. Un automatisme peut aussi être un programme Logic-Mesh (crate `logic-mesh`
2.1.1 : blocs reliés qui tournent en continu, clé `programme`), avec les mêmes garde-fous,
états et journal ; son bloc `DecisionTable` évalue une version d'un graphe comme table de
décision : contrat dans TRANSITION § 5, exemple `exemples/bouilloire-programme.json`. Son
bloc `Publication` publie un document composé par une table (exemple
`exemples/toshiba-reglages-programme.json` : la configuration des règles Toshiba lue par
energy-manager).

L'enceinte (`musique:enceinte`, service `contrib/musique`) se commande comme un objet ; modèles
`exemples/modele-musique-*.json`, sans déclencheur (docs/PLAN-musique.md § 13).

Le chauffe-eau (`lg:chauffe-eau`) prend un mode pour une durée : actions `Turbo`, `Pompe à chaleur`, `Arrêt`
(valeur : heures) et `Auto` (retour à la logique), tenues par energy-manager (docs/app-energy-manager.md,
« Mode manuel ») ; boutons dans `exemples/chauffe-eau-programme.json`.

Le mode de la maison (`maison:mode` : `present`, `absent`, `nuit`, `vacances`) est tenu par ce service
(`src/mode_maison.rs`) : document retenu `santuario/maison/mode` (`mode`, un booléen par mode, `depuis_ts`, `par`).
Il se choisit par `POST /api/maison/mode {"mode","par"}` (écran Accueil), par un automatisme
(`{"objet": "maison:mode", "action": "nuit"}`), ou par MQTT, `santuario/maison/mode/demande/<mode>` `ON`/`OFF` :
c'est ce qu'écrivent les interrupteurs de la passerelle HomeKit, donc Siri et les automatisations de présence
d'Apple. `OFF` n'agit que sur le mode en cours et rend « présent ». Ce que chaque mode entraîne est une table :
`exemples/mode-maison.json` ; `exemples/modele-absence-mouvement.json` prévient d'un mouvement pendant une absence.

- Plan : [docs/PLAN-moteur-regles-maison.md](../../docs/PLAN-moteur-regles-maison.md)
- État, contrat des graphes, API, reprise : [docs/TRANSITION-home-rules.md](../../docs/TRANSITION-home-rules.md)
- Exemples avec leurs cas de test : `exemples/`

```bash
# Pi5, copie de travail sur le NVMe (jamais pendant un build de production)
. ~/.cargo/env
nice -n 19 cargo test --release -j 2
nice -n 19 cargo build --release -j 2
./target/release/home-rules verifier exemples/*.json     # structure, graphe, cas de test
./target/release/home-rules mesurer exemples/molette-b1-canal1.json 2000
./target/release/home-rules --config /etc/home-rules/config.toml
```

Éditeur (`ui/`, servi par le service depuis `[http] ui` sur :8092), avec l'éditeur graphique
des programmes (`editeur-programmes/`, servi sous `/programmes`) — construits sur le PC :

```bash
cd ui && npm ci && npm --prefix ../editeur-programmes ci
npm run build                             # tsc, vite build → dist/, puis dist/programmes/
cd dist && tar cf - . | ssh pi5compute@192.168.1.141 \
  'sudo rm -rf /usr/local/share/home-rules/ui && sudo mkdir -p /usr/local/share/home-rules/ui && sudo tar xf - --no-same-owner -C /usr/local/share/home-rules/ui'
```

Banc de l'éditeur dans Chrome : `scripts/home-rules-page-bench/` (instance d'essai sur :8093,
jamais le service en place).

Tout nouvel automatisme commence en `observation` : le graphe tourne, les actions sont
journalisées, rien n'est envoyé. Passer en `actif` exige que ses cas de test réussissent.
