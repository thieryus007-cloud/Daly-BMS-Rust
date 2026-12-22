# Banc de test de l'éditeur home-rules

Parcourt l'éditeur (`contrib/home-rules/ui`) dans Chrome sans écran, depuis le PC, contre une
**instance d'essai** du service sur le Pi5 : vrai moteur ZEN, vraies valeurs MQTT des objets,
mais configurée pour ne rien pouvoir commander. Le banc écrit (automatismes `banc-*`, lieux) :
il refuse le port 8092 du service en place, et refuse de tourner si un objet de l'instance est
commandable.

| Fichier | Rôle |
|---------|------|
| `programmes.mjs` | Éditeur graphique des programmes (`/programmes`, F14), 60 vérifications (`bouilloire-programme`), 65 (`chauffe-eau-programme`) : copie `banc-programme` (nouveaux UUID, en observation) d'un programme de l'instance (`SOURCE`, `bouilloire-programme` par défaut), ouverture (blocs, liens, disposition en colonnes sans chevauchement tenant dans la page, valeurs en service), enregistrement sans modification (programme identique aux positions près, puis aucune version), bloc déplacé, lien retiré, bloc ajouté depuis la palette (fichier relu), noms français et valeurs fixes (refus d'une valeur non numérique, version de table refusée), panneau Objets (composant et commande d'un objet ajoutés, listes de choix `action`, `cle`, `objet`, rôle enregistré dans `santuario.objets`), versions (lecture seule, restauration identique), liste des programmes, programme inconnu, aucune ressource hors de l'instance, aucune erreur JavaScript. Supprime `banc-programme` avant et après |
| `test.mjs` | Parcours (44 vérifications) : liste des automatismes (état, déclencheur, confirmation avant « actif », recherche à plusieurs mots, filtre d'état gardé après rechargement, « Tout afficher »), éditeur (nœuds Maison dans la palette, pas de nœud Function, résumé avec le nom de l'objet, pas de modification signalée à l'ouverture), simulation (bandeau des décisions, trace par nœud), tests (lancés, ajout d'un test tiré de la simulation), renommage d'un rôle partout puis annulation, création depuis un modèle, nœud ajouté depuis le panneau des objets, enregistrement par l'éditeur comparé à la même version écrite à la main (fichier et décisions), enregistrement sans changement (aucune version), versions et comparaison (Monaco chargé localement), lieux (étage, pièce, extérieur, objet rangé, étage visible dans le contexte des graphes), pages Objets et Journal, thème sombre, aucune erreur JavaScript. Remet l'instance à zéro avant et après (automatismes `banc-*` supprimés, lieux vidés) |

## Instance d'essai (Pi5)

Copie du binaire en place, dans `/mnt/nvme/pi5-home/home-rules/essai/`, avec sa propre
configuration :

```toml
# Instance d essai du banc de l editeur : AUCUNE commande possible.
[mqtt]
hote = "127.0.0.1"
port = 1883
client_id = "home-rules-essai"          # jamais celui du service en place
prefixe = "santuario/home-rules-essai"

[http]
ecoute = "0.0.0.0:8093"
ui = "/mnt/nvme/pi5-home/home-rules/essai/ui"

[donnees]
dossier = "/mnt/nvme/pi5-home/home-rules/essai/donnees"
jours_journal = 30

[matter]
passerelle = "http://127.0.0.1:9"       # injoignable : aucune commande ne peut partir

[controle]
proprietaire = []                       # aucun objet commandable
proteges = ["matter:8", "matter:25"]
```

```bash
# sur le Pi5
cd /mnt/nvme/pi5-home/home-rules/essai
cp /usr/local/bin/home-rules ./home-rules
setsid nohup nice -n 10 ./home-rules --config "$PWD/config.toml" > essai.log 2>&1 < /dev/null &
```

Les automatismes d'exemple (`molette-b1-canal1`, `bouton-chambre`) sont copiés dans
`donnees/automatismes/` : le banc s'en sert pour la simulation et les tests.

## Lancer (PC)

Prérequis : Node.js 20 ou plus, Chrome.

```bash
cd contrib/home-rules/ui && npm ci && npm --prefix ../editeur-programmes ci && npm run build
cd dist && tar cf - . | ssh pi5compute@192.168.1.141 \
  'rm -rf ~/emmc-rust/essai/ui && mkdir -p ~/emmc-rust/essai/ui && tar xf - -C ~/emmc-rust/essai/ui'
cd ../../../../scripts/home-rules-page-bench
npm install                      # puppeteer-core seul (pas de navigateur téléchargé)
mkdir -p shots && node test.mjs shots
node programmes.mjs shots        # éditeur des programmes ; SOURCE=chauffe-eau-programme …
```

`BASE` : adresse de l'instance d'essai (`http://192.168.1.141:8093` par défaut).
`CHROME` : chemin de Chrome s'il diffère de `C:/Program Files/Google/Chrome/Application/chrome.exe`.
Les captures vont dans le dossier passé à `test.mjs`.

L'avertissement de Chrome sur `Cross-Origin-Opener-Policy` est attendu : la page est servie en
`http://` (origine non sécurisée), l'en-tête est ignoré et rien n'en dépend.
