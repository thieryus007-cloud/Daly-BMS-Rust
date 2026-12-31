# Plan — musique de la maison (bibliothèque, YouTube Music, Sonos)

Plan d'un service de musique pour la maison Santuario : une bibliothèque unique qui réunit
les fichiers audio du NVMe et le compte YouTube Music, jouée sur la Sonos
Era 300, et pilotable par les automatismes. Demande de l'utilisateur (26/12/2026) : pas un
clone de Music Assistant, mais mieux en fonctions et en design.

## 0. Message pour ouvrir la nouvelle conversation

« Lis `docs/PLAN-musique.md` : M0 à M2, M4 et les automatismes (M5) sont faits et
tournent sur le Pi5 (§ 8 à 13). Travaille
dans `C:\Daly-musique` (branche `feat/musique`). Reste : les déclencheurs
choisis par l'utilisateur (§ 13). L'adresse de l'enceinte va dans la configuration du Pi5, jamais dans le
dépôt. Aucun son n'est joué sans l'accord de l'utilisateur. »

## 1. Point de départ

**Ce que fait Music Assistant** (référence, pas modèle) :
- serveur Python ; un contrôleur réunit les sources dans une base SQLite, une file par
  lecteur, un contrôleur de flux qui envoie l'audio aux lecteurs ;
- fournisseurs de musique (Spotify, YouTube Music, fichiers, SMB…) et de lecteurs (Sonos,
  AirPlay, Chromecast…) ;
- en 2.7 (12/2025) : profils par utilisateur, scrobbling (Last.fm, ListenBrainz), radio et
  podcasts ;
- découverte des lecteurs par multicast : il doit être sur le même réseau local qu'eux.

**Ce qu'on fait mieux** (§ 3) : la maison en contexte (pièces, présence, énergie,
automatismes), une seule bibliothèque dédoublonnée qui choisit la meilleure source,
l'analyse du volume sonore et la qualité affichée honnêtement, et l'interface du socle (même
barre, mêmes jetons de design que les autres pages).

**Matériel** :
- Sonos Era 300 (gamme S2) : fichiers locaux en FLAC et ALAC jusqu'à 24 bits et 48 kHz,
  mono ou stéréo (doc Sonos). Un fichier à 96 ou 192 kHz doit donc être rééchantillonné à
  48 kHz avant d'être envoyé.
- Fichiers sur le NVMe de 256 Go du Pi5 (§ 12).

## 2. Architecture

Un service Rust `santuario-musique` sur le Pi5, comme les autres services du socle :

