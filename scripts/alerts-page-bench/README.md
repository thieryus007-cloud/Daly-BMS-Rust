# Banc de test de la page Alertes

Teste la page `/dashboard/alerts` (vues Graphe, Indicateurs et Journal, éditeur des règles,
routage) dans Chrome sans écran, sur le PC, sans toucher à la production.

`daly-bms-server` ne compile pas sous Windows et un second serveur ne doit pas tourner sur le Pi5 :
le banc rend donc le template lui-même et simule les points d'API d'édition.

| Fichier | Rôle |
|---------|------|
| `render.py` | Rend `templates/alerts.html` comme Askama (blocs de `base.html`, `include`, `alerts_enabled`). Refuse une séquence Askama dans le JavaScript |
| `server.mjs` | Serveur local : la page rendue, `/static/vendor/` depuis le dépôt, les `GET /api/…` relayés au Pi5 (lecture seule). Points d'édition simulés en mémoire (`/rules` POST, `/validate`, `/versions…`, `/restore`, `/reload`), avec la validation et les messages du serveur. Routage simulé aussi : `GET /routing`, `GET /silences`, `POST /routing/preview`, `POST /silences`, `POST /silences/{id}/expire`. Une alerte native déclenchée fictive (`cell_imbalance`, BMS `0x02`, `FAKE_FIRING`) s'ajoute à l'état relayé, pour tester les alertes en cours et le chemin. Tout autre `POST` est refusé (403) : rien n'est écrit en production |
| `routing-mock.mjs` | Portage en JavaScript du routage du serveur (`alert_routing.rs`) pour le banc : correspondances, validation et messages d'erreur, choix des routes, inhibition, lecture stricte de `routing` (comme serde), rendu TOML, validation et correspondance des silences |
| `test.mjs` | Parcours complet (126 vérifications) : lecture, graphe ReactFlow (nœuds réellement visibles), édition, erreurs rattachées aux nœuds, enregistrement, versions, restauration, nouvelle règle, notify, expression libre, vues, thème sombre, recadrage en 420 px, commandes cliquables ; routage en lecture (nœuds, testeur, chemin), silences (création, levée), édition du routage (routes, inhibition, erreurs, enregistrement), enregistrement des seules règles sans perte du routage, écritures limitées à `/api/v1/alerts/`, adresse changée sans rechargement (`#routage`, `#bms:…`, `#journal`, précédent ; `#encours` mène à l'application) |

## Lancer

Prérequis : Node.js 20 ou plus, Python 3, Chrome.

```bash
cd scripts/alerts-page-bench
npm install                      # puppeteer-core seul (pas de navigateur téléchargé)
python render.py ../../crates/daly-bms-server/templates alerts.rendered.html
node server.mjs alerts.rendered.html ../../crates/daly-bms-server/static/vendor http://192.168.1.141:8080 &
mkdir -p shots && node test.mjs shots
```

- `CHROME` : chemin de Chrome si ce n'est pas `C:/Program Files/Google/Chrome/Application/chrome.exe`.
- `MOCK_QUERY=1` (serveur) : valeurs PromQL simulées, pour tester sans le Pi5 ou pendant la
  réparation du metrics-store après une coupure (sans cette variable, une requête PromQL en échec
  sur le Pi5 retombe aussi sur ces valeurs).
- `PORT` : port local (8099 par défaut).
- `python render.py … disabled` : rendu avec l'AlertEngine désactivé.

Le serveur repart d'un état vide à chaque `test.mjs` (`/__reset`, routage et silences compris) ;
`/__posts` liste les requêtes d'écriture reçues. Les captures d'écran vont dans le dossier passé à `test.mjs`.
