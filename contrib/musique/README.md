# santuario-musique

Bibliothèque musicale de la maison (`docs/PLAN-musique.md`, phase M1). Lit des dossiers de
musique et les titres YouTube Music de la file de l'enceinte Sonos, et les réunit dans une base
SQLite. Le contenu des fichiers n'est jamais modifié ; seule la suppression d'un morceau les déplace,
dans une corbeille. Avec `[lecteur]` dans la configuration, le service
joue les titres locaux et YouTube Music sur l'enceinte (phase M2).

- Étiquettes et pochettes ; volume intégré (LUFS, EBU R128) et pic vrai de chaque fichier.
- Doublons reconnus au son décodé, même si le nom ou les étiquettes diffèrent.
- Un fichier et sa version YouTube Music forment une seule ligne, jouée depuis le fichier.
- Dossier injoignable : ses titres restent en base, marqués indisponibles.

```
cargo test
cargo build --release
santuario-musique --config config.toml     # page : http://127.0.0.1:8097/
```

| API (`/api/v1/musique/…`) | Rôle |
|---|---|
| `GET etat` | Titres par source, analyse restante, dossiers injoignables |
| `GET titres?q=&source=&liste=&album=&auto=&doublons=true&limite=&decalage=` | Recherche (préfixes, sans accents) |
| `POST titres/{id}/favori` `{"favori": true}` | Pose ou retire le cœur du morceau ; liste automatique `coeur` (« Mes favoris ») |
| `GET titres/{id}/copies` | Ce que la suppression emporterait : fichiers, dossiers, tailles |
| `POST titres/{id}/supprimer` | Met le morceau à la corbeille, toutes copies réunies, et le retire de la file de l'enceinte |
| `GET corbeille`, `POST corbeille/{id}/remettre`, `POST corbeille/vider` | Morceaux supprimés ; `vider` les efface pour de bon |
| `GET titres/{id}/pochette`, `GET albums`, `GET listes`, `GET doublons` | Navigation |
| `GET titres/{id}/paroles`, `POST titres/{id}/paroles` `{"decalage_ms": n}` | Paroles (`synchro`, `texte`, `instrumental`, `absentes`, `inconnu`) ; décalage gardé pour ce titre |
| `POST listes` `{"nom": "…", "titres": [id…]}` | Crée une liste ; 409 si le nom est pris |
| `POST listes/{id}` `{"action": "ajouter", "titres": [id…]}`, `retirer` `{"rang", "titre"}`, `deplacer` `{"rang", "titre", "vers"}`, `renommer` `{"nom"}`, `supprimer` | Modifie une liste ; rangs à partir de 0 ; 409 si elle a changé depuis sa lecture |
| `GET sans-copie-locale` | Titres YouTube Music sans fichier, par album, favoris et plus écoutés d'abord |
| `GET historique?limite=&decalage=`, `GET historique/bilan?jours=30` | Écoutes, et titres et artistes les plus écoutés |
| `GET historique/bilan?mois=2026-12` | Bilan du mois : en plus, temps par jour et par heure, découvertes, mois précédent |
| `POST historique/retirer` `{"id": n}` | Enlever une écoute |
| `POST passage` | Relire les dossiers (fait seul dans la minute après une copie, un branchement ou un débranchement) |
| `POST listes/import-sonos` `{"nom": "…"}` | Enregistrer la file YouTube Music de l'enceinte comme liste |
| `GET lecteur` | État de l'enceinte, titre en cours, position, volume |
| `GET lecteur/direct` | Le même état, envoyé à chaque changement annoncé par l'enceinte (`text/event-stream`) |
| `GET lecteur/file` | File de l'enceinte : rang, adresse, titre |
| `POST lecteur/jouer`, `ensuite`, `ajouter` `{"titres": [id…]}`, ou `{"liste": id}`, ou `{"auto": "mix"}`, ou `{"album": id}` (un titre de l'album ; `id` dans `GET albums`) | Insérer après la piste en cours et lancer ; insérer seulement ; mettre à la fin. `volume` facultatif pour `jouer` |
| `POST lecteur/aller`, `retirer`, `deplacer` `{"piste": n, "adresse": "…", "devant": m}` | Agir sur un élément de la file ; refusé si la file a changé depuis sa lecture |
| `POST lecteur/position` `{"position_ms": n}`, `mode` `{"aleatoire": bool, "repetition": "non"}` (`tout`, `titre`) | Se placer dans le titre ; ordre de lecture |
| `POST lecteur/pause`, `reprendre`, `suivant`, `precedent`, `volume` `{"volume": n}`, `restaurer` (corps `{}` sans paramètre) | Commandes ; `restaurer` remet la piste, la position et le volume d'avant le premier `jouer` |

`POST ordre` `{"action", "liste", "volume", "duree_min"}` sert aux automatismes : `jouer`, `arreter`,
`volume`, `pause`, `reprendre`, `basculer`, `suivant`, `precedent`, `annoncer` (`texte`, `volume`). `liste` : nom d'une liste ou d'une
liste automatique. `duree_min` (60 au plus) : montée ou baisse progressive, abandonnée dès que le
volume est changé ailleurs. Réponse 202 aussitôt ; un échec se lit dans `erreur_ordre` de `GET lecteur`.

Une longue liste s'ajoute par lots de 16 titres : la réponse part dès que le premier est dans la file (et
joue, pour `jouer`), le reste suit derrière. Un nouveau `jouer` arrête l'ajout du précédent.