| Partie | Rôle |
|---|---|
| Bibliothèque | Scan du dossier musique (NVMe), étiquettes et pochettes (`lofty`), base SQLite (titres, albums, artistes, sources, écoutes) |
| Analyse | Volume sonore EBU R128 et pics par titre et par album (décodage `symphonia`), une fois par fichier |
| Flux | Serveur HTTP local qui envoie à l'enceinte un fichier tel quel, ou converti en FLAC 24 bits / 48 kHz si l'enceinte ne le lit pas |
| Lecteur Sonos | Commande locale UPnP (port 1400 : lecture d'une adresse, pause, volume, file), abonnements aux événements de l'enceinte pour son état |
| YouTube Music | Selon la décision du § 5 : voir la phase M3 |
| API et interface | Lecture et commande sur la boucle locale, relayées par home-rules ; page « Musique » dans la barre commune |
| Maison | Objet `musique:enceinte` dans le catalogue de home-rules (commandable), bloc Logic-Mesh « Musique », outils MCP |

Contraintes reprises du socle : aucune commande sans l'accord de l'utilisateur dans les
phases d'essai ; identifiants (compte, enceinte, adresse) seulement dans la configuration du
Pi5 ; le service ne touche ni à la charge des batteries ni aux autres services.

## 3. Fonctions qui font la différence

1. **Une bibliothèque, plusieurs sources.** Un titre présent en FLAC local et sur YouTube
   Music n'apparaît qu'une fois. La source jouée est la meilleure disponible (local d'abord),
   avec un badge de qualité vrai (FLAC 24/48, AAC du service…).
2. **Volume constant.** Normalisation EBU R128 par titre ou par album, calculée une fois, sans
   toucher aux fichiers ; enchaînement sans blanc entre les pistes d'un album.
3. **La maison en contexte.** Exemples, à réaliser en automatismes Logic-Mesh :
   - réveil progressif sur la Sonos (volume qui monte sur 10 min) ;
   - musique coupée quand la maison est vide (modèle « Maison vide ») ;
   - volume baissé la nuit ;
   - lecture suspendue quand la sonnette ou le portail s'ouvre.
4. **Listes intelligentes** décrites comme des tables de décision (même éditeur que les
   automatismes) : « écoutés plus de 5 fois, pas depuis 30 jours », « albums ajoutés ce mois ».
5. **Historique et statistiques d'écoute** gardés localement (titres, heures, pièces), avec un
   bilan mensuel ; envoi vers ListenBrainz en option.
6. **Paroles synchronisées** depuis une base ouverte (LRCLIB), affichées pendant la lecture.
7. **Assistant IA** (outils MCP) : « mets l'album X dans le séjour », « qu'est-ce qui
   jouait hier soir ? ».
8. **Design** : page dans le shell du socle, pochette en grand, file d'attente éditable,
   recherche instantanée dans toutes les sources, thème sombre choisi (pas inversé), utilisable
   au téléphone.

## 4. Phases

| Phase | Livrable | Critère de sortie | Risque |
|---|---|---|---|
| **M0. Découverte** (lecture seule) — **faite, § 8** | Description de l'enceinte (`:1400/xml/device_description.xml`), services UPnP, version du logiciel, favoris Sonos (pour lire le format des adresses YouTube Music du service intégré) | Rapport des services et formats, sans rien jouer | Nul |
| **M1. Bibliothèque locale** — **faite, § 9** | Scan du NVMe, étiquettes, pochettes, analyse du volume, API et page de navigation | Toute la bibliothèque indexée, recherche < 100 ms, aucune écriture dans les fichiers | Faible |
| **M2. Lecture sur la Sonos** | Lecture d'un titre local, pause, volume, file, état en direct | Un album joué en entier sans blanc, volume normalisé, état juste dans la page | Faible ; premier son avec l'accord de l'utilisateur |
| **M3. YouTube Music** | Selon la décision du § 5 | Une liste de lecture du compte jouée sur la Sonos | Moyen (voir § 5) |
| **M4. Bibliothèque unifiée** | Dédoublonnage, choix de la source, listes intelligentes, historique, paroles | Un titre présent dans deux sources n'apparaît qu'une fois et joue en local | Faible |
| **M5. Maison** (modèles faits le 27/12, § 13) | Objet `musique:enceinte`, bloc Logic-Mesh « Ordre à l'enceinte », outils MCP, premiers automatismes en observation | Réveil progressif en observation 7 jours, puis activé par l'utilisateur | Faible ; un automatisme à la fois |

## 5. YouTube Music : voie A retenue (utilisateur, 26/12/2026)

YouTube Music n'a pas d'API publique de lecture. Il y a trois voies :

| Voie | Comment | Pour | Contre |
|---|---|---|---|
| **A. Service intégré de Sonos** (conseillée) | Le compte YouTube Music est ajouté dans l'application Sonos ; le service commande l'enceinte, qui lit elle-même le flux | Officiel, qualité du service, rien à déchiffrer | Les identifiants lus par l'enceinte sont propres au service, différents de ceux de YouTube (§ 8) : ce qui est jouable vient des favoris Sonos, une liste trouvée par l'API Data de YouTube n'est pas jouable telle quelle |
| B. Bibliothèque non officielle (ytmusicapi) pour le catalogue | Bibliothèque, listes, recherche par l'API interne de YouTube Music | Tout le catalogue et la bibliothèque du compte | Hors conditions d'utilisation ; client OAuth à créer soi-même (le client partagé a été retiré fin 2024) ; casse quand YouTube change |
| C. Résolution des flux (yt-dlp) par le service | Le service obtient l'audio et le sert à l'enceinte | Indépendant de Sonos | Hors conditions d'utilisation, risque pour le compte, jetons anti-robot, casse fréquente |

## 6. Points non vérifiés

- API locale sécurisée de Sonos (port 1443, websocket) : décrite seulement par du code tiers ;
  l'API de contrôle officielle passe par le cloud de Sonos. Le plan s'appuie sur UPnP
  (port 1400), qu'un projet tiers dit menacé si Sonos l'abandonne.
- Adresse d'une **liste de lecture** YouTube Music elle-même : non relevée (aucune en favori).
  Lancée dans l'application Sonos, elle est dépliée titre par titre dans la file, ce qui suffit
  à l'importer (§ 9). La file lue comptait 500 titres : limite de Sonos ou taille réelle de la
  liste, à vérifier.
- Lecture d'un titre YouTube Music lancée par le service : ajout à la file vérifié, son à
  écouter (§ 10).
- Correspondance entre un identifiant YouTube et l'identifiant du service Sonos : aucune
  méthode connue à ce stade.
- Accès aux « J'aime » de YouTube Music par l'API Data de YouTube : à vérifier.

## 7. Sources

- Music Assistant : [intégration Home Assistant](https://home-assistant.io/integrations/music_assistant),
  [Music Assistant 2.7](https://www.home-assistant.io/blog/2025/12/17/music-assistant-2-7),
  [documentation du serveur](https://github.com/music-assistant/music-assistant.github.io/blob/main/docs/developer-docs/dev-docs.md)
- Sonos : [formats de la bibliothèque musicale](https://support.sonos.com/s/article/79),
  [API de contrôle](https://docs.sonos.com/reference/about-control-api),
  [communication locale (non officiel)](https://svrooij.github.io/sonos-api-docs/sonos-communication.html),
  [websocket local (code tiers)](https://github.com/jjlawren/sonos-websocket),
  [YouTube Music sur Sonos](https://support.sonos.com/en/services/youtube-music),
  [favoris](https://docs.sonos.com/docs/add-favorites)
- YouTube Music : [ytmusicapi](https://ytmusicapi.readthedocs.io/en/stable/)

## 8. Relevé de l'enceinte (phase M0, 26/12/2026)

Lecture seule (`Get*`, `List*`, `Browse`) ; aucun son, aucun réglage changé. L'enceinte répond
au PC et au Pi5 sur le port 1400, sans authentification.

**Enceinte** : Sonos Era 300 (modèle S41), logiciel 18.7 (96.1-79270), génération S2, seule
dans son groupe, en Wi-Fi 5 GHz. File vide, aucune alarme, aucune radio enregistrée.

**Services UPnP utiles** :

| Service | Actions pour le plan |
|---|---|
| `AVTransport` | `SetAVTransportURI`, `SetNextAVTransportURI`, `AddURIToQueue`, `Play`, `Pause`, `Seek`, `Next`, `SetCrossfadeMode`, `ConfigureSleepTimer` |
| `RenderingControl` | `SetVolume`, `RampToVolume` (montée progressive faite par l'enceinte : utile au réveil), `SetEQ` |
| `ContentDirectory` | `Browse` : favoris `FV:2`, listes `SQ:`, file `Q:0`, bibliothèque `A:`, partages `S:` |
| `AlarmClock` | `CreateAlarm`, `ListAlarms` |

**Formats annoncés** en `http-get` : MP3, MP4/M4A, FLAC, WAV, AIFF, OGG, WMA, HLS, DASH.
L'enceinte n'annonce pas de fréquence maximale ; la limite de 48 kHz vient de la doc Sonos.

**YouTube Music** : déjà relié à l'enceinte (service `284`, type `72711`). Quatre des neuf
favoris en viennent :

| Élément | Adresse (`res`) | Identifiant (`resMD`) |
|---|---|---|
| Titre | `x-sonosapi-hls-static:<id>?sid=284&flags=8&sn=<n>` | `10030008<id>`, `object.item.audioItem.musicTrack` |
| Album | `x-rincon-cpcontainer:1004004c<id>?sid=284&flags=76&sn=<n>` | `1004004c<id>`, `object.container.album.musicAlbum` |

- `<id>` est opaque : ce n'est pas l'identifiant de la vidéo YouTube. `sn` est le numéro du
  compte dans l'enceinte. Le descripteur du compte (`SA_RINCON72711_…`) contient un
  identifiant personnel : à lire dans le favori au moment de jouer, jamais dans le dépôt.
- Conséquence pour la voie A : jouable = ce qui est en favori ou a été lancé dans l'application
  Sonos (la file donne l'adresse de chaque titre).
  La recherche dans tout YouTube Music depuis la page « Musique » n'est pas acquise.

**Bibliothèque locale** : l'enceinte indexe déjà un partage SMB (27 titres, 6 albums). Les
7 FLAC du dossier de musique du PC sont tous en 24 bits / 192 kHz : le rééchantillonnage à
48 kHz est donc nécessaire dès les premiers essais. Ni `ffmpeg` ni `flac` n'est installé sur
le Pi5.

## 9. Service de bibliothèque (phase M1)

`contrib/musique` (`santuario-musique`, port local 8097) : étiquettes, pochettes, volume EBU
R128, pics, doublons, recherche, import de la file YouTube Music, API et page. Usage et API :
`contrib/musique/README.md`. Il est installé sur le Pi5 (§ 12).

| Mesure sur le PC | Valeur |
|---|---|
| Fichiers locaux | 33 (7 FLAC, 26 MP3), 17,7 h, analysés en 49 s avec 6 tâches |
| Doublons exacts | 9 sons en deux copies, 645 Mo en trop |
| Liste YouTube Music importée | 500 titres, 490 distincts |
| Recherche | moins de 3 ms (critère : 100 ms) |

Volumes mesurés de −17,5 à −7,4 LUFS : la normalisation de M2 a donc 10 dB d'écart à rattraper.

## 10. Lecture sur l'enceinte (phase M2)

Écrit dans `contrib/musique`. L'enceinte vient chercher le son sur le port 8098 du service, qui
ne répond qu'à elle.

- **Titres locaux** : convertis en FLAC 24 bits / 48 kHz au volume visé (−16 LUFS). Un FLAC
  24/192 de 2 min 44 est converti en 1,2 s ; il a été joué en entier sur l'enceinte, puis la
  lecture d'avant a été remise à sa position et à son volume.
- **Titres de plus de 20 minutes** (MP3, FLAC, M4A à 48 kHz au plus) : envoyés tels quels, donc à leur
  propre volume, non corrigé ; dans un autre format, ils sont refusés. Un M4A plus court est
  converti comme les autres. Les `.m4p` (Apple Music) sont protégés : illisibles hors des
  applications d'Apple, ils sont ignorés.
- **File d'attente** : c'est la file de l'enceinte elle-même. Ajout (après la piste en cours ou à
  la fin), déplacement et retrait vérifiés sur une file de 500 titres, revenue à l'identique,
  sans coupure de la lecture. Aucune commande ne vide la file.
- **YouTube Music** : ajout à la file vérifié, l'enceinte affiche titre, artiste et durée. Le
  descripteur du compte est lu dans un favori Sonos à chaque ajout. Un titre YouTube Music et un
  titre local lancés depuis la page ont été écoutés par l'utilisateur : les deux fonctionnent.
- **Albums** : vue « Albums » et enchaînement sans blanc. Les pistes converties, mises bout à
  bout, sont l'album converti d'un seul tenant (écart maximal 2 × 10⁻⁷, contre 4 à 6 × 10⁻² aux
  jointures avec des pistes converties séparément), à 96 et à 192 kHz.

  L'utilisateur a écouté l'album d'essai sur l'enceinte : aucune coupure.
- **État en direct** : le service est abonné aux événements de l'enceinte et les pousse à la page
  (environ 0,5 s) ; une relecture toutes les 30 s sert de secours.
- **Titres refusés** : l'enceinte refuse certains titres YouTube Music de la liste importée (UPnP 800 ;
  adresse avec `flags=16`, 21 titres sur 490) et rejette alors tout le lot. Le service les saute et
  ajoute le reste.
- **Pochettes YouTube Music** : demandées à l'enceinte à l'affichage, puis gardées en base.

La phase M2 est complète.

## 11. Bibliothèque unifiée (phase M4)

**Historique d'écoute** : en marche (vue « Historique », API dans
`contrib/musique/README.md`). Vérifié avec une fausse enceinte : pause, changement de titre,
redémarrage du service au milieu d'un titre. La base est copiée une
fois par jour (§ 12).

**Un morceau, une ligne** (`src/groupes.rs`) : un fichier et sa version YouTube Music, ou deux
fichiers codés différemment, sont réunis s'ils ont le même titre (accents, ponctuation et mentions
comme « Official Video » ou « feat. X » ignorés), le même premier artiste et 5 s d'écart au plus.
Sans artiste d'un côté, il faut un titre long (25 caractères) et 2 s au plus. Remix, concert et
version longue restent à part. La ligne montre la meilleure copie (fichier lisible d'abord, sans
perte avant MP3), c'est elle qui est jouée, même depuis une liste YouTube Music ; un album ajouté
en entier garde ses propres pistes. Sur la bibliothèque du 26/12 : 511 lignes pour 523 titres,
dont 2 morceaux présents des deux côtés.

**Paroles** (`src/paroles.rs`) : bouton « Paroles » du lecteur. La ligne chantée est mise en avant et
suivie ; « Plus tôt » et « Plus tard » décalent de 0,5 s, réglage gardé pour le titre. L'enceinte
donne sa position à la seconde près : la page l'affine en l'interrogeant au changement de seconde
(63 ms d'écart avec une fausse enceinte ; à juger à l'oreille sur la vraie). Sur 27 titres YouTube
Music tirés au hasard, 8 ont des paroles synchronisées et 1 un texte seul : beaucoup de remix et
de morceaux instrumentaux, les autres sont absents de LRCLIB.

**Listes automatiques** (`src/auto.rs`), dans les filtres de la page, à jouer ou à ajouter à la file :
« Mix du jour » (40 titres : goûts et découvertes, sans les mix de plus de 15 min), « Les plus
écoutés » (2 écoutes en 90 jours), « À cette heure-ci » (à une heure près), « À redécouvrir » (rien
depuis 30 jours), « Jamais écoutés ». Un titre quitté deux fois avant le tiers n'est plus proposé au
hasard. Une liste sans titre n'apparaît pas : au début, seuls le mix et « Jamais écoutés » sont là.

**Page** : toujours en thème sombre (choix de l'utilisateur, 27/12). Une **carte de lecture** remplace la
barre du bas : colonne fixe à droite, ou bandeau collé en haut sous 1138 px, qui s'ouvre en grand au
toucher. Pochette, titres précédent et suivant, position réglable, aléatoire, répétition, volume,
coupure du son, cœur ; paroles et file s'ouvrent dans la carte. Le cœur marque le morceau, toutes copies
réunies (table `favoris` de `musique.db`) ; filtre « Mes favoris », liste automatique `coeur`, utilisable
aussi par un automatisme sous le nom « Mes favoris ». Sa couleur vient de la pochette. En lecture
aléatoire, les pochettes voisines sont cachées : l'enceinte ne dit pas quel titre vient ensuite.
Chaque ligne de la liste a aussi son cœur, sans avoir à jouer le titre.

**Supprimer un morceau** (`src/corbeille.rs`) : poubelle sur chaque ligne et sur la carte de lecture, après confirmation.
Toutes les copies d'un titre partent ensemble dans `.corbeille/`, à la racine de leur propre dossier, donc sans copie d'un
disque à l'autre ; si l'une ne peut pas être déplacée, aucune ne l'est. Le titre quitte la file de l'enceinte, les
listes et les favoris. La puce « Corbeille » le montre 30 jours (`[corbeille] jours`) : « Remettre » rend les fichiers,
le cœur et les places dans les listes ; « Vider » efface pour de bon. Un titre YouTube Music est seulement retiré de la
bibliothèque : importer de nouveau une liste qui le contient le ramène. Disque débranché : la suppression est refusée. Un numéro de titre
n'est jamais redonné.

**Listes de l'utilisateur** (`src/listes.rs`) : « ＋ Nouvelle liste » à la fin des filtres ; le bouton de
liste d'une ligne ou de la carte ajoute un titre. Dans une liste, « Modifier » permet de monter,
descendre, glisser ou retirer un titre, de renommer et de supprimer la liste (avec confirmation ;
les titres restent dans la bibliothèque). Une demande donne le rang et le titre vus par la page :
elle est refusée si la liste a changé entre-temps. Un nom ne sert qu'une fois, car un automatisme
désigne une liste par son nom.

**Passer en local** : filtre qui réunit par album les titres YouTube Music sans fichier, favoris et
plus écoutés d'abord, avec un lien de recherche chez Qobuz et chez Bandcamp, qui vendent des
fichiers sans verrou. Une fois les fichiers déposés dans le dossier de musique, le passage
qui suit (moins d'une minute) les réunit à leur version YouTube Music et les joue à sa place. Les titres
YouTube Music ne sont pas téléchargés : les conditions du service l'interdisent. Le nom de l'album
et de l'artiste ne part chez le vendeur qu'au clic.

**Bilan mensuel** : en tête de la vue « Historique », avec un bouton pour chaque sens : temps
d'écoute, nombre d'écoutes, jours avec musique, découvertes, titres et artistes en tête, temps par
jour et par heure. Le mois en cours est comparé à la même durée du mois précédent. Le premier mois
n'a ni comparaison ni découvertes. Calculé à la lecture, rien n'est envoyé hors du Pi5.

**Reste, sur demande** : envoi vers ListenBrainz (compte externe à créer).

## 12. Installation sur le Pi5

- Service `santuario-musique` (systemd), base dans `/var/lib/santuario-musique`, une copie par jour
  dans `sauvegardes/` (3 gardées, même disque). API et page sur la boucle locale (8097) ; seul le
  port 8098 est ouvert, pour l'enceinte.
- Page : menu Maison → Musique, ou `http://<Pi5>:8092/musique/`. home-rules relaie `/musique/…`
  vers le service (`contrib/home-rules/src/musique.rs`, `[socle] musique`), sans authentification,
  comme ses autres pages.
- Musique sur le NVMe, dans `/mnt/nvme/musique` (`chemin` de `/etc/santuario-musique/config.toml`). Volume de 0 à 100, comme
  dans l'application Sonos (`[lecteur] volume_max`, le baisser pose une limite).
  Cache des conversions de 5 Go, aussi sur le NVMe : `/mnt/nvme/santuario-musique/conversions`, monté à sa place
  habituelle par `santuario-musique.service.d/nvme.conf`. Sans NVMe, le service démarre, les titres sont indisponibles
  et les annonces restent possibles ; la base et ses sauvegardes restent sur l'eMMC.
- **Dossier partagé** pour déposer des albums : `\\192.168.1.141\musique` depuis Windows,
  `smb://192.168.1.141/musique` depuis un Mac ; utilisateur `musique`, mot de passe hors du dépôt. Samba, réglé par
  `contrib/musique/smb.conf` : réseau local seulement, SMB 2 au moins. Les nouveaux morceaux sont vus
  tout seuls : toutes les 30 s (`[analyse] surveillance_s`), le service compare noms, tailles et dates des fichiers, et relit
  les dossiers dès qu'ils ont changé et ne bougent plus. Sans attendre : bouton « Actualiser » de la page, ou
  `curl -X POST -H 'X-Santuario: 1' 127.0.0.1:8097/api/v1/musique/passage`. Un passage complet a lieu aussi toutes les heures. Changer le mot de passe :
  `sudo smbpasswd musique`.
- **SSD USB `Data500`** (512 Go, NTFS pour être rempli depuis Windows) : second dossier de musique, `Musique` à la racine du
  disque, vu en `/mnt/data500/Musique`, sous-dossiers compris. Il se branche sur la prise **USB 3.2 type A** du boîtier ;
  l'USB-C du boîtier ne sert qu'à l'alimentation et au secours depuis un PC. Il se monte seul au branchement :
  `/etc/udev/rules.d/99-data500.rules` reconnaît l'étiquette et lance `mnt-data500.mount`, dont les options sont dans
  `/etc/fstab` (`ntfs3`, propriétaire `musique`, `umask=002`). Ses titres arrivent dans la minute. Débranché, ils restent en base,
  marqués indisponibles, et le NVMe n'est pas concerné. Partagé aussi, disque entier : `\\192.168.1.141\data500`, même
  utilisateur que `musique` ; disque absent, le partage refuse la connexion et rien ne s'écrit sur l'eMMC.
  Avant de le débrancher du Pi5 : `sudo smbcontrol smbd close-share data500 && sudo umount /mnt/data500`. Avant de le
  débrancher de Windows : icône « Retirer le périphérique en toute sécurité », sinon le Pi5 refuse de le monter.
- **Droits** : le service écrit dans les dossiers de musique pour la corbeille, et seulement pour elle. Il est dans le
  groupe `musique` (`SupplementaryGroups=musique`, `UMask=0002`) ; `/mnt/nvme/musique` est en `2775` et le partage crée
  ses dossiers en `0775`, sinon la suppression est refusée. Avant de démonter `Data500` ou de changer le partage,
  `sudo smbstatus -L` : une copie en cours serait coupée.
- Mise à jour : `~/emmc-rust/construire-musique.sh <commit>` puis
  `~/emmc-rust/installer-binaire.sh santuario-musique <commit> <suffixe>`.
- Voix des annonces : Piper 2023.11.14-2 (MIT) et la voix `fr_FR-siwis-medium` (CC-BY 4.0) dans
  `/usr/local/lib/piper` (`piper`, `voix.onnx`, `voix.onnx.json`, 101 Mo) ; phrases calculées gardées
  dans `/var/lib/santuario-musique/annonces` (60 au plus). Rien à ajouter à la configuration.
- Version installée : `6b495d5` (31/12). Retour : `santuario-musique.bak-20261231-habillage`, à côté du
  binaire (l'installateur garde la dernière sauvegarde de chaque programme). Le menu des pages :8080 vient de daly-bms-server, installé ce jour à `a71c400`.

**Reste à faire** : l'utilisateur copie ses autres fichiers (PC, Mac mini) dans le dossier partagé.

## 13. Automatismes musicaux (phase M5, 27/12/2026)

L'enceinte est l'objet `musique:enceinte` de home-rules : lecture, titre, artiste et volume en
direct, et les ordres jouer, arrêter en douceur, volume, pause, reprendre, lecture ou pause,
suivant, précédent, annoncer à voix haute. home-rules les transmet à `POST /api/v1/musique/ordre`.

**Modèles**, dans Automatismes → Nouveau. Chacun est créé en observation et **sans déclencheur** :

| Modèle | Forme | Ce qu'il fait |
|---|---|---|
| Ambiance selon l'heure | table | Liste, volume et durée de montée selon l'heure ; rien de 22 h à 7 h |
| Réveil progressif | table | Départ très bas, puis montée ; semaine et week-end |
| Arrêt en douceur | table | Baisse jusqu'au silence, pause, puis volume d'avant remis |
| Volume limité selon l'heure | table | Ramène le volume sous la limite du moment, ne le monte jamais |
| Pause, puis reprise | table | Pause, reprise 2 min après ; ne relance pas une musique déjà arrêtée |
| Télécommande | table | Appui, double appui, appui long, molette |
| Annonce à voix haute | table | Dit une phrase, puis reprend la musique ; volume selon l'heure, silence de 21 h à 8 h |
| Départ progressif | programme | Liste, volume et durée réglés par curseurs, bouton « Lancer » |
| Minuterie de sommeil | programme | Laisse jouer, puis arrête en douceur ; bouton « Démarrer » |

**Ajouter un déclencheur** : ouvrir l'automatisme, roue dentée, carte « Déclencheurs ». Les mêmes
types servent aux tables et aux programmes : événement (bouton, molette), état (présence, porte,
puissance…, avec une durée si besoin), heure, soleil, intervalle ; plusieurs à la fois si on veut.
Dans un programme, c'est le bloc « Déclencheur » qui les reçoit ; il peut n'en garder qu'un type
ou qu'un geste, donc un programme peut avoir plusieurs blocs, un par bouton.

**Annonces** (`contrib/musique/src/annonce.rs`) : action « annoncer » (phrase de 300 caractères au plus,
volume facultatif), depuis une table ou le bloc « Ordre à l'enceinte » (entrée `texte`). La voix est
calculée sur le Pi5 par Piper, sans service extérieur (1,8 s pour une phrase de 6 s), et la phrase
gardée pour la fois suivante. Elle est envoyée en 48 kHz stéréo : l'enceinte télécharge un FLAC en
22 050 Hz mono, puis s'arrête sans le jouer ni signaler d'erreur. La musique s'arrête, l'annonce est dite, puis piste, position, mode et
volume sont remis ; une musique en pause reste en pause. Rien n'est dit si l'enceinte est à zéro, et
rien n'est relancé si quelqu'un a mis en pause ou lancé autre chose pendant l'annonce.

**Limites** :
- volume plafonné par `volume_max` du service, réglé à 100 : chaque automatisme donne donc son propre
  volume (6 à 9 pour ceux en service), et la molette avance d'un cran à la fois ;
- montée ou baisse de 60 min au plus, abandonnée dès que quelqu'un change le volume ou met en
  pause ; un arrêt du service l'abandonne aussi ;
- un ordre sur une pièce entière (« tout éteindre ») ne touche pas l'enceinte, sauf si le genre
  enceinte est choisi ;
- en observation, l'ordre est seulement journalisé ; les boutons « Lancer » et « Démarrer » aussi ;
- le rejeu d'un programme sur l'historique ne rejoue pas ses déclencheurs (avertissement affiché).

**En service** : `reveil-musique-semaine`, actif depuis le 27/12 à la demande de l'utilisateur, sans la
semaine d'observation prévue au § 4. Du lundi au vendredi à 7 h : mix du jour, départ très bas,
volume 9 atteint en 10 min ; rien si la musique joue déjà. Premier déclenchement : lundi 28/12.

| Automatisme | État | Ce qu'il fait |
|---|---|---|
| `molette-b2-musique` | actif depuis le 27/12, à la demande de l'utilisateur | Canal 2 de la molette B2 (le canal 1 garde la lumière SDB2) : rotation = volume, 1 par cran ; appui = lecture ou pause ; double appui = titre suivant ; appui long = arrêt en douceur. Changer de canal : appuyer sur la zone des trois voyants, sous la molette. Rotation et appui vérifiés par l'utilisateur le 27/12 |
| `annonce-lave-linge` | actif depuis le 27/12, première annonce entendue par l'utilisateur | « Le lave-linge a terminé. », même détection que le message Telegram, de 8 h à 21 h |
| `annonce-batterie` | actif depuis le 27/12, première annonce entendue par l'utilisateur | SmartShunt sous 25 % pendant 5 min, ou à 8 h : dit la charge restante, au plus une fois en 6 h, de 8 h à 21 h ; l'alerte Telegram vient à 20 % |

Leurs fichiers sont dans `contrib/home-rules/exemples/`.

**Avant de clôturer** :
- contrôler le premier réveil (28/12) : première montée progressive sur la vraie enceinte ;
- juger à l'oreille la synchronisation des paroles (§ 11) ;
- autres modèles : l'utilisateur choisit lesquels et leurs déclencheurs.

Facultatif : ListenBrainz (§ 11), listes décrites par des tables (§ 3, point 4).

## 14. Outils de l'assistant (MCP, 27/12/2026)

`santuario-mcp` lit santuario-musique : `musique_en_cours`, `musique_bibliotheque`,
`musique_historique`. Exemples de questions : « qu'est-ce qui jouait hier soir ? », « quels albums
de Louane avons-nous ? », « qu'avons-nous le plus écouté en décembre ? ».

`commander_musique` (« mets l'album X ») est **activé** depuis le 27/12, avec l'accord de
l'utilisateur : seule exception à la règle « l'assistant ne commande aucun appareil », et seulement
à sa demande. Réglage dans `/etc/santuario-mcp/config.toml`, `false` pour le couper :

```toml
[musique]
commandes = true
```

puis `sudo systemctl restart santuario-mcp`, et rouvrir la conversation de l'assistant. Le volume
reste plafonné par `volume_max`.

Version installée : `6d28ca7` (27/12, 24 outils). Retour à la version précédente :
`santuario-mcp.bak-20261227-avant-minutes`, à côté du binaire.
