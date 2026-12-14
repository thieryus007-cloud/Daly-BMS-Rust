# Bibliothèques JavaScript embarquées

Compilées dans `daly-bms-server` (`include_bytes!`, `src/dashboard/vendor.rs`) et servies sous
`/static/vendor/<fichier>`, avec un cache d'un an : chaque nom de fichier porte sa version. Les
pages du Pi5 fonctionnent ainsi sans accès à Internet.

| Fichier | Paquet npm | Fichier d'origine dans l'archive | Licence |
|---------|------------|----------------------------------|---------|
| `react-18.3.1.production.min.js` | `react` 18.3.1 | `umd/react.production.min.js` | MIT (`LICENSE-react.txt`) |
| `react-dom-18.3.1.production.min.js` | `react-dom` 18.3.1 | `umd/react-dom.production.min.js` | MIT (`LICENSE-react.txt`, identique à celle de `react-dom`) |
| `reactflow-11.11.4.umd.js` | `reactflow` 11.11.4 | `dist/umd/index.js` | MIT (`LICENSE-reactflow.txt`) |
| `reactflow-11.11.4.css` | `reactflow` 11.11.4 | `dist/style.css` | MIT (`LICENSE-reactflow.txt`) |

Archives téléchargées depuis `registry.npmjs.org` ; leur empreinte SHA-512 a été comparée au
champ `dist.integrity` publié par le registre :

| Archive | `dist.integrity` |
|---------|------------------|
| `react-18.3.1.tgz` | `sha512-wS+hAgJShR0KhEvPJArfuPVN1+Hz1t0Y6n5jLrGQbkb4urgPE/0Rve+1kMB1v/oWgHgm4WIcV+i7F2pTVj+2iQ==` |
| `react-dom-18.3.1.tgz` | `sha512-5m4nQKp+rZRb09LNH59GM4BxTh9251/ylbKIbpe7TpGxfJ+9kv6BLkLBXIjjspbgbnIBNqlI23tRnTWT0snUIw==` |
| `reactflow-11.11.4.tgz` | `sha512-70FOtJkUWH3BAOsN+LU9lCrKoKbtOPnz2uq0CV2PLdNSwxTXOhCbsZr50GmZ+Rtw3jx8Uv7/vBFtCGixLfd4Og==` |

SHA-256 des fichiers copiés :

```
d949f1c3687aedadcedac85261865f29b17cd273997e7f6b2bfc53b2f9d4c4dd  react-18.3.1.production.min.js
35f4f974f4b2bcd44da73963347f8952e341f83909e4498227d4e26b98f66f0d  react-dom-18.3.1.production.min.js
a914438458d38e79495825ddc407d9078e941b6d929f9a9fbf035b8b4edac7e3  reactflow-11.11.4.umd.js
8bb2def0f075030d4da2fc24570e12d0b8ddcb6cbc79566f8a5ff2c587a2b9b1  reactflow-11.11.4.css
```

Mettre à jour une bibliothèque : nouveau fichier avec la nouvelle version dans le nom, entrée
correspondante dans `src/dashboard/vendor.rs`, liens dans les pages, puis mise à jour de ce
tableau. Ne jamais modifier un fichier en gardant son nom (cache d'un an chez les navigateurs).
