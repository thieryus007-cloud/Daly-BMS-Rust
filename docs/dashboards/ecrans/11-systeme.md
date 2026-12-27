# Écran Système

**Question** : l'installation informatique va-t-elle bien ?

| | |
|---|---|
| Route | `/systeme` |
| Sujet | `systeme` ; `GET /etat` |
| Lot | 7 |

**Lecture seule, sans exception** : aucun redémarrage, aucune mise à jour, aucune commande système d'ici.

---

## 1. En-tête

`h1` « Système » ; phrase : « Tout fonctionne. » ; sinon la première qui s'applique : « home-rules ne
répond plus. », « Un routeur Thread ne répond plus. », « Le disque du Pi5 est plein à 91 %. »

---

## 2. Cartes

| Carte | Largeur | Contenu |
|---|---|---|
| Le Pi5 | 6 | processeur, température, mémoire, disque, en `Jauge`, avec les seuils de 02 § 10 ; « En marche depuis 5 jours » ; charge |
| Les services | 6 | un rang par service : nom en clair, « Répond, vu il y a 2 s », ou « Muet depuis 18:42 » |
| Réseaux radio | 6 | Matter (« 25 appareils sur 30 ») ; 4 routeurs Thread ; 4 relais Bluetooth : en ligne, lieu, dernière nouvelle, signal en mots (« bon » ≥ −65 dBm, « moyen » ≥ −80, « faible ») |
| Ces écrans | 6 | version, « 3 écrans ouverts », dernières commandes (20, avec origine et résultat), « Commandes activées » |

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

Un service sans source dans `systeme` ne s'affiche pas : rien n'est supposé en marche.

**Liens** vers les pages existantes : Moniteur, Console, Journaux, Réglages, Grafana, Matter, Bluetooth.

---

## 3. À vérifier

1. Aucun identifiant matériel dans le sujet (`aucun_identifiant_materiel`), notamment pour les routeurs
   Thread et les relais Bluetooth.
2. Un service coupé dans le faux amont : « Muet depuis… » en moins de 60 s, la phrase change.
3. Noms des routeurs : « otbr-1 · RDC ». Un routeur sans lieu n'invente rien.
