# Banc de test de la page Matter

Teste la page `/dashboard/matter` (onglets par type d'appareil, mise en service, réseau Thread,
OTBR) dans Chrome sans écran, sur le PC. `daly-bms-server` ne compile pas sous Windows et un
second serveur ne doit pas tourner sur le Pi5 : le banc rend le gabarit lui-même et simule
l'API. Aucune requête vers le Pi5 ; appareils, adresses (192.0.2.0/24) et identifiants fictifs.

| Fichier | Rôle |
|---------|------|
| `render.py` | Rend `templates/matter.html` comme Askama (blocs de `base.html`) ; refuse une séquence Askama restée dans la page |
| `server.mjs` | Page rendue et `/api/v1/matter` simulée : 9 appareils (lampes, prises dont une hors ligne, télécommande à 3 touches, présence, climat, contact, et un multicapteur à plusieurs types comme le Thingy:53), 4 OTBR dont un hors ligne. Commandes, mise en service (`MT:BAD` = code refusé), nom, retrait simulés. `/__reset`, `/__posts` (écritures reçues), `/__press?node=&ep=&event=&presses=` (appui de bouton), `/__gateway?status=` |
| `test.mjs` | Parcours (72 vérifications) : onglets et compteurs, une carte par type pour un appareil à plusieurs types, cartes de style Home Assistant (Tile, curseurs, interrupteur, carte Entité), commandes et affichage immédiat, lecture seule, confirmation avant de couper une prise, appui de bouton, mise en service (code jamais gardé), réseau (rattachement des enfants), OTBR, renommer, retirer, passerelle hors ligne, adresse `#reseau`, thème sombre, écran de 420 px, aucune erreur JavaScript |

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
toute écriture est alors refusée par le banc. Les captures vont dans le dossier passé à `test.mjs`.
