# Écran Automatismes

**Question** : que fait la maison toute seule, et puis-je l'ajuster sans rien casser ?

| | |
|---|---|
| Routes | `/automatismes`, feuille `?automatisme=<id>` |
| Sujets | `automatismes`, `registre`, `plan` |
| Lots | 4 (réglages par curseur, appelés depuis Confort), 6 (écran, pause, derniers déclenchements) |

Créer, modifier, simuler et activer un automatisme restent dans la page existante
(`:8092/#/automatismes`). Cet écran montre, met en pause ce qui peut l'être, et règle des curseurs.

---

## 1. Liste

- `h1` « Automatismes » ; phrase : « 24 en service. Prochain : préchauffage à 14:30. »
- Vues : « En service », « À l’arrêt », « Tous ». Par défaut « En service », qui garde aussi ceux mis en
  pause d'ici : on les y retrouve pour les remettre. « À l’arrêt » : des versions gardées en réserve.
- **Noms et phrases simples** : `[maison.automatismes]` donne à chaque automatisme en service un nom d'une
  ligne, une phrase et, s'il est `pausable`, la conséquence d'une pause. Un automatisme absent de cette table
  prend le nom de home-rules sans ses parenthèses et la première phrase de sa description.
- Regroupés par thème (`theme`), d'après les `objets`, première ligne vraie :

| Thème | Condition |
|---|---|
| Musique et annonces | contient `musique:enceinte` |
| Climatisation | un objet `toshiba:` |
| Eau chaude | contient `lg:chauffe-eau` |
| Lumières | une lampe |
| Énergie | un objet `deye:`, `victron:`, `shelly:`, `bms:` |
| Appareils | une prise |
| Surveillance | sinon |

Ordre des cartes : Lumières, Climatisation, Eau chaude, Musique et annonces, Appareils, Énergie, Surveillance.

**Un rang** : nom, phrase, « Dernier : 18:07 » ; puces « Prioritaire », « En pause », « Suspendu », « Observe »,
« Brouillon » (seulement s'il observe encore : home-rules garde l'origine d'un brouillon après sa mise en
service) ; interrupteur pour les seuls automatismes de `pausables`. Une erreur (`erreur`) : ligne en couleur
d'alarme avec le texte.

---

## 2. Mettre en pause

`[commandes] pausables`, dans les valeurs par défaut du service :

```toml
pausables = ["annonce-batterie", "annonce-lave-linge", "bouton-chambre", "chambre2-froid-nuit",
             "lave-linge-fin", "molette-b1-canal1", "molette-b2-canal1", "molette-b2-musique",
             "molette-b3-canal1", "presence-sdb2", "presence-sdb3", "reveil-musique-semaine",
             "veilleuse-nanoleaf"]
```

