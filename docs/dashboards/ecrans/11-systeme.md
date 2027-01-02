# Écran Système

**Question** : l'installation informatique va-t-elle bien ?

| | |
|---|---|
| Route | `/systeme` |
| Sujet | `systeme` ; `GET /etat`, `GET /commandes?limite=20` ; `POST` et `PUT /sauvegardes/{cle}` (§ 3) ; `GET /reseau/moi`, `POST /reseau/mode`, `PUT /reseau/appareils/{id}` (§ 4) |
| Lot | 7 |

**Lecture seule, sauf les sauvegardes (§ 3) et l'accès au Pi5 (§ 4)** : aucun redémarrage, aucune mise à jour, aucune restauration, aucun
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
| Appareils du réseau | 6 | § 4 |
| Les services | 6 | un rang par service : nom en clair, « Répond, vu il y a 2 s », « Muet depuis 18:42 », « Ne répond pas » si la dernière nouvelle n'est pas connue, ou « Inconnu pour le moment » |
| Réseaux radio | 6 | Matter (« 25 appareils sur 30 ») ; 4 routeurs Thread ; 4 relais Bluetooth : mêmes mots, lieu, signal des relais (« bon » ≥ −65 dBm, « moyen » ≥ −80, « faible ») ; un relais s'appelle « Relais 1 » |
| Santé des appareils | 6 | § 5 |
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

L'image du système est aussi copiée sur Data500 : si cette copie manque, la sauvegarde s'affiche en échec avec la raison,
alors que l'image du NVMe est bonne. La liste des copies est celle du NVMe.

Il lit les noms, dates et tailles des copies, jamais leur contenu : elles renferment des mots de passe, l'écran ne permet
donc pas de les télécharger. Le résultat vient de `/var/lib/santuario-sauvegardes/<cle>/etat.json`. Commandes coupées
(`[commandes] actives = false`) : 403. Une sauvegarde déjà en cours : 409. Dossiers réglables sous `[sauvegardes]`
(`copies = ""` retire la carte).

Restaurer se fait sur le Pi5, jamais d'ici : `docs/deploiement-exploitation.md`, « Sauvegardes du Pi5 et restauration ».

---

## 4. Appareils du réseau

Qui peut ouvrir une connexion vers le Pi5. Trois états :

| État | À l'écran | Effet |
|---|---|---|
| observation | « Ouvert à tous ceux du réseau. Chaque appareil qui se connecte au Pi5 est noté ici. » | rien n'est refusé |
| essai | « Fermé à l'essai jusqu'à 14:32 » ; « Tout marche : garder », « Rouvrir à tous » | fermé dix minutes ; sans confirmation, tout se rouvre |
| fermé | « Réservé aux appareils connus. » ; « Rouvrir à tous » | un inconnu ne peut ouvrir aucune connexion TCP, sauf SSH (par clé) et DNS |

- **Appareils** : nom (donné ici, sinon celui du réseau), adresse, services demandés, dernière connexion. « Connu » ou
  « Retirer » ; le crayon donne un nom. Un appareil est reconnu à son adresse matérielle, que l'écran ne montre jamais :
  il n'a ici qu'un identifiant de circonstance.
- **Fermer ne part que d'un écran connu**, ou par Tailscale, et passe toujours par l'essai. La fenêtre nomme les appareils
  vus dans la semaine qui perdraient l'accès.
- **Un refus** paraît dans « À traiter » pendant un jour : « Appareil inconnu refusé : tele-salon ».
- **Ce que cela ne couvre pas** : l'accès par Tailscale (son propre filtre, 01 § 19), l'UDP, et les autres appareils du
  réseau (boîtier Victron, prises, caméras), qui ont leurs propres réglages.

**Qui fait quoi** (`contrib/pare-feu`) : l'application n'a aucun droit sur le pare-feu. Elle écrit
`/var/lib/santuario-maison/reseau/politique.json` (mode, identifiants connus). `santuario-pare-feu`, chaque minute et à
chaque choix, la relit champ par champ, charge la table nftables `pare_feu`, et écrit `/run/santuario-pare-feu/etat.json`.
Sans appareil connu, rien ne ferme. Installation : `sudo sh contrib/pare-feu/installer.sh`. Secours, depuis SSH :
`sudo nft delete table inet pare_feu`, puis « Rouvrir à tous ».

---

## 5. Santé des appareils

Pannes lentes : chaque nuit, le planificateur résume chaque appareil par un nombre et le compare à son habitude
(`contrib/planificateur/src/derives.rs`). La carte n'apparaît qu'avec ses résultats, et disparaît s'ils ont plus de trois jours.

- **Ceux qui s'écartent** d'abord : ce qui a changé, la cause probable, quoi faire, la mesure et l'habitude, et depuis
  quand. Ils sont aussi dans « À traiter » (02 § 5).
- **Les autres** : un rang chacun, avec leur mesure ; « Plus de mesures » pour un appareil muet.
- **En apprentissage** : repliés, « 9 jours sur 10 ».

---

## 6. À vérifier

1. Aucun identifiant matériel dans le sujet (`aucun_identifiant_materiel`), notamment pour les routeurs
   Thread et les relais Bluetooth.
2. Un service coupé dans le faux amont, entier ou relayé : « Muet depuis… » en moins de 60 s, la phrase change.
3. Noms des routeurs : « otbr-1 · RDC ». Un routeur sans lieu n'invente rien.
4. Sauvegardes (`essais/sauvegardes.mjs`) : un appui, une demande ; en cours, réussie, échouée, en retard ; nombre
   borné et gardé après un rechargement ; aucun nom de fichier ni chemin dans la page.
