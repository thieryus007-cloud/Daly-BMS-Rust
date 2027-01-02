# 06 — Lots d'implémentation

Treize lots, un par conversation (le lot 3 en deux). Chacun se termine **en service sur le Pi5**, utile
seul, et se défait en une commande.

---

## 1. Déroulé commun

1. **Lire** le plan, ce chapitre, puis seulement les sections que le lot demande. De la maquette, n'ouvrir
   que ce que le lot nomme : `ruban` est une fonction de dessin, `E.kiosque` un écran de la table `E`.
2. `git -C C:/Daly-maison status`, `git log --oneline -5`, puis
   `python -X utf8 docs/dashboards/outils/controle.py` : les sources sont-elles encore là ?
3. **Un seul message de cadrage** : périmètre, critère de fin, étapes jusqu'au push, ce qui serait
   difficile à défaire. Puis toute la chaîne, sans redemander.
4. Coder **dans l'ordre des étapes**, un commit par étape (`maison : …`), tests avec le code.
5. Recette (07 § 6), installation (01 § 16), contrôles en service (07 § 7).
6. Mettre à jour l'état : `docs/PLAN-dashboards-maison.md` § 7. Pousser la branche (07 § 8).
7. Compte rendu court : fait et vérifié, pas fait, reste, commande de retour. S'arrêter là.

**Consignes de travail**

- Les références de `reference/` sont éprouvées : les copier, ne pas les réécrire.
- Les nombres, textes et seuils viennent des documents : ne pas en inventer. S'il en manque un, prendre
  le plus simple, l'écrire dans le document, le dire dans le compte rendu.
- Un document contredit la maison : la maison a raison ; corriger le document dans le même commit.
- Aucune dépendance nouvelle, aucune page existante modifiée, aucun service existant redémarré.
- Pas de code pour un lot suivant ; pas d'écran « bientôt ».
- Fichier de plus de 400 lignes : le découper.
- `feat/maison` rejoint `main` quand l'utilisateur a validé le lot à l'usage (avance rapide, sinon
  fusion), au plus tard au lot suivant.

**Retour arrière d'un lot** : commande de 01 § 16 (binaire et interface précédents). Lot 0 :
`sudo systemctl disable --now santuario-maison`.

---

## 2. Message pour ouvrir un lot

À coller dans une nouvelle conversation, en remplaçant `N` :

> Dépôt `C:\Daly-BMS-Rust`, copie de travail `C:\Daly-maison` (branche `feat/maison`). Lis
> `docs/PLAN-dashboards-maison.md`, puis `docs/dashboards/06-lots.md` § 1 et le lot N, et les sections que
> ce lot demande. Fais le lot N en entier : code, tests, compilation, installation sur le Pi5, contrôles
> en service, documentation, commits et push de `feat/maison`. Ne commence pas le lot suivant.

| Lot | À ajouter au message |
|---|---|
| 0 | « Crée la copie de travail. Les documents sont déjà dans `main`. » |
| 3a | « Tu peux activer les commandes et faire un seul essai sur la lampe de la chambre 1. » |
| 3b | « Un essai de réglage sur Shorai-33, puis retour à l'automatique. » |
| 6 | « Tu peux mettre en pause puis remettre en service `veilleuse-nanoleaf`. Aucun son. » |
| 9 | « J'accepte la mise à jour sans fil de `xiao-cam-1`, puis des trois autres après 24 h. » |
| 10 | « J'accepte que les notifications passent par le service du navigateur. » |
| 11 | « Portier : {modèle}. J'accepte la commande de la gâche depuis ces écrans. » |

---

## 3. Ordre

```mermaid
flowchart LR
  L0[0 Service] --> L1[1 Accueil] --> L2[2 Énergie] --> L12[12 Mois et année]
  L1 --> L3a[3a Commandes, Lumières] --> L3b[3b Pièces, Appareils] --> L4[4 Confort]
  L3b --> L5[5 Sécurité, Alarmes] --> L9[9 Caméras] --> L11[11 Portier]
  L3b --> L6[6 Musique, Automatismes]
  L1 --> L7[7 Système]
  L3b --> L8[8 Kiosques, recherche]
  L8 --> L10[10 HTTPS] --> L11
```

