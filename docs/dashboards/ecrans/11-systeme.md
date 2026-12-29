# Écran Système

**Question** : l'installation informatique va-t-elle bien ?

| | |
|---|---|
| Route | `/systeme` |
| Sujet | `systeme` ; `GET /etat`, `GET /commandes?limite=20` |
| Lot | 7 |

**Lecture seule, sans exception** : aucun redémarrage, aucune mise à jour, aucune commande système d'ici.

---

## 1. En-tête

`h1` « Système » ; `phrase` : « Tout fonctionne. » ; sinon la première qui s'applique : « « Automatismes » ne répond
plus. » (« Deux services ne répondent plus. »), « Un routeur Thread ne répond plus. », « Un relais Bluetooth ne répond
plus. », « Le disque NVMe du Pi5 ne répond plus. », « Le disque du Pi5 est plein à 91 %. », « Le Pi5 est trop chaud : 81 °C. »

---

## 2. Cartes

| Carte | Largeur | Contenu |
|---|---|---|
| Le Pi5 | 6 | processeur, température, mémoire, disque système, disque NVMe (« — » s'il n'est pas monté), en `Jauge`, avec les seuils de 02 § 10 ; « En marche depuis 5 jours » ; charge |
| Les services | 6 | un rang par service : nom en clair, « Répond, vu il y a 2 s », « Muet depuis 18:42 », « Ne répond pas » si la dernière nouvelle n'est pas connue, ou « Inconnu pour le moment » |
| Réseaux radio | 6 | Matter (« 25 appareils sur 30 ») ; 4 routeurs Thread ; 4 relais Bluetooth : mêmes mots, lieu, signal des relais (« bon » ≥ −65 dBm, « moyen » ≥ −80, « faible ») ; un relais s'appelle « Relais 1 » |
| Ces écrans | 6 | version, écrans ouverts, commandes activées ou non, 20 dernières commandes avec origine et résultat, liens de diagnostic |

**Noms en clair** (`[maison.services]`) :

| Service | À l'écran |
|---|---|
| daly-bms-server | Mesures et alarmes |
| home-rules | Automatismes |
| energy-manager | Règles d’énergie |
| matter-gateway | Appareils Matter |
| ble-gateway | Capteurs Bluetooth |
| santuario-planificateur | Plan d’énergie |
| santuario-collecteur | Mémoire des événements |
| santuario-musique | Musique |
| mosquitto | Messagerie interne |
| venus-mqtt | Boîtier Victron |
| go2rtc | Vidéo des caméras |
| remootio-mqtt-rs | Garage |
| santuario-mcp | Accès de Claude |
| smbd | Dossier partagé de musique |
| grafana-server | Courbes Grafana |
| nginx | Accès web |
| chrony | Heure |

**Ce qui montre qu'un service vit** (rien n'est supposé en marche : sans preuve, il ne s'affiche pas) :

| Services | Preuve | Muet |
|---|---|---|
| Mesures et alarmes, Automatismes, Règles d’énergie | ils répondent à nos relevés | 45 s sans réponse |
| Mémoire des événements, Musique | home-rules relaie leur réponse | deux relevés de suite en échec |
| Plan d’énergie | son plan a moins de 2 h | plus vieux, ou relevé en échec |
| Appareils Matter, Capteurs Bluetooth | état tenu par daly-bms-server | `status` autre que `online` |
| Messagerie interne, Boîtier Victron et les suivants | moniteur du Pi5 | `active` faux |

Un service ou une radio qu'on ne voit qu'à travers un service muet est « inconnu », pas en panne : la phrase ne nomme
que la cause. Seuls la température et les disques du Pi5 ont un seuil ; un processeur occupé n'est pas un défaut.

**Liens** vers les pages existantes : Moniteur, Console, Journaux, Réglages, Grafana, Matter, Bluetooth.

---

## 3. À vérifier

1. Aucun identifiant matériel dans le sujet (`aucun_identifiant_materiel`), notamment pour les routeurs
   Thread et les relais Bluetooth.
2. Un service coupé dans le faux amont, entier ou relayé : « Muet depuis… » en moins de 60 s, la phrase change.
3. Noms des routeurs : « otbr-1 · RDC ». Un routeur sans lieu n'invente rien.
