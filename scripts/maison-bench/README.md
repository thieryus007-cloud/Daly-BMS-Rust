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

`vecu.mjs` fait vivre l'amont pendant un essai : journal des automatismes, alarmes qu'on déclenche, met en pause
ou reconnaît, événements et traces de décision. `traces`, `evenements`, `regles_alertes` et `acces` ont été
enregistrés une fois, dans `calme`, adresses et noms retirés ; `enregistrer.mjs` ne les renouvelle pas. Il en va de
même de `moniteur`, `ble` et `memoire`.

Un essai exporte sa fonction par défaut et, au besoin, `jeu`, `commandes` (en service), `duree` (60 s à défaut) et
`cameras` : autant de caméras dessinées par `cameras.mjs`, avec leur relais ; aucune vraie image dans le dépôt.
`amont.panne({ source })` coupe un service, `amont.panne({ chemin })` une seule route.