Les lots 0 à 3 forment déjà un ensemble complet au quotidien. Les lots 4 à 8 se font dans l'ordre qu'on
veut. Les lots 9 à 11 demandent une décision ou du matériel. Le lot 12 se remplit avec les agrégats,
commencés au lot 0.

---

## 4. Lot 0 — Le service, le contrat, le banc

**But** : un service vide mais solide, un flux direct prouvé, et les agrégats journaliers qui commencent à
s'accumuler.

**Lire** : 01 en entier ; 02 § 1 à 4, § 7, § 8 (`registre`, `points`) ; 03 § 2 à 4 et § 9 ; 04 § 1 et § 2 ;
07 en entier ; ecrans/13-plus-recherche-telephone.md § 1 et § 2.

**Fichiers**

| Dossier | Contenu |
|---|---|
| `contrib/maison/` | `Cargo.toml`, `.gitattributes`, `README.md`, `config.example.toml`, `config.dev.toml`, unité, `sysusers` |
| `contrib/maison/src/` | `main.rs`, `config.rs`, `amont.rs`, `releves.rs`, `eveil.rs`, `direct.rs`, `web.rs`, `base.rs`, `preferences.rs`, `energie.rs`, `sujets/{mod,registre,points}.rs`, `commandes.rs` (copié, non branché) |
| `contrib/maison/ui/` | projet Vite, `styles/`, `types.ts`, `direct.ts`, `commande.ts`, `crochets.ts`, `format.ts`, `routes.ts`, `App.tsx`, `composants/{Cadre,Entete,Carte,Segments,Vide,Silhouette}.tsx`, `ecrans/{Plus,Composants}.tsx`, `manifest.webmanifest`, icônes |
| `scripts/maison-bench/` | `package.json`, `enregistrer.mjs`, `amont.mjs`, `test.mjs`, `donnees/{calme,nuit}/` |
| `scripts/installer-binaire-pi5.sh` | correctif [reference/installer-maison.patch](reference/installer-maison.patch) |

**Étapes**

1. Copie de travail ; dossiers ; références copiées ; leurs tests passent dans le projet (Rust et
   vitest).
2. `config.rs` et ses contrôles ; `web.rs` : en-têtes de 01 § 12, fichiers, `/etat`, erreurs en JSON ;
   `base.rs` : schéma de 01 § 17 ; `preferences.rs` : lecture et écriture, conflit 409 (01 § 10).
3. `energie.rs` : requêtes de 02 § 7, calcul d'un jour, rattrapage, reprises de 01:00 et 06:00, routes
   `energie/jours` et `format=csv`. Tests avec des réponses enregistrées, jour de 23 h et de 25 h
   compris.
4. Jeux `calme` et `nuit`, anonymisés et relus ; `amont.mjs`.
5. `amont.rs`, `releves.rs`, `eveil.rs` ; `registre` et `points` ; flux complet, sources muettes.
6. Interface : styles découpés depuis la maquette, `Cadre`, thème, `Plus`, page `/composants` avec les
   treize états, bandeaux « Liaison coupée » et « Nouvelle version ». `/` mène à `/plus` jusqu'au lot 1.
7. Recette, première installation.

**Fini quand**

- `santuario-maison` tourne sur 8100, seul nouveau PID ; `/etat` répond 200, trois sources `ok`.
- `energie/jours` rend les 7 derniers jours ; un jour complet récent est à 1 % près de
  `reference_calculs.py --jour`.
- Banc : changement d'une lampe à l'écran en 700 ms au plus (95ᵉ centile) ; coupure et reprise du
  service sans recharger la page ; 6 pages ouvertes : 60 Mo et 5 % d'un cœur au plus.
- Aucun identifiant matériel dans un document (test).
- Le lendemain : la veille est calculée (à vérifier une fois).

---

## 5. Lot 1 — Accueil

**But** : l'écran qui dit que tout va bien, et pourquoi.

