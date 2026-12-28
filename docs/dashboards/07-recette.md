# 07 — Banc d'essai et recette

Comment prouver qu'un lot est bon, sans jamais agir sur la vraie maison. Le banc est le premier code du
lot 0 ; chaque lot y ajoute ses cas.

---

## 1. Principe

```
donnees/<jeu> ──► amont.mjs (faux daly, home-rules, energy-manager, courtier MQTT ; 127.0.0.1)
                                   │
                      santuario-maison (service.mjs) ──► Edge sans tête (test.mjs, captures.mjs)
```

- **Le vrai binaire, la vraie interface, un faux amont.** Aucune requête d'écriture ne part vers le
  Pi5 : le banc n'écrit que des adresses `127.0.0.1` dans la configuration du service, et un essai échoue
  si le faux amont reçoit une écriture.
- Tout se joue en moins d'une minute, sur le PC : un essai (`essais/<nom>.mjs`) a son amont, son service et
  ses ports ; ils tournent en parallèle.
- Le temps est simulé : `SANTUARIO_HORLOGE` (ms Unix) fixe l'heure du service, qui avance ensuite
  normalement. Absente en production ; un test vérifie que l'unité ne la contient pas.

```bash
cd /c/Daly-maison/scripts/maison-bench && npm ci
node test.mjs                 # tout
node test.mjs direct sources  # certains essais
node servir.mjs calme         # l'interface sur un jeu, http://127.0.0.1:8101
node servir.mjs calme --captures=C:/t/cap /plus   # captures de ces écrans
```

Dépendance : `puppeteer-core` 24.34.0 (Edge installé, comme `outils/captures.mjs`).

---

## 2. Documents enregistrés

`enregistrer.mjs <nom>` lit la maison (GET seulement) et écrit `donnees/<nom>/<clé>.json`, avec les clés des
relevés du service (`releves.rs`). `jeu.json` donne l'heure du jeu, sa `base` (les fichiers identiques ne sont
pas répétés) et des `changements` appliqués à la lecture. Avec `--instant=`, l'état passé est reconstitué :
séries de mesures, derniers événements, prévision de la veille.

| Jeu | Contenu | Sert à |
|---|---|---|
| `calme` | 27/12/2026, 14:00 : grand soleil, batterie en charge, tout en ligne | aspect normal |
| `nuit` | 27/12/2026, 20:10 : sans soleil, batterie en décharge, deux lampes injoignables | flux inversé, valeurs à 0 |
| `alarme` | `calme` avec 2 alarmes, dont une critique (lot 1) | À traiter, bandeau |
| `degrade` | sources muettes, `null`, appareils injoignables, points sans série (lot 1) | états |
| `ete` | `calme` avec deux unités en Froid et en Sec, une injoignable, hors saison, budget dépassé (lot 4) | Confort en été ; `calme` couvre l'hiver |

Les mêmes jeux servent aux tests Rust (`sujets/contrat.rs`).

**Anonymisation** (`anonymiser.mjs`, `node anonymiser.mjs` lance ses tests) : seuls les champs utiles au service
sont gardés ; identifiants BLE remplacés (`ble:000000000001`…), noms portant une fin de MAC ou un prénom
remplacés. Un fichier où il reste une adresse, un identifiant ou un champ interdit n'est pas écrit. Le contrôle
`outils/controle.py --local` parcourt aussi ce dossier. **Un jeu ne se commite qu'après avoir été relu.**

---

## 3. Faux amont (`amont.mjs`)

| Fonction | Détail |
|---|---|
| Lecture | sert les documents du jeu, à son heure |
| Changements | `changer({point, valeur})` ou `changer({cle, chemin, valeur})` ; un point Matter réveille le service par MQTT |
| Pannes | `panne({source, genre})` : `coupe`, `muette`, `lente`, `500` ; sans `genre`, fin de la panne |
| Écritures | notées dans `recu` et refusées (405) ; un essai échoue si une seule a eu lieu |
| Commandes | un essai qui exporte `commandes = true` a un service où elles sont en service ; `obeir({delai, sourds, refus})` accepte les routes de `commandes.rs` et applique l'effet après 300 ms ; `sourds` : acceptées, l'état ne change pas ; `refus` : message d'erreur par appareil |
| Passé | allumages des lampes et puissance des prises : une journée type, répétée depuis le 22/12 |
| Réglages | `…/direct` d'un programme et changement d'une consigne : la valeur se relit aussitôt |
| Climatiseurs | règle suspendue, réglage, documents et points changés ensemble ; heures de marche et température d'une journée type |
| Enceinte | flux du lecteur (SSE), commandes appliquées et renvoyées aussitôt, pochette dessinée |
| Caméras (lot 9) | images dessinées, MJPEG |

