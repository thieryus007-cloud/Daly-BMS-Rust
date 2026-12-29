# 05 — Caméras, portier vidéo, garage

Ce document prépare trois ajouts : les quatre caméras déjà en possession (lot 9), le portier vidéo à
acheter (lot 11), la commande du garage et de la gâche (après un préalable). Rien ici n'est nécessaire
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
2. Le pont `bridge/remootio-mqtt-rs` n'exécute que des ordres frais : il ignore tout message retenu, et
   n'accepte qu'un ordre daté (`{"action":"trigger","ts":…}`) de moins de 10 s. Des tests le prouvent.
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

## 7. Choisir un portier vidéo

| Critère | Demandé | Pourquoi |
|---|---|---|
| Local | image, sonnette et ouverture sans compte ni nuage | la maison est autonome |
| Image | RTSP en H.264, ou WebRTC | lu par go2rtc, sans transcodage |
| Sonnette | appel HTTP, MQTT ou événement ONVIF sur le réseau local | appel affiché en moins de 2 s |
| Alimentation | PoE | pas de pile, pas de Wi-Fi à la porte |
| Gâche | relais dans l'appareil, commandable localement | sinon la gâche passe par le boîtier du garage (§ 6) |
| Son | micro et haut-parleur, G.711 ou Opus | parole dans les deux sens |

| Famille | Local | Gâche | Remarque |
|---|---|---|---|
| [DoorBird](https://www.home-assistant.io/integrations/doorbird/) | oui, API locale | relais commandables | appels HTTP à la sonnerie ; go2rtc a une source `doorbird` |
| [Reolink](https://www.home-assistant.io/integrations/reolink/) (sonnettes) | oui | pas de relais indiqué | appui sur la sonnette signalé ; gâche par le § 6 |
| [UniFi Protect](https://www.home-assistant.io/integrations/unifiprotect/) | oui, avec une console UniFi OS | selon le modèle | demande cette console et UniFi Protect 7.2.105 ou plus |
| Matter 1.5 (caméras et sonnettes) | oui, par définition | prévu par la norme | [norme récente](https://csa-iot.org/newsroom/matter-1-5-introduces-cameras-closures-and-enhanced-energy-management-capabilities/) ; la passerelle du Pi5 ne gère pas encore ces types |

**Recommandation** : un portier PoE à API locale et relais intégré, du type DoorBird. Vérifier avant
l'achat, dans sa notice : adresse RTSP locale, appel HTTP à la sonnerie, commande locale du relais.

---

## 8. L'appel (lot 11)

```mermaid
sequenceDiagram
  participant S as Portier
  participant M as santuario-maison
  participant P as Tous les écrans ouverts
  S->>M: POST /api/v1/maison/portier/sonnette (jeton local)
  M->>S: une image
  M-->>P: sujet « acces », appel : { etat : sonne }
  P->>M: répondre, ignorer ou ouvrir
  M-->>P: appel : { etat : repondu, par : « Tablette du salon » }
```

- `Cadre` et les kiosques suivent le sujet `acces` en permanence : l'appel s'affiche partout.
- `[portier]` (Pi5 seulement) : `camera = "portier"`, `jeton_fichier`, `relais_url`, `garde_image_jours = 7`.
- Route `sonnette` : jeton comparé en temps constant ; au plus un appel par 5 s.
- Un appel dure 45 s : sans réponse, `manque`, et une ligne dans « Ce qui s’est passé » avec son image.
- Hors de l'écran : Telegram avec l'image ; notification du téléphone si le lot 10 est fait.

**Écran d'appel** (maquette `#appel`) : vidéo, « On sonne à la porte », « 13:20 · il y a 6 s ».

| Bouton | Effet | Condition |
|---|---|---|
| Répondre | son dans les deux sens (WebRTC) | page en HTTPS et micro permis ; sinon absent, avec « La parole demande l’adresse sécurisée. » |
| Dire « J’arrive » | message enregistré joué par le portier | si le portier le permet |
| Glisser pour ouvrir | relais du portier, ou § 6 | gâche configurée |
| Ignorer | ferme sur tous les écrans | toujours |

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
7. Appel : affiché en moins de 2 s sur trois écrans ; « Ignorer » le ferme partout ; un jeton faux est
   refusé ; la gâche ne s'ouvre qu'au bout du geste.