**Lire** : ecrans/01-accueil.md ; 02 § 2, § 5, § 6, § 8 (`ruban`, `alarmes`, `automatismes`), § 10, § 11 ;
03 § 5 à 7 et § 10 ; 04 § 3, § 5, § 6 (`Ruban`, `Coupe`). Maquette : `ruban`, `coupe`, `tuile`, `chiffre`,
`traiter`.

**Fichiers** : `src/sujets/{ruban,alarmes,automatismes,synthese,a_traiter,pieces,memoire}.rs`,
`src/synthese.rs` (calculs) ;
`composants/{Tuile,Chiffre,Jauge,Puce,Age,Rang,ATraiter}.tsx`, `dessins/{Ruban,Coupe}.tsx`,
`ecrans/Accueil.tsx` ; jeux `alarme` et `degrade`.

**Étapes**

1. `synthese.rs` : porter les fonctions de `reference_calculs.py`, mêmes noms, mêmes cas de test.
2. `ruban`, `alarmes`, `automatismes`, puis `synthese` complète, dont `pieces` et `resumes`.
3. `presenter` et `Tuile`, sans commande ; `Chiffre`, `Jauge`, `ATraiter` (seule action « Voir », vers la
   page Alertes existante).
4. `Ruban` : échelles et choix des libellés en fonctions pures testées ; croix de lecture ; 48 h.
5. `Coupe` et ses trois vues.
6. Écran, états dégradés, banc `accueil`, captures à côté de la maquette.
7. Recette, installation.

**Fini quand** : les six points de ecrans/01-accueil.md § 11 (sauf « J’ai vu », lot 5) ; l'utilisateur
a ouvert l'écran sur son téléphone.

---

## 6. Lot 2 — Énergie

**But** : comprendre l'énergie d'un coup d'œil, et remonter dans le temps.

**Lire** : ecrans/02-energie.md ; 01 § 8 et § 9 ; 02 § 6 à 9 et § 11 ; 04 § 6 (`Flux`, `Cellules`,
`Empile`) et § 7. Maquette : `flux`, `semaine`, `courbeT`.

**Fichiers** : `src/sujets/{batteries,solaire,reseaux,plan}.rs`, `src/historique.rs`, route
`ruban?jour=` ; `dessins/{Flux,Cellules,Empile,Courbe,BarresJour,echarts}.tsx`,
`ecrans/energie/{Maintenant,Jour,Historique,Batteries,Solaire,Usages,Synoptique}.tsx`.

**Étapes** : 1. sujets, avec un test par tableau de 02 § 8 ; 2. `historique` (pas, trous, points
propres) ; 3. `Flux`, seul, sur la page `/composants` ; 4. Maintenant ; 5. ECharts à la demande, `Courbe`,
`BarresJour`, vues « Tableau » ; 6. Jour et Historique (semaine, mois), CSV ; 7. Batteries, Solaire, Usages,
Synoptique ; 8. banc `energie`, captures, recette, installation.

**Fini quand** : les sept points de ecrans/02-energie.md § 9 ; ECharts absent du premier chargement de
l'Accueil.

---

## 7. Lot 3a — Commandes, feuille, Lumières

**But** : agir, avec une preuve que l'appareil a obéi.

**Lire** : 01 § 7 ; ecrans/05-lumieres.md ; ecrans/06-appareils.md § 2 et § 3 ; 04 § 2 (`Feuille`,
`Fenetre`), § 3, § 4, § 6 (`Bandes`) ; [reference/commandes.rs](reference/commandes.rs).

**Fichiers** : `src/suivi.rs`, `src/commandes.rs` branché ; `composants/{Interrupteur,Glisse,Teinte,Feuille,
Fenetre}.tsx`, `dessins/Bandes.tsx`, `ecrans/{Lumieres,FeuilleAppareil}.tsx`.

**Étapes**

1. `suivi.rs` : envoi, relecture, remplacement, journal, limites (409, 429). Banc : confirmée, refusée,
   muette, remplacée, protégée.
2. `Tuile` commandable, treize états, clavier et lecteur d'écran.
3. `Feuille` et feuille d'une lampe, d'une prise ; `Bandes`.
4. Écran Lumières, « Tout éteindre » et « Annuler » ; favoris commandables sur l'Accueil.
5. Recette. Installation avec `actives = false`, contrôles, puis `actives = true` et un seul essai
   réel : lampe de la chambre 1 allumée, 40 %, éteinte.