**Jamais dans cette liste** : les prioritaires (chauffe-eau, Shorai, budget), les programmes de réglage
(Toshiba, DEYE), la bouilloire (c'est sa coupure de sécurité), `surveillance-froid`, `piles-faibles`,
`lave-linge-programme`. Deux contrôles au démarrage, chacun avec un arrêt et un message : la configuration ne
nomme ni programme (`…-programme`), ni `surveillance-froid`, ni `piles-faibles`, ni un automatisme sans phrase
de pause ; aucun de ceux qu'elle nomme n'est `prioritaire` pour home-rules. Un automatisme devenu prioritaire
ensuite perd son interrupteur, et sa commande est refusée.

- Interrupteur : `automatisme:<id>`, `etat` = `inactif` ou `actif`.
- **Une pause se voit** : puce « En pause » dans la liste, rappel dans la feuille des appareils
  concernés, et dans « À traiter » pour un prioritaire arrêté ailleurs.
- Mettre en pause un automatisme de lumière dit sa conséquence : « En pause, la présence n’allume plus
  la salle de bain 2. » Cette phrase remplace la description du rang et se lit dans la feuille de l'appareil.
- Une pause n'a pas de fin automatique ; la phrase le dit.

---

## 3. Feuille d'un automatisme

| Partie | Contenu |
|---|---|
| Titre | nom, état, puces, interrupteur s'il est `pausable` |
| Ce qu’il fait | la phrase, et la description complète repliée |
| Appareils | tuiles des `objets` |
| Réglages | § 4, si `reglages` |
| Derniers déclenchements | `GET /automatismes/<id>/journal` : `EntreeJournal[]`, 20 au plus sur 200 lues : phrase du déclencheur (02 § 9), actions (« Chambre 1 allumée »), erreur ; les évaluations sans effet qui se suivent n'en font qu'une (« 12 évaluations sans effet ») |
| Pied | « Ouvrir l’éditeur » : `:8092/#/automatisme/<id>`, ou `:8092/programmes?id=<id>` pour un programme |

Source du journal : `HR:/api/journal?automatisme=shorai-32-programme&limite=20`. Une décision publiée se lit par sa
raison ; un réglage changé, par son nom simple et sa valeur, sans l'adresse de l'écran qui l'a envoyé.

---

## 4. Réglages par curseur

`GET /api/v1/maison/automatismes/<id>/reglages` → `Reglage[]` ([types.ts](../reference/types.ts)). Le
service lit `HR:/api/automatismes/chauffe-eau-programme/direct#/blocks` et garde les blocs `Slider` et
`Checkbox` :

| Champ | Source dans le bloc |
|---|---|
| `bloc` | clé du bloc (36 caractères) |
| `libelle` | `label` |
| `genre` | `name` : `Slider` → `curseur`, `Checkbox` → `case` |
| `valeur` | `outputs.out.value` ; à défaut `editor.widget.config.value` |
| `min`, `max`, `pas`, `unite` | `editor.widget.config` : `min`, `max`, `step`, `unit` (espaces retirés) |
| `cle` | repère des contrôles de cohérence, donné par `[maison.reglages]` : `turbo_haut`, `turbo_bas`, `budget`, `depart`, `priorite` ; sinon `null` |

La feuille s'ouvre par l'adresse, sur n'importe quel écran : `?reglages=<id>`. Programme absent de
`[commandes] reglables` : 404 ; home-rules muet : 502, avec une phrase.

Commande : `automatisme:<id>`, `consigne:<bloc>`, valeur. La réponse 2xx vaut confirmation ; la page relit
ensuite la route.

**Réglages offerts** (bornes relevées ; elles viennent toujours de la route) :

| Programme | Réglages |
|---|---|
| `chauffe-eau-programme` | SOC minimum pour chauffer 50–100 % ; Irradiance minimale 0–600 W/m² ; Cuve chaude à partir de 40–70 °C ; TURBO au-dessus de 80–100 % ; TURBO tenu jusqu’à 80–100 % ; Suivre le plan |
| `toshiba-reglages-programme` | Budget 300–3 000 W ; Démarrage sous 0–3 000 W ; Stabilisation 1–120 min ; Arrêt minimal 1–240 min ; priorité de chaque unité 1–3 |
| `shorai-31-programme`, `-32-`, `-33-` | Consigne de préchauffage 18–24 °C ; Préchauffage du plan |
| `bouilloire-programme` | Réglage puissance 1 000–1 300 W ; Seuil de chauffe 500–1 300 W ; Délai avant coupure 1–15 min ; Attente avant rallumage 1–15 min |
| `lave-linge-programme` | Cycle lancé au-dessus de 10–300 W ; Cycle fini sous 0,5–20 W ; après 1–15 min ; un message toutes les 1–48 h |

- Les réglages des DEYE (`deye-reglages-programme`) ne sont pas offerts : ils protègent l'installation.
  Lien vers la page existante.
- Libellé amont rendu plus simple par la configuration `[maison.reglages]`
  (`"SOC minimum pour chauffer" = { nom = "Batterie minimum pour chauffer" }`, avec `cle` au besoin).
- Cinq valeurs entières au plus (priorité) : des boutons à la place du curseur.
- **Curseur** : envoi au relâcher, valeur précédente rappelée (« Avant : 95 % ») avec « Rétablir » jusqu'à
  la fermeture de la feuille.
- **Cohérence** : « TURBO tenu jusqu’à » reste au-dessous de « TURBO au-dessus de » ; « Démarrage sous »
  au plus égal au budget ; deux unités n'ont pas la même priorité (la page propose l'échange). Contrôle
  dans l'interface, avant l'envoi, avec la phrase qui explique.
- Ces curseurs sont ceux de la page Automatismes : même valeur, même effet. home-rules note chaque envoi au
  journal de l'automatisme, et un événement `changement` quand la valeur change ; l'historique des versions ne
  garde que le programme lui-même.

---

## 5. À vérifier

1. 35 automatismes, 24 en service, thèmes du § 1 (registre enregistré).
2. Aucun interrupteur sur un prioritaire ; une commande forgée vers `chauffe-eau-programme` : 422.
3. Réglages : 7 programmes, nombre de réglages exact, bornes respectées, valeur relue.
4. Démarrage refusé si `pausables` contient un prioritaire (test).
5. Une pause faite ici se voit dans la page existante, et inversement (faux amont).
