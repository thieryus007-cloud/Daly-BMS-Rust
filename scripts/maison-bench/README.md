# Banc d'essai des tableaux de bord

Vrai service, vraie interface, faux amont : rien n'atteint la maison. Principe et recette :
[docs/dashboards/07-recette.md](../../docs/dashboards/07-recette.md).

```bash
npm ci
node test.mjs                     # tous les essais, en parallèle (après cargo build et npm run build)
node servir.mjs calme             # l'interface sur un jeu enregistré, http://127.0.0.1:8101
node enregistrer.mjs nuit --base=calme               # nouvel enregistrement, en lecture seule, anonymisé
node enregistrer.mjs calme --instant=2026-12-27T14:00   # état passé, reconstitué avec l'historique
```