**Fini quand** : arrêter `matter:8` ou `matter:25` est refusé par le service, prouvé par un test **et**
par une demande à l'instance d'essai branchée sur le faux amont ; l'essai réel est confirmé à l'écran et
au journal ; les cinq points de ecrans/05-lumieres.md § 5.

---

## 8. Lot 3b — Pièces, Appareils, climatiseurs, enceinte

**But** : la maison pièce par pièce, et tous les appareils à portée.

**Lire** : ecrans/03-pieces.md ; ecrans/06-appareils.md § 1 à 3 ; ecrans/04-confort.md § 2 et § 3 ;
ecrans/08-musique.md § 2 ; 02 § 3, § 4, § 8 (`clim`, `musique`), § 9 ; 04 § 4 (`RegleThermique`).
Maquette : `thermo`.

**Fichiers** : `src/sujets/{clim,musique}.rs` ; `composants/{RegleThermique,CarteClim}.tsx`,
`ecrans/{Pieces,Appareils}.tsx`, `ecrans/pieces/`, feuilles par genre (`ecrans/appareil/`).

**Étapes** : 1. `clim` et sa commande (suspension avant réglage, prouvée au journal du faux amont) ;
2. `RegleThermique`, `CarteClim`, feuille d'une unité ; 3. `musique` (relais du flux) et feuille de
l'enceinte ; 4. `composer(zone, registre)` et écran d'une pièce ; 5. liste des appareils, filtres dans
l'adresse, Injoignables, Piles ; 6. banc, captures, recette, installation, essai réel sur une unité.

**Fini quand** : les 23 zones et les 62 appareils s'ouvrent ; un réglage manuel tient au-delà de
10 minutes puis l'automatique reprend (observé sur l'unité d'essai) ; points de ecrans/03-pieces.md § 5
et ecrans/06-appareils.md § 6 (1, 2 et 5).

---

## 9. Lot 4 — Confort

**Lire** : ecrans/04-confort.md ; ecrans/09-automatismes.md § 4 ; 02 § 2 (eau), § 8 (`eau`).

**Fichiers** : `src/sujets/eau.rs`, `src/reglages.rs`, `conseil_aerer` dans `synthese.rs` ;
`dessins/Cuve.tsx`, `composants/{CarteEau,FeuilleReglages}.tsx`, `ecrans/Confort.tsx`.

**Étapes** : 1. `eau`, une phrase par raison ; 2. route `reglages` et `FeuilleReglages`, contrôles de
cohérence ; 3. écran ; 4. conseil « aérer », ici et sur l'Accueil ; 5. banc, captures, recette,
installation.

**Fini quand** : les sept points de ecrans/04-confort.md § 8 ; un réglage changé ici apparaît dans la
page Automatismes et son journal (faux amont, puis un essai réel sans effet :
remettre la même valeur).

---

## 10. Lot 5 — Sécurité, Alarmes, « Pourquoi ? »

**Lire** : ecrans/07-securite.md § 1 à 7 ; ecrans/10-alarmes.md ; ecrans/06-appareils.md § 5 ;
ecrans/01-accueil.md § 3 ; 02 § 9 ; 05 § 6.

**Fichiers** : `src/sujets/acces.rs` (lecture seule), `src/pourquoi.rs`, `src/evenements.rs` ;
`composants/{Pourquoi,Bandeau}.tsx`, `ecrans/{Securite,JournalMaison,Alarmes}.tsx`.

**Étapes** : 1. alarmes : « J’ai vu », « Plus tard », « Réveiller », « C’est habituel », bandeau
critique ; 2. passages, nuit, portes ; 3. `evenements` et journal ; 4. `pourquoi`, d'abord les climatiseurs, puis l'eau, puis les
lampes et prises ; 5. banc avec trois contextes enregistrés ; 6. recette, installation.

**Fini quand** : cycle d'alarme complet sur le faux amont ; « Pourquoi ? » juste sur les quatre origines
d'une lampe ; `acces.commande` faux, aucune route de commande de porte.

---

## 11. Lot 6 — Musique, Automatismes

