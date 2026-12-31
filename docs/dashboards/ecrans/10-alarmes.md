# Écran Alarmes

**Question** : qu'est-ce qui ne va pas, depuis quand, et que dois-je faire ?

| | |
|---|---|
| Route | `/alarmes` |
| Sujets | `alarmes`, `synthese` |
| Lot | 5 ; la carte « À traiter » de l'Accueil dès le lot 1 |

Les règles d'alarme, leurs seuils, leurs envois Telegram, leur éditeur, les indicateurs et le journal restent
dans la page Alertes (`:8080/dashboard/alerts`). Les alarmes en cours ne se traitent qu'ici : `#encours`
de cette page y mène.

---

## 1. Contenu

| Section | Éléments | Actions |
|---|---|---|
| À traiter | tout `synthese.a_traiter`, sans limite | celles de l'Accueil (ecrans/01-accueil.md § 3) |
| Actives, déjà vues | `active` et `acquittee` | « Plus tard » ; « J’ai vu » si elle s'est déclenchée de nouveau depuis |
| En sommeil | `sommeil` non nul : « jusqu’à 21:00 · motif » | « Réveiller » : `alarme:<id>`, `reveiller`, `{silence}` ; « J’ai vu » |
| Couvertes par une autre | `masquee_par` : « couverte par « {règle} » » | « J’ai vu », « Plus tard » |
| Terminées depuis 7 jours | revenues à la normale et vues | — |
| Maintenance | des travaux sur un appareil : ses alarmes se taisent | appareil (ou étiquettes, une par ligne), durée, motif obligatoire : `alarme`, `maintenance`, `{filtres, duree_s, motif}` |

- **« Plus tard »** : 1 h, 8 h, 24 h, ou « Autre… » (30 min à 7 jours, avec un motif) ; `sommeil`,
  `{regle, instance, duree_s, motif}`.
- **« J’ai vu les N terminées »**, dans le titre de « À traiter » dès deux alarmes revenues à la normale
  sans avoir été vues : `alarme`, `acquitter_revenues`. Les actives restent.
- Valeur : « 84 mV » d'après l'unité de la règle ; sinon la valeur brute, dans le détail déplié.
- Section vide : absente. Tout vide : « Aucune alarme. » et « La dernière date de lun. 18:20. »
- « Terminées » : `GET /evenements?types=alarme_declenchee,alarme_resolue`, une ligne par nom, 20 au plus :
  « Batterie basse · 47 min · hier 02:10 », « Écart de cellules · 4 fois · hier 02:10 ».
- Pied : « Règles d’alerte », « Indicateurs », « Journal complet » vers la page Alertes ; « Les voir ou les
  lever » mène aux silences (`#routage`).

---

## 2. Un élément

Icône et barre de gravité, `description`, ce qu'elle concerne et sa valeur (« Batterie 360 Ah · 84 mV »),
« depuis 47 min ». Appui sur le titre : déplie la règle, l'origine (« BMS », « Mesures ») et, si l'objet est
reconnu, un lien vers sa feuille.

- `critique` : bouton plein. `haute` : contour. Jamais plus de deux boutons visibles, le reste dans un
  menu.
- Tri : gravité, puis la plus récente. Une alarme ne bouge pas sous le doigt : le nouvel ordre attend la
  fin du geste.

---

## 3. Sur les autres écrans

- **Pastille** sur « Alarmes » (rail) et « Plus » (téléphone) : `resume.a_traiter` ; couleur critique si
  `critiques_a_traiter` > 0.
- **Bandeau** sous le titre de chaque écran (sauf l'Accueil et Alarmes, qui la montrent déjà), seulement pour une alarme critique non vue : texte, « Voir »,
  « J’ai vu ». Une seule ligne ; plusieurs critiques : « 2 alarmes critiques ».
- **Annonce** : `aria-live` à l'apparition d'une critique, une fois.
- **Aucun son, aucun clignotement.** Telegram et, au lot 10, les notifications du téléphone préviennent
  hors de l'écran.

---

## 4. À vérifier

1. Cycle complet dans le faux amont : apparition, « J’ai vu », retour à la normale, disparition ;
   puis sommeil de 1 h et réveil.
2. `instance` avec des caractères spéciaux : rendue à l'identique dans la commande.
3. 40 alarmes d'un coup : l'écran reste fluide ; l'Accueil en montre 3 et « Et 37 autres ».
4. Refus amont : message sur la ligne, l'alarme reste.