Suppression : les fichiers passent dans `.corbeille/`, à la racine de leur dossier (même disque, donc sans
copie), et la base garde le cœur et la place dans les listes. « Remettre » rend tout ; après `[corbeille]
jours` (30), le passage suivant efface pour de bon. Tout ou rien : si un des dossiers est absent ou protégé,
rien ne bouge. Un titre YouTube Music sans fichier quitte seulement la base ; le réimporter le ramène.

Annonces : la phrase (300 caractères au plus) est calculée sur la machine par
[Piper](https://github.com/rhasspy/piper), sans service extérieur, puis jouée à la place de la
musique, qui reprend à la même piste, à la même position, avec son volume et son mode. Enceinte à
zéro : rien n'est dit. Installation de la voix : `docs/PLAN-musique.md` § 12.

La file est celle de l'enceinte, visible dans l'application Sonos ; aucune commande ne la vide.
Pour YouTube Music, il faut au moins un favori de ce service dans l'application Sonos : le compte
y est lu à chaque ajout, sans être enregistré.

L'enceinte vient chercher le son sur le port 8098 : à ouvrir dans le pare-feu, pour son adresse
seulement. Le titre est converti en FLAC 24 bits / 48 kHz au plus et ramené à −16 LUFS. Au-delà
de 20 min, il est envoyé tel quel s'il est lisible par l'enceinte (volume non corrigé).

Un album ajouté en entier s'enchaîne sans blanc : même correction de volume pour toutes ses
pistes, conversion qui tient compte des pistes voisines, MP3 toujours convertis (silence de
codage retiré), piste suivante prête d'avance. Un album = même source, même dossier et même nom.
Pour écouter l'enchaînement, `ALBUM=dossier cargo test --release fabriquer -- --ignored` écrit un
accord tenu coupé en trois pistes : aucune coupure ne doit s'entendre.

L'historique suit l'enceinte, quelle que soit la commande (page, application Sonos, touches). Le
temps écouté exclut les pauses ; les statistiques retiennent une écoute à partir de la moitié du
titre ou de 4 minutes. Il est lié au son, pas au fichier : il suit un titre changé de dossier.
Un arrêt du service peut perdre 20 s au plus. Avec les favoris et les listes, c'est la seule donnée de la base qu'un nouveau
passage ne sait pas refaire : emporter `musique.db` au moment de changer de machine. Une copie est
faite chaque jour dans `sauvegardes/`, à côté de la base (3 gardées).

Listes automatiques (`GET listes`, champ `auto`), recalculées à chaque lecture d'après
l'historique : `mix` (40 titres), `favoris`, `heure`, `redecouvrir`, `jamais` ; `coeur` réunit les favoris. Une liste vide n'est
pas montrée. Le tirage au sort change chaque jour.

Les paroles viennent de LRCLIB (base ouverte, sans compte). Le titre et l'artiste n'y sont envoyés
que si le volet « Paroles » est ouvert, une demande par seconde au plus ; le résultat est gardé en
base, une absence est redemandée après 30 jours. Le temps des lignes n'est utilisé que si la durée
concorde à 3 s près. `[paroles] actives = false` coupe toute demande.

Les `POST` exigent l'en-tête `X-Santuario: 1`. Importer une liste : la lancer dans l'application
Sonos, puis appeler `import-sonos` ; un import du même nom remplace la liste.

## Installation (Pi5)

État et emplacements : `docs/PLAN-musique.md` § 12. Le dossier de musique doit être lisible par
l'utilisateur `santuario-musique`, et accessible en écriture au groupe `musique` pour la suppression :
`sudo chown -R musique:musique DOSSIER && sudo find DOSSIER -type d -exec chmod 2775 {} +` (sur un disque
Windows : `gid=musique,umask=002` dans `/etc/fstab`).

```sh
cargo build --release            # binaire target/release/santuario-musique
sudo install -m 755 target/release/santuario-musique /usr/local/bin/
sudo install -m 644 santuario-musique.sysusers /usr/lib/sysusers.d/santuario-musique.conf
sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-musique
# config.example.toml complété de l'adresse de l'enceinte et du dossier de musique :
sudo install -m 640 -g santuario-musique config.toml /etc/santuario-musique/config.toml
sudo install -m 644 santuario-musique.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now santuario-musique
```

Retour en arrière : `sudo systemctl disable --now santuario-musique`. Aucun service n'en dépend.
Arrêter d'abord celui du PC : deux services ne se gênent pas, mais la file garderait des adresses
de l'ancien.