**Lire** : ecrans/08-musique.md ; ecrans/09-automatismes.md ; 02 § 8 (`automatismes`, `musique`), § 9.

**Fichiers** : `src/lecteur.rs` (lectures relayées), `src/journal.rs`, `pausables` et `[maison.automatismes]` dans
les valeurs par défaut ; `ecrans/{Musique,Automatismes,FeuilleAutomatisme}.tsx`, `ecrans/appareil/Lecteur.tsx`,
`composants/Reglages.tsx`.

**Étapes** : 1. routes de lecture et pochettes ; 2. écran Musique ; 3. liste par thème, pause, feuille,
derniers déclenchements ; 4. banc, captures, recette, installation, essai réel : une pause puis une
remise en service.

**Fini quand** : aucun prioritaire pausable, prouvé par un test et par un démarrage refusé ; aucun son
émis pendant la recette ; points de ecrans/08-musique.md § 6 et ecrans/09-automatismes.md § 5.

---

## 12. Lot 7 — Système

**Lire** : ecrans/11-systeme.md ; 02 § 8 (`systeme`), § 10.

**Fichiers** : `src/sujets/systeme.rs`, `ecrans/Systeme.tsx`, `[maison.services]` dans les valeurs par défaut.

**Fini quand** : un service coupé dans le faux amont se voit en 60 s ; aucun identifiant matériel ;
aucune action possible.

---

## 13. Lot 8 — Kiosques, favoris, recherche

**Lire** : ecrans/12-kiosque.md ; ecrans/13-plus-recherche-telephone.md § 1, § 3, § 4 ;
ecrans/01-accueil.md § 5 ; ecrans/06-appareils.md § 4 ; 01 § 10. Maquette : `E.kiosque`.

**Fichiers** : `ecrans/{Kiosque,Kiosques,Favoris}.tsx`, `ecrans/kiosque/calculs.ts`, `ecrans/appareil/Affichage.tsx`,
`composants/Recherche.tsx`, `{recherche,favoris,preferences,raccourcis,extinction,veille}.ts` ; `prochain` dans
`src/sujets/automatismes.rs`.

**Étapes** : 1. favoris, noms courts, masquer, avec le conflit 409 à l'écran ; 2. recherche ; 3. kiosques,
pénombre, anti-marquage ; 4. banc : cinq tailles d'écran, 2 h accélérées ; 5. recette, installation.

**Fini quand** : points de ecrans/12-kiosque.md § 7 et ecrans/13-plus-recherche-telephone.md § 6
(1, 2 et 4).

---

## 14. Lot 9 — Caméras

**Demande** : accord de l'utilisateur pour la mise à jour des caméras ; caméras alimentées ;
emplacements choisis.

**Lire** : 05 § 1 à 5, § 9, § 10 ; ecrans/07-securite.md § 8. Notes du projet
`XIAO-ESP32-S3-Sense/esphome/notes.md` (ne jamais recopier ses adresses ni ses secrets).

**Étapes** : 1. sujet, routes et grille avec des images dessinées ; 2. go2rtc installé, port 1984 fermé
au réseau ; 3. une caméra mise à jour (PowerShell), 24 h d'essai : images reçues, coupures, signal ;
4. les trois autres ; 5. recette, installation.

**Fini quand** : 05 § 10, points 1 à 5.

**Fait** : go2rtc installé ; les quatre caméras ont les mêmes réglages et une adresse fixe, gardés après redémarrage ;
elles sont dans Sécurité (en essai, sans `lieu`), orientation réglable.

**Reste, si l'utilisateur garde ces caméras** : 1. adresses réservées dans le routeur ; 2. leur emplacement (`lieu`) ;
3. 24 h d'essai.

---

## 15. Lot 10 — HTTPS local, application, notifications

**Demande** : accord pour installer une autorité de certification sur chaque appareil, et pour le passage
des notifications par le service du navigateur (donné le 28/12/2026).

**Lire** : ecrans/13-plus-recherche-telephone.md § 5 ; 01 § 12.

**Fini quand** : cadenas valide sur les téléphones de la maison ; installation « Maison » hors ligne
lisible (« Le Pi5 ne répond pas. ») ; une notification d'essai reçue ; `http://…:8100` inchangé.

