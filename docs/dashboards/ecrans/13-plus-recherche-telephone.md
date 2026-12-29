# Plus, recherche, téléphone

| | |
|---|---|
| Routes | `/plus` ; recherche : fenêtre sur tout écran |
| Sujets | `registre`, `automatismes`, `alarmes` |
| Lots | 0 (thème, liens), 8 (recherche, kiosques, préférences), 10 (application installée, notifications) |

---

## 1. Plus (`/plus`)

| Groupe | Entrées |
|---|---|
| Écrans | Confort, Lumières, Musique, Alarmes (avec pastille), Automatismes, Appareils, Système, Écrans muraux |
| Cet écran | Thème (Automatique, Clair, Sombre) ; Favoris ; « Recharger » |
| Pages existantes | § 2 |
| À propos | version, « Liaison directe » ou « coupée », adresse du service |

---

## 2. Pages existantes

Elles restent la référence pour configurer et diagnostiquer. Liens ouverts dans le même onglet, avec
l'icône `external-link`.

| Groupe | Page | Adresse |
|---|---|---|
| Énergie | Tableau de bord, BMS, Compteurs, Prises Tasmota, Commutateur, Synoptique | `:8080/dashboard`, `/dashboard/bms/1`, `/dashboard/et112`, `/dashboard/tasmota`, `/dashboard/ats`, `/dashboard/visualization` |
| Confort | Climatisation Toshiba | `:8080/dashboard/toshiba` |
| Radio | Matter, Bluetooth | `:8080/dashboard/matter`, `/dashboard/ble` |
| Maison | Automatismes, Appareils, Lieux, Registre, Journal, Énergie prévue, Changements | `:8092/#/automatismes`, `#/appareils`, `#/appareils/lieux`, `#/appareils/registre`, `#/journal`, `#/energie`, `#/changements` |
| Musique | Musique | `:8092/musique/` |
| Système | Alertes, Moniteur, Console, Journaux, Réglages, Grafana | `:8080/dashboard/alerts`, `/dashboard/monitor`, `/dashboard/console`, `/dashboard/logs`, `/dashboard/settings`, `:3000` |

`<hôte>` = nom d'hôte de la page (`location.hostname`), jamais une adresse écrite dans le code.

---

## 3. Recherche

Ctrl+K (Cmd+K sur Mac), `/` hors d'un champ, ou l'icône `search` de l'en-tête. Fenêtre centrée ; plein
écran sur téléphone, clavier ouvert.

| Type | Exemple | Résultat |
|---|---|---|
| Appareil | « lampe 1 » | son état et son interrupteur, sur place ; Entrée ouvre sa feuille |
| Pièce | « chambre 2 » | la page de la pièce |
| Écran | « batteries » | l'écran ou l'onglet |
| Automatisme | « veilleuse » | sa feuille |
| Action | « tout éteindre » | tout éteindre (« Annuler » pendant 10 s), changer de thème, modifier les favoris |
| Page existante | « grafana » | le lien |

- Fonction pure `chercher(texte, index)` : minuscules, sans accents, tous les mots présents ; score : début
  du nom, début d'un mot du nom ou du lieu, ailleurs ; un nombre vaut un nombre entier (« 2 » ne trouve pas « 32 ») ;
  à égalité : action, pièce, écran, appareil, automatisme, page. 12 résultats ; les 5 derniers choix en tête quand le
  champ est vide. Un appareil masqué n'y est pas.
- **Synonymes** (`SYNONYMES` dans `recherche.ts` : des mots français, rien de propre à la maison) : `sdb` = salle de
  bain, `clim` = climatiseur, `frigo` = réfrigérateur, `ballon` = chauffe-eau, `bms` = batterie, `mppt` = chargeur solaire,
  lampe = lumière.
- Flèches pour choisir, Entrée pour ouvrir, Échap pour fermer ; `role="combobox"`, `aria-activedescendant`.
- Aucune recherche ne part sur le réseau.

---

## 4. Téléphone

- **Barre du bas** : Accueil, Énergie, Pièces, Sécurité, Plus (04 § 2). Un second appui sur l'écran actif
  remonte en haut.
- Pas de survol : rien n'est accessible seulement au survol ; les bulles de graphique suivent le doigt.
- Geste « retour » du système : ferme la feuille, puis revient à l'écran précédent.
- `viewport-fit=cover`, marges sûres, `font-size` des champs ≥ 16 px (pas de zoom automatique d'iOS).
- Listes longues : pas de défilement infini ; « Voir tout ».
- « Tirer pour recharger » du navigateur : laissé tel quel ; la page se remet à jour seule de toute
  façon.
- **Ajouter à l'écran d'accueil** : `manifest.webmanifest` (nom « Maison », icônes 192 et 512 px,
  `display: standalone`) et `apple-touch-icon` dès le lot 0 : l'icône ouvre l'écran. Installation complète,
  hors ligne et notifications demandent HTTPS (lot 10).

---

## 5. Lot 10 : HTTPS local, application, notifications

| Étape | Contenu |
|---|---|
| Certificat | autorité locale propre à la maison (`mkcert` sur le PC), certificat pour `santuario.local` et l'adresse du Pi5 ; autorité installée sur chaque appareil ; clé privée seulement sur le Pi5 |
| Service | seconde écoute `0.0.0.0:8443` (`axum-server`, `rustls`) ; 8100 reste ouvert |
| Application | `service-worker.js` : garde la coquille (JS, CSS, police), **jamais les données** ; hors ligne : « Le Pi5 ne répond pas. » |
| Notifications | Web Push (VAPID, clé privée sur le Pi5) ; abonnement par appareil ; envoi pour les alarmes critiques et l'appel au portier seulement ; Telegram reste en place |
| Conséquence | le synoptique en iframe est bloqué depuis HTTPS : l'onglet n'offre que le lien |

L'envoi d'une notification passe par le service de push du fabricant du navigateur (Google, Apple,
Mozilla) : contenu chiffré, mais hors du réseau local. À accepter par l'utilisateur avant le lot.

---

## 6. À vérifier

1. Recherche : « lampe chambre 1 », « sdb », « clim cuisine », « tout éteindre » : bon premier résultat ;
   réponse en moins de 16 ms sur 62 appareils et 35 automatismes.
2. Thème : aucun éclair blanc au chargement en sombre ; le bouton Clair ou Sombre est sur chaque page, et le
   choix vaut pour toutes (essai `theme`).
3. iPhone et Android réels, en portrait : barre du bas jamais couverte, aucun zoom involontaire.
4. Tous les liens du § 2 répondent (contrôle automatique : code 200).
