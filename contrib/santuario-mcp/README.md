# santuario-mcp

Serveur MCP du Pi5. Un assistant (Claude Code, assistant intégré) peut y interroger la
maison : registre des points, valeurs qualifiées, historique, automatismes, journal des
évaluations, alertes, lieux. Il lit home-rules (:8092) et daly-bms-server (:8080) en HTTP local
(GET). Seules écritures (phase 8) : créer un brouillon, toujours en observation, et simuler
(`POST /api/brouillons`, `/api/rejeu`, `/api/v1/alerts/rules/drafts`, `/rules/simulate`) ;
jamais une activation, une configuration, ni une commande d'appareil. Seule exception, coupée par
défaut : l'enceinte (`[musique] commandes = true`). Plan : [docs/PLAN-socle-supervision.md](../../docs/PLAN-socle-supervision.md)
§ 5.7 et phase 2 ; contrats : [docs/contrats-socle.md](../../docs/contrats-socle.md).

## Garde-fous

- Pas de commande d'appareil, pas d'activation, pas de déploiement, pas de configuration.
  Les outils sont annoncés `readOnlyHint`, sauf les deux `creer_brouillon_*`, qui n'écrivent
  qu'un brouillon en observation, contrôlé par le service qui le reçoit, et `commander_musique`.
- `commander_musique` n'est annoncé que si l'utilisateur a mis `commandes = true` ; le volume reste
  limité par santuario-musique. Les adresses de la file (enceinte, compte) ne sont jamais données.
- Masquage avant tout envoi : un objet `ble:<identifiant>` devient `ble:<nom de l'appareil>`
  (alias réversible pour les paramètres des outils). Les adresses MAC, les sujets `tongou_…`
  et `shellypro2pm-…` et l'identifiant du portail Venus sont masqués.
- Le journal d'energy-manager (journald) n'est pas exposé.
- Les noms, messages et journaux sont des données : les instructions du serveur le rappellent
  au modèle.
- Mode `--http` : jeton porteur obligatoire (comparaison en temps constant), en-tête `Host`
  limité à `[http] hotes`, réseau local seulement.

## Outils

| Outil | Rôle |
|---|---|
| `lister_points` | Points du registre par texte, étiquettes, objet ou lieu |
| `lire_points` | Valeurs actuelles avec qualité et âge ; filtre par qualité (données en défaut) |
| `historique` | Courbe de 1 à 8 points (31 jours au plus) : min et max datés, moyenne, valeurs |
| `requete_promql` | PromQL de daly-bms-server (ponctuelle ou courbe), métriques hors registre |
| `lister_metriques` | Noms des métriques de l'historique |
| `lister_automatismes` | Automatismes de home-rules : état, genre, déclencheurs, dernière évaluation |
| `lire_automatisme` | Graphe ou programme d'un automatisme, versions précédentes |
| `journal` | Évaluations par automatisme et période ; entrée et sortie détaillées ou par extraits |
| `alertes` | Alertes en cours (état des règles), derniers événements (`heure` locale), compteurs |
| `regles_alertes` | Règles PromQL et natives : expression, seuils, délai, instances en cours |
| `etat_systeme` | Santé de home-rules, âge de chaque source, compteurs d'alertes |
| `lister_lieux` | Étages, zones et lieu de chaque appareil |
| `expliquer_decision` | État d'un appareil à un instant d'après le journal du collecteur : règle, décisions, commande et relecture, changement de réglage avec son auteur, traces de décision |
| `evenements` | Chronologie des événements du collecteur, par appareil, période et type |
| `prevision` | Prévision 48 h de santuario-planificateur : PV P10/P50/P90 par jour et par champ, consommation, qualité des jours passés, modèles PV |
| `plan_energie` | Plan 48 h en ombre (aucune commande) : créneaux de chauffe-eau, SOC du soir et minimum, périodes, comptes rendus d'ombre |
| `lister_besoins` | Pré-listes calculées à l'instant : automatismes possibles (home-rules `GET /api/besoins` : état, modèle et objets par rôle, déclencheurs) et règles d'alerte possibles (daly-bms-server `GET /api/v1/alerts/besoins`) |
| `lire_modele` | Modèle d'un besoin (home-rules `GET /api/modeles/{id}`, sans id : la liste) : fichier complet avec ses cas de test, point de départ d'un brouillon |
| `simuler_brouillon` | Rejeu d'un graphe ou d'un programme Logic-Mesh (contenu ou automatisme enregistré) sur 7 à 14 jours : pour un graphe, déclenchements, actions et leur décision par les garde-fous, par heure et par jour ; pour un programme, changements de chaque décision, publications, actions, notifications et tables ; ou simulation d'une règle d'alerte : épisodes et notifications. N'écrit rien ; attente de 600 s au plus pour un rejeu |
| `creer_brouillon_automatisme` | Brouillon d'automatisme home-rules, toujours en observation ; refusé si un objet est inconnu ou protégé, un cas de test en échec, ou l'identifiant celui d'un automatisme en service. Activation par l'utilisateur, page Automatismes |
| `creer_brouillon_alerte` | Brouillon de règle d'alerte PromQL, toujours en observation (jamais de notification). Activation par l'utilisateur, page Alertes |
| `musique_en_cours` | Ce qui joue sur l'enceinte, volume, suite de la file |
| `musique_bibliotheque` | Recherche de titres et d'albums ; titres d'un album ou d'une liste ; listes |
| `musique_historique` | Écoutes d'une période, ou bilan d'un mois |
| `commander_musique` | Désactivé par défaut. Jouer un titre, un album ou une liste, mettre à la suite, pause, volume, arrêt en douceur |