**Reste, sur chaque téléphone** : ouvrir `http://<adresse du Pi5>:8100/telephone` et suivre les trois cartes.

---

## 16. Lot 11 — Portier vidéo

**Matériel** : UniFi G6 Pro Entry et Door Hub Mini, attendus à la mi-janvier 2027.

**Demande** : la préparation de 05 § 7 faite ; accord écrit pour l'ouverture (étape 11.3 seulement).

**Lire** : 05 § 6 à 10 ; ecrans/07-securite.md § 8. Maquette : `E.appel`.

| Étape | Contenu | Fini quand |
|---|---|---|
| 11.1 Voir | `[unifi]`, client Protect et Access en lecture, caméra dans Sécurité (WebRTC), position de la porte | direct en moins de 2 s ; porte ouverte à la main : l'écran le dit en moins de 3 s |
| 11.2 Sonner | événements, fenêtre d'appel, image au journal, Telegram, notification du téléphone | 05 § 10, point 7 ; un appel manqué laisse une image et une ligne au journal |
| 11.3 Ouvrir | `Verrou` vers le Door Hub Mini | 05 § 10, points 8 et 9 |
| 11.4 Parler | son du portier, puis micro si l'essai de 05 § 8 réussit | une phrase entendue dans les deux sens, ou la limite écrite à l'écran |

Chaque étape s'installe seule. À chacune : couper le portier ou la console du réseau n'empêche rien d'autre.

---

## 17. Lot 12 — Mois et année

**Demande** : deux mois d'agrégats (route `energie/jours`) pour voir la vue « Année » se remplir ; elle est
juste dès le premier jour. Les agrégats mesurés par ce service commencent le 22 décembre 2026 ; ceux d'avant sont repris
(02-donnees.md § 7 bis), dès le 17 décembre 2025.

**Lire** : ecrans/02-energie.md § 4 ; 01 § 9.

**Fichiers** : route `energie/mois` ; vue « Année » (12 mois, comparaison à l'année précédente dès
qu'elle existe), vue « 12 mois » glissante, origine de la consommation, résumé mensuel (« Le meilleur jour », « Le jour le plus gourmand »).

**Fini quand** : la somme des mois égale la somme des jours à 0,1 kWh près ; un mois incomplet le dit
(« 18 jours sur 31 »).

---

## 18. Lot 13 — Météo

**Demande** : une clé OpenWeatherMap, posée par l'utilisateur dans un fichier du Pi5.

**Lire** : ecrans/14-meteo.md.

**Fichiers** : `src/meteo.rs`, `src/sujets/meteo.rs`, `ui/src/ecrans/Meteo.tsx` ; banc `meteo.mjs` et `essais/meteo.mjs`.

**Fini quand** : les cinq points de ecrans/14-meteo.md § 3.

---

## 19. Lot 14 — Radars de présence

**Demande** : l'adresse IP de chaque radar, donnée dans l'application.

**Lire** : ecrans/15-presence.md ; `contrib/radars/README.md`.

**Fichiers** : service `contrib/radars` ; home-rules (`objets.rs`, `registre.rs`, `runtime.rs` : objets `radar:<id>`) ; `src/radars.rs`,
`src/sujets/radars.rs`, `ui/src/ecrans/Presence.tsx`, `ui/src/ecrans/presence/` ; banc `radars.mjs` et `essais/presence.mjs`.

**Fini quand** : les six points de ecrans/15-presence.md § 5.

---

## 20. Lot 15 — Maquette et plans

**Demande** : les fichiers du projet des étages, posés sur le Pi5, jamais dans le dépôt.

**Lire** : ecrans/16-maquette.md.

**Fichiers** : `src/plans.rs`, `ui/src/ecrans/Pieces.tsx`, `ui/src/ecrans/pieces/` (`Maquette.tsx`, `Plans.tsx`, `scene.ts`, `etages.ts`),
`ui/src/styles/maquette.css` ; banc `maquette.mjs` et `essais/maquette.mjs`.

**Fini quand** : les cinq points de ecrans/16-maquette.md § 4.
