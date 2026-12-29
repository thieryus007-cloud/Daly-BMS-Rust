# 05 — Caméras, portier vidéo, garage

Ce document prépare trois ajouts : les quatre caméras déjà en possession (lot 9), le portier vidéo
UniFi (lot 11), la commande du garage et de la gâche (après un préalable). Rien ici n'est nécessaire
aux lots 0 à 8.

---

## 1. Choix

| Sujet | Choix | Pourquoi |
|---|---|---|
| Images | restent dans la maison : aucun service en ligne | vie privée, marche sans Internet |
| Enregistrement | aucun en continu ; une image par appel au portier, 7 jours, désactivable | niveau « intermédiaire » choisi ; le Pi5 et son disque ont d'autres tâches |
| Détection de personnes | aucune | les capteurs de présence le font déjà ; le Pi5 n'a pas la marge |
| Relais vidéo | go2rtc, en boucle locale | une caméra n'accepte qu'un lecteur : il en faut un seul, qui sert tous les écrans |
| Transcodage | aucun | le Pi 5 n'a pas d'encodeur H.264 matériel |

---

## 2. Matériel présent

Quatre XIAO ESP32-S3 Sense, capteur OV3660, micrologiciel ESPHome (`xiao-cam-1` à `xiao-cam-4`) :
1600 × 1200, JPEG, 5 à 9 images/s, Wi-Fi 2,4 GHz, adresses fixes. Emplacements à choisir par l'utilisateur.

Configuration : dossier `XIAO-ESP32-S3-Sense/esphome` du projet nRF (réglages dans le fichier commun
`common.yaml` ; nom et adresse dans un fichier par caméra). Les quatre donnent une vidéo et une photo.

**Limites vérifiées dans le code d'ESPHome** (`esp32_camera_web_server`) : un seul lecteur par port, un
nouveau lecteur chasse le précédent ; une image manquée pendant 5 s ferme le flux.

---

## 3. Mise en service (lot 9)

### Caméras

En place sur les quatre, dans `common.yaml` :

```yaml
esp32_camera_web_server:
  - port: 8080
    mode: stream
  - port: 8081
    mode: snapshot
```

- **Mise à jour par le réseau (OTA) : action sur du matériel, accord de l'utilisateur d'abord.** Une
  caméra, essai de 24 h, puis les trois autres.
- `esphome compile` puis `esphome upload --device <adresse>`, **depuis PowerShell**, jamais Git Bash.
- L'API reste sans chiffrement (choix du projet d'origine).
- Contrôler avant : caméra alimentée et joignable ; adresse réservée dans le routeur ; sens de l'image.
- Retour arrière : retirer le bloc et refaire la mise à jour.
- **Lumière** : l'option `agc_gain_ceiling` d'ESPHome ne convient pas au capteur OV3660 (elle envoie un numéro d'option là
  où le pilote attend des seizièmes) et laisse l'image sombre. Écrire la valeur au démarrage :
  `on_boot` → `esp_camera_sensor_get()->set_gainceiling(s, (gainceiling_t) 248)`. Mesuré dans la même pièce : lumière
  moyenne 49, puis 134 sur 255.
- **Taille et fluidité** mesurées sur `xiao-cam-3`, signal −43 dBm : 800 × 600 à 9,2 images/s ; 1024 × 768 à 8,8 ;
  1600 × 1200 à 5,5 ; 2048 × 1536 à 3,6. Pas d'éclairage infrarouge : dans le noir, elle ne voit rien.
- Wi-Fi : viser un signal de −65 dBm ou mieux ; au-dessous de −75, passer à 640 × 480 et 8 images/s.

### go2rtc

