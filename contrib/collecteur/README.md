# santuario-collecteur

Collecteur d'événements du socle (plan `docs/PLAN-socle-supervision.md`, phase 3). Il écoute
le broker du Pi5, enregistre les événements au format `socle.evenement/1`
(`docs/contrats-socle.md` § 5) dans une base SQLite, et assemble les traces de décision
(§ 6). Il ne publie rien et ne commande aucun appareil.

## Sources

| Sujet | Événement |
|---|---|
| `santuario/socle/evenements/<service>` | événement natif, validé (`Evenement::valider`) puis enregistré ; refusé s'il ne respecte pas le contrat |
| `santuario/toshiba_rules/config` (retenu) | `changement` par unité modifiée (`toshiba:<unité>`) ou réglage commun (`toshiba:budget`), avec le diff lisible, les versions et l'état de la règle après |
| `santuario/toshiba_rules/status` | `note` d'energy-manager à chaque changement d'état de la règle d'une unité (mode, action, suspension, délestage, texte sans les températures) ; `decision` pour chaque entrée nouvelle de son journal (`events`) |
| `santuario/toshiba/<unité>/command` | `commande`, rattachée à l'événement natif de son émetteur s'il en publie un |
| `santuario/toshiba/<unité>/state` | `relecture` de la commande en attente : `donnees.conforme`, `voulu`, `relu`, `delai_ms` |
| `santuario/toshiba/<unité>/availability` | `disponibilite` au changement |
| `santuario/home-rules/decision/<appareil>` | `decision` de home-rules quand la valeur, la raison, l'état ou la trace change ; avec un `trace_id` valide, premier maillon de cette trace (étape `decision`), que reprennent la décision et la commande d'energy-manager qui l'appliquent |

**Appariement.** Un événement natif qui décrit la même commande (même appareil, même charge)
ou le même changement (même cible) qu'un message vu sur MQTT, à moins de 3 s d'écart, le
complète :
- la commande garde la trace et l'émetteur de l'événement natif, puis reçoit sa relecture ;
- le changement réunit le diff calculé par le collecteur et l'auteur et l'origine donnés par
  l'émetteur (adresse, navigateur, page).

Sans événement natif, la commande ou le changement est enregistré avec « émetteur non
signalé ».

**Relecture.** Elle est conforme dès qu'un état publié reprend toutes les valeurs commandées
(`power_level` est relu dans `pwr_level`). Au bout de 35 s, le dernier état relu donne une
relecture non conforme. Si aucun état n'est arrivé, la trace signale `relecture_absente`.

La mémoire de déduplication (dernière configuration, dernier état de chaque règle, dernière
entrée du journal d'energy-manager, disponibilités, décisions de home-rules) est gardée en
base : un redémarrage du collecteur ne recrée pas d'événements. Un changement de
configuration survenu pendant un arrêt est enregistré à la reconnexion, avec la mention
« constaté à la connexion du collecteur ».

## API (boucle locale, `127.0.0.1:8095`)

- `GET /api/v1/socle/evenements?appareil=&debut=&fin=&types=&sources=&limite=` : du plus
  récent au plus ancien. `debut` et `fin` sont en ms Unix, `[debut, fin[`. `types` et
  `sources` sont des listes séparées par des virgules. `limite` vaut 200 par défaut,
  5000 au plus.
- `GET /api/v1/socle/traces?appareil=&instant=&avant_min=30&apres_min=5` :
  - les traces de l'appareil qui ont un événement dans la fenêtre, assemblées avec leurs
    anomalies ;
  - le contexte à `instant` : dernier état de la règle, dernières décisions d'energy-manager
    et de home-rules, derniers changement, commande, relecture et disponibilité ;
  - `journal_depuis` : le plus ancien événement en base.
- `GET /api/v1/socle/collecteur` : nombre d'événements, bornes, compte par type.

## Installation (Pi5)

```sh
cargo build --release            # binaire target/release/santuario-collecteur
sudo install -m 755 target/release/santuario-collecteur /usr/local/bin/
sudo install -m 644 santuario-collecteur.sysusers /usr/lib/sysusers.d/santuario-collecteur.conf
sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-collecteur
sudo install -m 644 config.example.toml /etc/santuario-collecteur/config.toml
sudo install -m 644 santuario-collecteur.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now santuario-collecteur
```

Retour arrière : `sudo systemctl disable --now santuario-collecteur`. Aucun autre service n'en
dépend pour fonctionner : la vue Chronologie et l'outil MCP indiquent alors que le journal est
indisponible.

L'identifiant MQTT (`client_id`) est propre au collecteur. Une instance d'essai doit en
prendre un autre, jamais celui d'un service en production.
