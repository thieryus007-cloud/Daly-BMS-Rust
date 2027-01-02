# Banc de test de la page Matter

Teste la page `/dashboard/matter` (onglets par type d'appareil, mise en service, réseau Thread,
OTBR) dans Chrome sans écran, sur le PC. `daly-bms-server` ne compile pas sous Windows et un
second serveur ne doit pas tourner sur le Pi5 : le banc rend le gabarit lui-même et simule
l'API. Aucune requête vers le Pi5 ; appareils, adresses (192.0.2.0/24) et identifiants fictifs.

| Fichier | Rôle |
|---------|------|
| `render.py` | Rend `templates/matter.html` comme Askama (blocs de `base.html`) ; refuse une séquence Askama restée dans la page |
| `server.mjs` | Page rendue et `/api/v1/matter` simulée : 13 appareils (lampes dont une en couleur xy et blancs, prises dont une hors ligne, télécommande à 3 touches, molette IKEA BILRESA à 3 canaux, présence, climat, contact, détecteurs de fumée, de fuite et de qualité de l'air, et un multicapteur à plusieurs types comme le Thingy:53), 4 OTBR dont un hors ligne. Commandes (couleur convertie en xy comme HA), mise en service avec ses étapes comme la passerelle (`MT:BAD` = code refusé, `MT:LENT` = par IP, réponse « toujours en cours » puis résultat publié, `MT:ANNONCE` = appareil jamais visible sur le réseau, second essai puis conseil de remise à zéro, `MT:RIEN` = aucune annonce), nom, retrait et ping (4/4, aucune réponse pour un appareil endormi ; adresses de documentation fd00:db8::/32) simulés. Historique `/api/v1/matter/nodes/<id>/history` calculé à partir de l'heure courante : changements d'état, coupure de liaison (porte), mesures toutes les 15 min, appuis (télécommande). `/__reset`, `/__posts` (écritures reçues), `/__press?node=&ep=&event=&presses=` (appui de bouton), `/__gateway?status=` |
| `test.mjs` | Parcours (166 vérifications) : onglets et compteurs, une carte par type pour un appareil à plusieurs types, cartes de style Home Assistant (Tile, curseurs, interrupteur, carte Entité), commandes et affichage immédiat, lecture seule, confirmation avant de couper une prise, appui de bouton, molette par canal (fin de geste seulement), fenêtre de détail (curseur vertical glissé, roue des couleurs, blancs, favoris, marche/arrêt, frise d'historique, graphiques et survol, activité par jour, plages 24 h / 3 jours, Échap et clic extérieur, plein écran sur mobile), mise en service (étapes faites, en cours ou en échec, second essai, conseils, dernière mise en service après rechargement, résultat Bluetooth ou IP, réponse « toujours en cours », code jamais gardé), autorisation des commandes (carte, tableau, retrait, Identifier), réseau (rattachement des enfants, ping IPv6 : réponses, temps moyen, appareil endormi, résultat gardé), OTBR, renommer (volet technique, et en-tête de la fenêtre de détail : Entrée, Échap), retirer, passerelle hors ligne, adresse `#reseau`, thème sombre, écran de 420 px, tous les onglets à 390 px, aucune erreur JavaScript |

## Lancer

Prérequis : Node.js 20 ou plus, Python 3, Chrome.

```bash
cd scripts/matter-page-bench
npm install                      # puppeteer-core seul (pas de navigateur téléchargé)
python render.py ../../crates/daly-bms-server/templates matter.rendered.html
node server.mjs matter.rendered.html &
mkdir -p shots && node test.mjs shots
```

`CHROME` : chemin de Chrome s'il diffère de `C:/Program Files/Google/Chrome/Application/chrome.exe`.
`PORT` : port local (8098 par défaut).
`LIVE` : mode réel en lecture seule, avec les données de la passerelle du Pi5 par un tunnel SSH
(`ssh -N -L 18091:127.0.0.1:8091 pi5compute@192.168.1.141`, puis `LIVE=http://127.0.0.1:18091`) ;
toute écriture est alors refusée par le banc, et l'historique (servi par `daly-bms-server`, pas par la passerelle) n'est pas disponible. Les captures vont dans le dossier passé à `test.mjs`.