Lancé seul (`node amont.mjs calme`), il se pilote par `POST http://127.0.0.1:18092/banc/<fonction>`.

---

## 4. Ce qui se teste, et où

| Niveau | Outil | Contenu |
|---|---|---|
| Calculs | `cargo test` | chaque fonction de `sujets/`, `synthese.rs`, `energie.rs`, `commandes.rs`, avec les jeux ; mêmes cas que `reference_calculs.py --tests` |
| Contrat | `cargo test` | chaque document se sérialise avec exactement les champs de `types.ts` (test `contrat`) ; `aucun_identifiant_materiel` |
| Mise en forme | `vitest` | `format.ts`, phrases d'écran, `presenter`, échelles des dessins, `direct.ts`, `commande.ts` |
| Écrans | `test.mjs` | parcours réels dans Edge, console sans erreur |
| Aspect | `captures.mjs` | trois largeurs, deux thèmes, aucun débordement |
| Maison réelle | `controle.py`, `reference_calculs.py` | sources toujours là, nombres égaux |

**Test `contrat`** : `types.ts` est la source. Un script de construction (`ui/scripts/contrat.mjs`) en
tire la liste des champs par interface (`contrat.json`) ; le test Rust compare avec les documents
construits. Un champ ajouté d'un seul côté fait échouer la construction.

---

## 5. Captures

```bash
node docs/dashboards/outils/captures.mjs C:/t/cap http://127.0.0.1:8101/ http://127.0.0.1:8101/energie \
  --largeurs=390,820,1440 --themes=clair,sombre
```

Il échoue sur une erreur de console ou un débordement horizontal. Regarder ensuite les images, une par
une, à côté de la maquette :

1. Même hiérarchie : le titre, puis le nombre, puis le détail.
2. Aucun texte coupé, aucun chevauchement, aucun cadre vide.
3. Les couleurs d'alarme n'apparaissent que pour une alarme.
4. En sombre : textes lisibles, pas de blanc pur en grande surface.
5. Sur téléphone : le pouce atteint les commandes ; la barre du bas ne cache rien.

Les captures ne sont pas commitées, sauf celles de la maquette.

---

## 6. Recette d'un lot

**Sur le PC**

1. `cargo test`, `cargo clippy -D warnings`, `npm run build` (types, vitest, budget).
2. `node test.mjs`, puis les captures regardées.
3. `python -X utf8 docs/dashboards/outils/controle.py` : conforme.
4. Essai à la main sur `config.dev.toml` : amont réel, lecture seule.

**Sur le Pi5** (01 § 16)

5. Compilation et tests, empreinte notée.
6. Instance d'essai sur 8101, commandes désactivées : mêmes valeurs que les pages existantes, 30 min
   sans erreur au journal.
7. Installation, PID avant et après : seul `santuario-maison` change.
8. Contrôles en service (§ 7), puis `git push` (01 § 16, règles de sécurité du § 8).

---

## 7. Contrôles en service

| Contrôle | Attendu |
|---|---|
| `curl -s :8100/api/v1/maison/etat` | 200, toutes les sources `ok` |
| Titre, phrase et nombres de l'Accueil, contre `reference_calculs.py` | identiques (à 1 % près) ; la différence sur les points à regarder s'explique : le script ne compte que les alarmes |
| `ps -o rss=,pcpu= -p <pid>` avec 3 écrans ouverts | bornes de 01 § 14 |
| `journalctl -u santuario-maison -p warning --since -30min` | vide, ou expliqué |
| Pages existantes | inchangées, même temps de réponse |
| Alarmes de la maison | aucune nouvelle |

**Commandes, à partir du lot 3** : l'utilisateur est prévenu, puis un seul essai par famille, sur un
appareil sans conséquence (lampe de la chambre 1 : allumer, 40 %, éteindre). Aucun son, aucune clim,
aucune prise protégée sans son accord.

---

## 8. Avant de pousser

- `git log origin/main..` (ou `origin/feat/maison..`) : seulement ses propres commits.
- Recherche de secrets et d'identifiants : `controle.py --local`, et
  `git diff origin/main... | grep -nEi "([0-9a-f]{2}:){5}[0-9a-f]{2}|token|password|psk"`.
- Aucun jeu enregistré non relu, aucune capture de la vraie maison.
- Documents d'état à jour (`docs/PLAN-dashboards-maison.md` § 7) : l'état courant, sans récit.
