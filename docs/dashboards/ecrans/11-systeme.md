# Écran Système

**Question** : l'installation informatique va-t-elle bien ?

| | |
|---|---|
| Route | `/systeme` |
| Sujet | `systeme` ; `GET /etat`, `GET /commandes?limite=20` ; `POST` et `PUT /sauvegardes/{cle}` (§ 3) |
| Lot | 7 |

**Lecture seule, sauf les sauvegardes** (§ 3) : aucun redémarrage, aucune mise à jour, aucune restauration, aucun
effacement à la demande.

---

## 1. En-tête

`h1` « Système » ; `phrase` : « Tout fonctionne. » ; sinon la première qui s'applique : « « Automatismes » ne répond
plus. » (« Deux services ne répondent plus. »), « Un routeur Thread ne répond plus. », « Un relais Bluetooth ne répond
plus. », « Le disque NVMe du Pi5 ne répond plus. », « Le disque du Pi5 est plein à 91 %. », « Le Pi5 est trop chaud : 81 °C. »,
« La sauvegarde « Réglages et programmes » a échoué. », « La sauvegarde « Image du système » date de 12 jours. »

---

## 2. Cartes

| Carte | Largeur | Contenu |
|---|---|---|
| Le Pi5 | 6 | processeur, température, mémoire, disque système, disque NVMe (« — » s'il n'est pas monté), en `Jauge`, avec les seuils de 02 § 10 ; « En marche depuis 5 jours » ; charge |
| Sauvegardes | 6 | § 3 |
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

## 3. Sauvegardes

Trois sauvegardes, toutes sur le NVMe du Pi5 (`/mnt/nvme/daly-bms/backups`) :

| À l'écran | `cle` | Contenu | Quand | Gardées (choix) | En retard après |
|---|---|---|---|---|---|
| Réglages et programmes | `reglages` | `/etc`, programmes et pages installés, bases SQLite (automatismes, alertes, écrans, musique), comptes | chaque nuit, vers 3 h 45 | 7 (1 à 30) | 30 h |
| Historique des mesures | `historique` | `metrics.redb`, relue après la copie | chaque nuit, vers 4 h 15 | 3 (1 à 7) | 30 h |
| Image du système | `systeme` | le disque de démarrage entier | le dimanche, vers 3 h | 2 (1 à 4) | 8 jours |

Par sauvegarde : la dernière (heure, taille), la liste des copies au toucher, le nombre à garder (« − », « + »),
« Sauvegarder ». Pendant une sauvegarde : « En cours… », et les trois boutons sont grisés : une à la fois. Un échec
s'affiche avec sa cause, celle du script. Un nombre baissé n'efface rien tout de suite : « Les 2 plus anciennes seront effacées à la
prochaine sauvegarde. » En bas : place prise, place libre, place prévue avec les nombres choisis.

**La rotation ne laisse pas sans copie** : l'ancienne n'est effacée qu'après une nouvelle réussie, et il en reste
toujours une au moins.

**Droits.** Le service web n'a aucun droit sur systemd ni sur les copies. Il écrit dans son propre dossier
(`/var/lib/santuario-maison/sauvegardes`) :

| Fichier | Effet |
|---|---|
| `<cle>.demande` | une unité `.path` lance la sauvegarde ; le contenu n'est pas lu |
| `<cle>.garder` | un nombre, relu et borné par `santuario-sauvegarde.sh` ; hors bornes, la valeur habituelle |

Il lit les noms, dates et tailles des copies, jamais leur contenu : elles renferment des mots de passe, l'écran ne permet
donc pas de les télécharger. Le résultat vient de `/var/lib/santuario-sauvegardes/<cle>/etat.json`. Commandes coupées
(`[commandes] actives = false`) : 403. Une sauvegarde déjà en cours : 409. Dossiers réglables sous `[sauvegardes]`
(`copies = ""` retire la carte).

Restaurer se fait sur le Pi5, jamais d'ici : `docs/deploiement-exploitation.md`, « Sauvegardes du Pi5 et restauration ».

---

## 4. À vérifier

1. Aucun identifiant matériel dans le sujet (`aucun_identifiant_materiel`), notamment pour les routeurs
   Thread et les relais Bluetooth.
2. Un service coupé dans le faux amont, entier ou relayé : « Muet depuis… » en moins de 60 s, la phrase change.
3. Noms des routeurs : « otbr-1 · RDC ». Un routeur sans lieu n'invente rien.
4. Sauvegardes (`essais/sauvegardes.mjs`) : un appui, une demande ; en cours, réussie, échouée, en retard ; nombre
   borné et gardé après un rechargement ; aucun nom de fichier ni chemin dans la page.
