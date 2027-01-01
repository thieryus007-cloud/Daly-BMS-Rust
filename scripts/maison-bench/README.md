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

`pousse.mjs` est un service de notification et un téléphone : il contrôle la signature et déchiffre avec la bibliothèque
de Node, sans rien partager avec le service.

Un essai exporte sa fonction par défaut et, au besoin, `jeu`, `commandes` (en service), `duree` (60 s à défaut) et
`cameras` : autant de caméras dessinées par `cameras.mjs`, avec leur relais ; aucune vraie image dans le dépôt. `preparer(port)` rend ce qu'il lui
faut avant le service et sa `configuration` ; `radars`, l'adresse d'un relais des radars, vide à défaut. `CAPTURES=<dossier>` garde les images des essais qui en font.
`meteo` : un OpenWeatherMap inventé (`meteo.mjs`), aux deux formules ; la clé d'essai ne doit jamais ressortir.
`maquette` : une maison inventée de deux étages (`maquette.mjs`) ; la vraie reste sur le Pi5 (`servir.mjs --plans=<dossier>` pour la regarder d'ici).
`presence` : deux fausses cartes de radar (`radars.mjs`) et le vrai relais, compilé dans `contrib/radars`.
`amont.panne({ source })` coupe un service, `amont.panne({ chemin })` une seule route.
