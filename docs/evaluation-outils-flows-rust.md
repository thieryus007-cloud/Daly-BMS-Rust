# Évaluation — alternatives Rust à Node-RED pour le Pi5 (04/12/2026)

Demande de l'utilisateur : un outil de flows de type Node-RED, écrit en Rust, avec une
occupation mémoire et disque minimale, capable de tourner sur le Pi5.

**Décision (04/12/2026) : aucun outil installé.** Analyse consignée sans action.

Suite : [etude-moteur-flux-alertes.md](./etude-moteur-flux-alertes.md) (14/12/2026) étudie
l'intégration d'EdgeLink dans le binaire du Pi5, des alertes façon Alertmanager et l'éditeur
C.A.F.E., avec l'objectif de se passer de Home Assistant.

**Décision ultérieure (15/12/2026)** : l'outil de flux du lot B sera **NeoMind**
([camthink-ai/NeoMind](https://github.com/camthink-ai/NeoMind)) et non EdgeLinkd. Voir
[TRANSITION-alertengine-v2.md](./TRANSITION-alertengine-v2.md) § 4.2.

## 1. Contexte de l'installation

- Node-RED ne tourne plus sur le Pi5. Son rôle est tenu par `energy-manager` (Rust,
  `docs/app-energy-manager.md`), environ **9 Mo** de RAM.
- RAM du Pi5 (relevé du 04/12/2026, 12 h 15) : 4 Go au total, environ 650 Mo utilisés,
  3,4 Go disponibles. Principaux processus : Grafana 288 Mo, journald 137 Mo,
  `daly-bms-server` 116 Mo, `energy-manager` 9 Mo, Mosquitto 8 Mo. La RAM n'est pas une
  contrainte : même Node-RED (100 à 130 Mo) tiendrait.
- Les deux ports RS485 du HAT (`/dev/ttySC0`, `/dev/ttySC1`) ont un seul maître,
  `daly-bms-server`. Un outil de flows ne doit jamais les ouvrir : deux maîtres sur un même
  bus RS485 provoquent des collisions (constaté fin novembre 2026 avec l'écran tactile
  Daly). Il passerait par Mosquitto (relié au GX) et par les API HTTP du Pi5. Les nœuds
  Modbus ne servent donc à rien ici.
- Un deuxième système d'automatisation agissant sur les mêmes appareils que
  `energy-manager` (DEYE, chauffe-eau LG, prises Tongou) risquerait des décisions
  contradictoires.

## 2. Projets examinés

| | Ce que c'est | Licence | Maturité | Mémoire annoncée | Avis |
|---|---|---|---|---|---|
| **EdgeLinkd** | Exécute directement les `flows.json` de Node-RED ; un seul programme qui embarque l'éditeur Node-RED 5.0.9 | Apache-2.0 | 144 étoiles, 263 commits, un auteur principal ; variables de contexte, expressions JSONata et groupes « en cours » | « ≈ 1/10 de Node-RED », sans chiffre absolu | Le seul candidat sérieux |
| **Rust-Red** | Variante d'EdgeLinkd sur un compte GitHub personnel, sous la marque Voltrus ; ajoute Modbus, bases de données, OPC-UA | Apache-2.0 | 2 étoiles, 214 commits ; corrections d'EdgeLinkd reprises à la main | 15 Mo au repos ; 20 Mo contre 126 Mo pour Node-RED (mesure de l'auteur, PC x86) | Non : ce qu'il ajoute (Modbus) est ce qu'il ne faut pas faire ici |
| **Flow-Like** | Plateforme orientée IA ; auto-hébergement par Docker avec PostgreSQL, Redis et gVisor, plus un compte en ligne | BSL 1.1 (code visible, pas open source) | 988 étoiles ; pas de version publiée visible | Non publiée | Non : lourd et hors sujet |
| **Voltrus SCADA** | Supervision industrielle (tableaux de bord, historique, alarmes), pas un équivalent de Node-RED ; Modbus TCP seulement | AGPL-3.0, plus une offre payante | 8 étoiles ; « jeune, petite équipe » selon le projet | Programme de 63 Mo, 14 à 16 Mo au repos (mesure de l'éditeur) | Non : doublon de Grafana, de la page Visualisation, de VRM et de Home Assistant |

Points sur EdgeLinkd :

- Nœuds disponibles : inject, debug, function (JavaScript dans QuickJS), change, switch,
  template, delay, trigger, link, exec, MQTT in/out, HTTP in/out/request, WebSocket, TCP,
  UDP, série, parseurs JSON/XML/CSV/YAML, fichiers. Pas de Modbus, pas de tableau de bord.
- Ne charge pas les nœuds npm de Node-RED ; extensions en Rust, compilées dans le
  programme.
- Binaires annoncés pour plusieurs cibles, dont `aarch64-unknown-linux-gnu`. Leur
  présence et leur fonctionnement sur un Pi n'ont pas été vérifiés.

## 3. Recommandation

1. Ne rien installer tant qu'aucun besoin précis n'apparaît : `energy-manager` couvre
   l'automatisation, avec des tests et des règles modifiables sans redémarrage.
2. Si un éditeur visuel est voulu (petites automatisations, essais rapides) : essayer
   EdgeLinkd sur le Pi5, avec ces garde-fous :
   - un compte système dédié, sans accès aux ports série ;
   - du MQTT d'abord, sur un topic de test, sans commander d'appareil ;
   - une mesure de la RAM réelle sur le Pi5 (le projet ne publie aucun chiffre absolu).
3. Automatisations côté maison : Home Assistant, sur sa propre machine.

## 4. Sources (lues le 04/12/2026)

- EdgeLinkd : <https://oldrev.github.io/edgelinkd/en/>, <https://github.com/oldrev/edgelinkd>
- Rust-Red : <https://rust-red.voltrus.id>, <https://github.com/dzulfikar08/rust-red>
- Flow-Like : <https://flow-like.com/>, <https://github.com/Rheosoph/flow-like>
- Voltrus SCADA : <https://github.com/VoltrusID/voltrus-scada>