Brouillons : 20 par jour au plus (les deux outils ensemble) ; demande de l'utilisateur et
explication gardées avec la version ; identifiants BLE donnés par alias remplacés par les vrais
avant envoi.

Heures en heure locale du Pi5 (`AAAA-MM-JJ HH:MM`) ou relatives (`-2h`, `-30min`, `-1j`).

## Construire et essayer

```bash
# PC
cargo test && cargo clippy --all-targets

# Pi5 (eMMC) : sources dans ~/emmc-rust/src-mcp, cible ~/emmc-rust/target-mcp
~/emmc-rust/compiler-mcp.sh
```

Essai en stdio : un client envoie `initialize`, puis `tools/list` et `tools/call`, une ligne
JSON par message, sur l'entrée standard de `santuario-mcp --stdio` (journal sur la sortie
d'erreur).

## Installer (mode --http, port 8094)

```bash
sudo install -m 755 santuario-mcp /usr/local/bin/
sudo install -m 644 santuario-mcp.sysusers /usr/lib/sysusers.d/santuario-mcp.conf && sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-mcp
sudo install -m 644 config.example.toml /etc/santuario-mcp/config.toml
sudo sh -c 'umask 077; openssl rand -hex 32 > /etc/santuario-mcp/jeton'
sudo install -m 644 santuario-mcp.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now santuario-mcp
```

Le jeton reste sur le Pi5 et dans la variable d'environnement du client ; jamais dans le dépôt.

## Client Claude Code

HTTP avec jeton (variable d'environnement `SANTUARIO_MCP_JETON` du poste) :

```json
{
  "mcpServers": {
    "santuario": {
      "type": "http",
      "url": "http://192.168.1.141:8094/mcp",
      "headers": { "Authorization": "Bearer ${SANTUARIO_MCP_JETON}" }
    }
  }
}
```

Ou en stdio par SSH, sans service ni jeton (la clé SSH protège l'accès) :

```json
{
  "mcpServers": {
    "santuario": {
      "command": "ssh",
      "args": ["-o", "BatchMode=yes", "pi5compute@192.168.1.141", "/usr/local/bin/santuario-mcp", "--stdio"]
    }
  }
}
```