`contrib/maison/go2rtc/installer.sh` : binaire `go2rtc_linux_arm64` 1.11.0
([publication](https://github.com/AlexxIT/go2rtc/releases)), empreinte SHA-256 contrôlée, unité
`go2rtc.service` (utilisateur créé à la volée, un cœur et 256 Mo au plus, aucune adresse d'Internet
joignable). Il refuse de s'installer si l'API n'écoute pas sur 127.0.0.1.

`/etc/go2rtc/go2rtc.yaml` (root, droits 600, jamais dans le dépôt ; modèle `go2rtc.example.yaml`) :

```yaml
app: { modules: [api, http, mjpeg] }     # rien d'autre : ni exec, ni rtsp, ni webrtc
api:
  listen: "127.0.0.1:1984"
  allow_paths: [/api/streams, /api/frame.jpeg, /api/stream.mjpeg]
log: { level: warn }
streams:
  cam-1: http://<adresse de la caméra 1>:8080/
```

- `api.listen` en boucle locale est **obligatoire** : l'API de go2rtc sait lire et modifier sa
  configuration, elle ne doit jamais être joignable du réseau. `allow_paths` ne laisse que trois
  chemins.
- `modules` limite aussi ce que go2rtc peut lancer. Au lot 11 s'ajoutent `ws`, `webrtc`
  (`listen: ":8555"`), et `rtsp` ou `doorbird` selon le portier.
- Le flux JPEG passe sans transcodage. go2rtc ouvre la caméra au premier spectateur et la ferme après
  le dernier. Mesuré sur le Pi5 avec une fausse caméra qui n'accepte qu'un lecteur : trois écrans, une
  seule connexion ; deux directs prennent 1 % d'un cœur et 25 Mo.

Retour arrière : `sudo systemctl disable --now go2rtc`. Les écrans affichent alors la dernière image.

---

## 4. Sujet `cameras` et routes

Configuration du Pi5 (jamais dans le dépôt) :

```toml
[[camera]]
id = "cam-1"
nom = "Caméra 1"
lieu = "jardin-4"
image = "http://<adresse>:8081/"     # une image à la demande
flux = "cam-1"                       # nom dans go2rtc
```

| Champ | Source |
|---|---|
| `id`, `nom`, `lieu`, `portier`, `parole`, `gache` | configuration |
| `en_ligne` | une image reçue, et moins de trois demandes manquées de suite |
| `image_ts` | heure de la dernière image |
| `coupee` | « Couper les caméras » : tous les écrans le savent aussitôt |
| `ecrans` | écrans qui regardent le direct |
| `angle` | orientation choisie dans la fiche de la caméra : 0, 45, 90… 315, sens des aiguilles d'une montre |
| `direct` | `mjpeg` pour les XIAO ; `webrtc` pour une source H.264 |

| Route | Réponse |
|---|---|
| `GET /api/v1/maison/cameras/{id}/image` | dernière image gardée en mémoire, `image/jpeg`, `no-store` ; 503 si aucune |
| `GET /api/v1/maison/cameras/{id}/direct` | relais de `http://127.0.0.1:1984/api/stream.mjpeg?src=<flux>` ; 503 « Deux directs sont déjà ouverts. », 502 « Le direct ne répond pas. » |

- **Cadence** : une image toutes les 10 s pour les caméras affichées, toutes les 60 s sinon ; une seule
  requête à la fois par caméra ; délai 5 s ; 1 Mo au plus.
- **Bornes** : 2 caméras en direct à la fois pour toute la maison, 8 écrans par direct ; un direct s'arrête après 5 min (« Toujours
  là ? », bouton « Continuer »), et dès que la page est cachée ou la connexion fermée.
- Une image par caméra en mémoire, jamais sur le disque.
- `{id}` doit exister dans la configuration : aucune adresse ne vient de la page.

---

## 5. À l'écran

| Où | Quoi |
|---|---|
| Sécurité | grille (ecrans/07-securite.md § 8) ; « Mur d’images » : plein écran, images seules |
| Pièce ou extérieur | la caméra de la zone |
| Kiosque `entree` | s'il n'y a rien à traiter, une image toutes les 10 s : celle du portier, sinon la première qui a un `lieu` ; jamais de direct permanent |
| Accueil | rien : une image de caméra n'y répond à aucune question |

`<img src="/api/v1/maison/cameras/cam-1/image?t=<image_ts>">` : l'image change quand `image_ts` change.
**Orientation** : dans la fiche de la caméra, deux boutons tournent l'image de 45° à gauche ou à droite, « Remettre droite » la
remet à 0. Le choix vaut pour tous les écrans (préférence `cameras`, champ `angles`) et pour la vignette, le direct et le mur
d'images. L'image est réduite pour tenir entière dans son cadre de 4 par 3 : la page tourne l'image, la caméra ne change pas.

**Caméra en essai** : une `[[camera]]` sans `lieu` se montre dans Sécurité seulement, jamais dans une pièce ni sur l'écran
mural de l'entrée.

En grand : `?camera=cam-1`, sur n'importe quel écran. Direct : `<img src="…/direct">`, dont l'adresse est vidée
avant de le retirer du document : sans cela, le navigateur garde parfois la connexion. Texte de remplacement : « Caméra 1,
image de 13:20 ».

---

## 6. Garage et gâche : préalable avant toute commande

`acces.commande` reste faux, et aucune route n'existe, tant que **tous** ces points ne sont pas
remplis :

1. Le boîtier Remootio répond de nouveau (`availability` = `online`).
2. Le pont `bridge/remootio-mqtt-rs` n'exécute que des ordres frais. **Fait** : il ignore tout message
   retenu et tout ordre daté (`{"action":"trigger","ts":…}`) de plus de 10 s, tests à l'appui. **Reste** :
   `[mqtt] ordre_date = true` dans sa configuration, pour refuser aussi les ordres sans date.
3. Les sujets de commande sont contrôlés juste avant la mise en service.
4. L'utilisateur a accepté, par écrit, d'ouvrir une porte depuis ces écrans, qui n'ont pas de mot de
   passe.

Ensuite seulement, dans `commandes.rs` : `acces:porte` et `acces:gache`, clé `impulsion`. Le service
publie sur `santuario/remootio/garage/set` ou `…/secondary/set`, sans le drapeau « retenu » : c'est la
seule publication MQTT du service.

- `Verrou` (« Glisser pour ouvrir ») ; une impulsion par 10 s ; jamais de nouvel essai automatique ;
  jamais si le boîtier est injoignable ; jamais depuis un kiosque dont `commandes` est faux.
- Chaque impulsion est au journal et envoie un message Telegram.
- **La position de la porte n'est pas mesurée** : l'écran dit « Impulsion envoyée », jamais « Ouverte ».
  Un contact magnétique (Matter ou BTHome) sur la porte donnerait la vraie position ; c'est l'ajout le
  plus utile avant toute commande.

---

## 7. Portier UniFi : matériel et préparation

Choix de l'utilisateur (29/12/2026) : **UniFi G6 Pro Entry** (`UVC-G6-PRO-ENTRY`) et **Door Hub Mini** (`UA-Hub-Door-Mini`),
attendus à la mi-janvier 2027. La console est le routeur de la maison, un Dream Router 7 (UDR7).

| Appareil | Ce qui compte ici |
|---|---|
| [G6 Pro Entry](https://techspecs.ui.com/unifi/door-access/uvc-g6-pro-entry) | caméra 12 Mpx, seconde caméra 8 Mpx vers le sol (colis), écran 3″, micro et haut-parleur, PoE+ (18 W au plus), IP55 |
| [Door Hub Mini](https://techspecs.ui.com/unifi/door-access/ua-hub-door-mini) | entrée **PoE++**, deux sorties PoE+ dont une pour le portier, une sortie de gâche (contact sec 30 V 1 A, ou 12 V 1 A), entrées « bouton de sortie » et « position de la porte », pose à l'intérieur, UniFi Access 2.5.2 ou plus |
| [UDR7](https://techspecs.ui.com/unifi/cloud-gateways/udr7) | un seul port PoE, 15,4 W : **ne suffit ni au Door Hub Mini ni au portier** |

### À prévoir avant la pose

1. **Alimentation** : un injecteur ou un switch PoE++ (802.3bt, 60 W) pour le Door Hub Mini ; le portier se branche sur la sortie
   PoE+ du Door Hub Mini.
2. **Câbles** : réseau (Cat 6) de la console au Door Hub Mini, puis au portier ; deux fils vers la gâche ; deux fils vers un contact
   magnétique de porte.
3. **Contact de porte** : à poser. C'est lui qui donne la vraie position (« ouverte », « fermée ») ; sans lui, l'écran dirait
   seulement « Impulsion envoyée ».
4. **Gâche** : relever sa tension, son courant, et si elle ouvre à l'arrivée ou à la coupure du courant. Au-delà de 1 A ou de
   30 V, il faut un relais entre les deux.
5. **Console** : installer **UniFi Protect** (caméra, sonnerie) et **UniFi Access** (porte), à jour ; adresses fixes ; un nom de
   porte simple.
6. **Enregistrement** : Protect enregistre de lui-même sur la carte de la console. Pour respecter le § 9, le régler sur « Jamais »
   pour cette caméra, sauf avis contraire de l'utilisateur.
7. **Encodage** : H.264 (désactiver l'encodage amélioré, H.265), que tous les navigateurs lisent sans transcodage.

### Ce que l'application lira et commandera

Tout passe par la console, sur le réseau de la maison, sans compte en ligne. Interfaces publiées par Ubiquiti :
[Protect](https://developer.ui.com/protect),
[Access](https://help.ui.com/hc/en-us/articles/25769197902615).

| Besoin | Interface | Appel |
|---|---|---|
| Image | Protect, `https://<console>/proxy/protect/integration/v1`, en-tête `X-API-KEY` | `GET cameras/{id}/snapshot` |
| Direct | idem | `POST cameras/{id}/rtsps-stream` (qualité `medium`, et `package` pour les colis) → adresse RTSPS, port 7441, lue par go2rtc |
| Sonnerie | idem, WebSocket | `subscribe/events`, événement `ring` |
| Position, verrou | Access, `https://<console>:12445/api/v1/developer`, jeton `Bearer` | `GET doors/{id}` ; WebSocket `devices/notifications` |
| Ouvrir | idem | `PUT doors/{id}/unlock` |

Configuration du Pi5 (jamais dans le dépôt) :

```toml
[unifi]
console = "https://<console>"
certificat = "/etc/santuario-maison/unifi.pem"           # certificat de la console, relevé à la pose : le seul accepté
cle_protect = "/etc/santuario-maison/unifi-protect.cle"  # fichiers root:santuario-maison, 640
cle_access = "/etc/santuario-maison/unifi-access.cle"
porte = "<identifiant de la porte dans Access>"
ouverture = false                                        # vrai seulement à l'étape 11.3

[[camera]]
id = "portier"
nom = "Portier"
flux = "portier"
unifi = "<identifiant de la caméra dans Protect>"        # remplace `image`
portier = true
```

- Les clés sont créées par l'utilisateur dans la console, puis posées par lui dans un fichier. **Celle de Protect donne tous les
  droits** ([il n'existe pas de clé en lecture seule](https://uiprotect.readthedocs.io/)) : la traiter comme un mot de passe. Celle d'Access d'abord avec les
  seuls droits de lecture ; le droit d'ouvrir s'ajoute à l'étape 11.3.
- Aucun identifiant UniFi, adresse RTSPS ou clé ne part vers une page ou un journal : la page ne connaît que `portier`.
- go2rtc : modules `rtsp`, `ws` et `webrtc` en plus, `webrtc.listen: ":8555"`, source `rtspx://<console>:7441/<jeton>`
  ([sans `?enableSrtp`](https://github.com/AlexxIT/go2rtc)). L'adresse change
  si le flux est recréé : le service la relit au démarrage et après un échec.
- WebSocket coupé : reprise après 1, 2, 5, 10 puis 30 s ; au-delà d'une minute, « Portier injoignable » dans Sécurité et dans Système.
- La serrure reste utilisable sans le Pi5 : bouton de sortie, badge et application UniFi ne passent pas par lui.

### Dans Sécurité

| Partie | Contenu |
|---|---|
| Caméra | une case de plus dans la grille ; la fiche ajoute « Colis » (seconde caméra) et « Dernier appel » |
| Carte « Porte d’entrée » | position (`ouverte`, `fermée`, `inconnue`), depuis quand, dernière ouverture et par quel moyen (écran, badge, bouton) |
| « Glisser pour ouvrir » | étape 11.3, mêmes règles qu'au § 6 : jamais de nouvel essai, une fois par 10 s, jamais si la console est injoignable, au journal et sur Telegram |
| Alerte | porte restée ouverte plus de 10 min (règle de la page Alertes, en observation d'abord) |

Contrat à ajouter dans `types.ts` à l'étape 11.1 : `Acces.entree: { position: 'ouverte' | 'fermee' | 'inconnue'; verrou: 'ferme' | 'ouvert' |
'injoignable'; depuis: Instant; dernier: { ts: number; moyen: string } | null } | null`. `Camera` a déjà `portier`, `parole` et `gache`.

Avec la gâche sur le Door Hub Mini, elle ne passe plus par le boîtier du garage : le préalable du § 6 ne concerne alors que la porte du
garage. L'accord écrit de l'utilisateur (point 4) reste demandé pour les deux.

---

## 8. L'appel (lot 11)

```mermaid
sequenceDiagram
  participant S as Portier
  participant M as santuario-maison
  participant P as Tous les écrans ouverts
  S->>M: événement « ring » (WebSocket de la console)
  M->>S: une image
  M-->>P: sujet « acces », appel : { etat : sonne }
  P->>M: répondre, ignorer ou ouvrir
  M-->>P: appel : { etat : repondu, par : « Tablette du salon » }
```

- `Cadre` et les kiosques suivent le sujet `acces` en permanence : l'appel s'affiche partout.
- Un même appui arrive parfois en plusieurs messages : un appel par 5 s au plus, reconnu à l'identifiant de l'événement.
- L'image de l'appel est gardée 7 jours (`garde_image_jours`, 0 pour aucune) : la seule image écrite sur le disque.
- Un appel dure 45 s : sans réponse, `manque`, et une ligne dans « Ce qui s’est passé » avec son image.
- Hors de l'écran : Telegram avec l'image ; notification du téléphone si le lot 10 est fait.

**Écran d'appel** (maquette `#appel`) : vidéo, « On sonne à la porte », « 13:20 · il y a 6 s ».

| Bouton | Effet | Condition |
|---|---|---|
| Écouter | son du portier (WebRTC) | toujours |
| Répondre | micro vers le portier | page en HTTPS, micro permis, et essai ci-dessous réussi ; sinon « Pour parler, ouvrez l’application UniFi. » |
| Glisser pour ouvrir | Door Hub Mini, `PUT doors/{id}/unlock` | `[unifi] ouverture = true` |
| Ignorer | ferme sur tous les écrans | toujours |

- **Point incertain : la parole vers le portier.** go2rtc ne sait pas envoyer le son d'un navigateur à UniFi Protect. L'interface de
  Protect ouvre une session de parole (`POST cameras/{id}/talkback-session`) vers laquelle le Pi5 enverrait le son du micro.
  À essayer dès la pose, avant d'écrire l'écran ; en cas d'échec, la parole reste dans l'application UniFi.
- Le focus va sur la fenêtre, pas sur un bouton : une touche appuyée par hasard n'ouvre rien.
- Sonnerie : courte, sur les seuls écrans qui l'ont demandée (« Plus › Cet écran › Sonner ici ») ; un
  navigateur ne joue un son qu'après un premier geste sur la page.
- La musique baisse pendant l'appel seulement si un automatisme le décide.

---

## 9. Vie privée

- Une caméra ne filme que la propriété. Avant de la fixer : vérifier la règle locale pour la voie
  publique et les voisins, prévenir les personnes de la maison.
- Chambre ou salle de bain : le service refuse au démarrage un `lieu` dont la zone contient `chambre` ou
  `salle-de-bain`, sauf si la caméra porte `piece_privee = true` (choix écrit de l'utilisateur).
- Un témoin « En direct » reste visible tant qu'un direct est ouvert, avec le nombre d'écrans.
- « Couper les caméras » : interrupteur dans Sécurité (préférence `cameras`) ; le service n'ouvre plus aucune image (la caméra
  reste alimentée ; l'écran le dit).
- **Aucun enregistrement** (choix de l'utilisateur, 29/12/2026) : seule la dernière image est gardée, en mémoire. En ajouter un
  demande son accord.
- Aucune image dans le dépôt, une capture d'essai ou un journal : le banc utilise des images
  dessinées.

---

## 10. À vérifier

1. Trois écrans regardent la même caméra : une seule connexion à la caméra (`/api/streams` de go2rtc),
   image fluide partout.
2. Fermer l'onglet, le cacher, changer d'écran : connexion à la caméra fermée en moins de 5 s.
3. Troisième direct refusé avec son message ; caméra coupée : « Pas d’image depuis… ».
4. go2rtc injoignable depuis un autre appareil du réseau (port 1984 fermé).
5. Processeur du Pi5 avec 2 directs : moins de 10 % d'un cœur au total.
6. Orientation changée sur un écran : les autres suivent sans recharger, l'image ne dépasse jamais de son cadre, et couper
   puis rétablir les caméras la garde.
7. Appel : affiché en moins de 2 s sur trois écrans ; « Ignorer » le ferme partout ; deux messages pour un appui ne font qu'un appel.
8. Ouverture : seulement au bout du geste ; deux gestes en 10 s n'ouvrent qu'une fois ; refusée quand la console est injoignable ou
   `ouverture = false` ; au journal avec son auteur.
9. Porte ouverte par l'écran puis refermée : la position suit le contact, jamais la commande.
10. Faux serveur UniFi au banc (`scripts/maison-bench/unifi.mjs`) : appel, porte, coupure, clé refusée. Aucune clé ni adresse dans le
    journal ou vers une page.
