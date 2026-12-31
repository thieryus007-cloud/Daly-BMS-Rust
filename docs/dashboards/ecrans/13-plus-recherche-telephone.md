# Plus, recherche, téléphone

| | |
|---|---|
| Routes | `/plus`, `/telephone` ; recherche : fenêtre sur tout écran |
| Sujets | `registre`, `automatismes`, `alarmes` |
| Lots | 0 (thème, liens), 8 (recherche, kiosques, préférences), 10 (application installée, notifications) |

---

## 1. Plus (`/plus`)

| Groupe | Entrées |
|---|---|
| Écrans | Confort, Lumières, Musique, Alarmes (avec pastille), Automatismes, Appareils, Système, Écrans muraux, Téléphone |
| Cet écran | Thème (Automatique, Clair, Sombre) ; Favoris ; « Recharger » |
| Pages existantes | § 2 |
| À propos | version, « Liaison directe » ou « coupée », adresse du service |

---

## 2. Pages existantes

Elles restent la référence pour configurer et diagnostiquer ce que l'application ne fait pas. Liens ouverts dans le même onglet, avec
l'icône `external-link`.

| Groupe | Page | Adresse |
|---|---|---|
| Énergie | Fiche d’un BMS, Commutateur, Synoptique, Énergie prévue | `:8080/dashboard/bms/1`, `/dashboard/ats`, `/dashboard/visualization`, `:8092/#/energie` |
| Maison | Climatisation Toshiba, Automatismes, Appareils, Lieux, Registre, Musique | `:8080/dashboard/toshiba`, `:8092/#/automatismes`, `#/appareils`, `#/appareils/lieux`, `#/appareils/registre`, `/musique/` |
| Diagnostic | Règles d’alerte, Indicateurs d’alarmes, Journal des alarmes, Moniteur, Matter, Bluetooth, Journal, Changements, Console, Journaux, Réglages, Grafana | `:8080/dashboard/alerts`, `#indicateurs`, `#journal`, `/dashboard/monitor`, `/dashboard/matter`, `/dashboard/ble`, `:8092/#/journal`, `#/changements`, `:8080/dashboard/console`, `/dashboard/logs`, `/dashboard/settings`, `:3000` |

Batteries, compteurs, prises et alarmes en cours n'ont plus de page à part : leurs anciennes adresses
mènent aux écrans Énergie › Batteries, Énergie › Usages et Alarmes.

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
  `display: standalone`) et `apple-touch-icon` : l'icône ouvre l'écran. Page hors ligne et notifications demandent
  l'adresse sécurisée (§ 5).

---

## 5. Adresse sécurisée, application, notifications

Écran **Téléphone** (`/telephone`, dans Plus), trois cartes dans l'ordre à suivre. Il reconnaît l'appareil (iPhone,
Android, ordinateur) et ne montre que ses étapes ; ce qui est fait se lit « Cet appareil l'utilise. », « Maison est
installée sur cet appareil. », « Cet appareil est prévenu. ».

| Élément | Contenu |
|---|---|
| Adresse | `https://<adresse du Pi5>:8443`, ou `pi5compute.local` ; `http://…:8100` reste ouvert et ne change pas |
| Certificat | `contrib/maison/https/certificat.sh`, lancé sur le Pi5 : une autorité « Maison Santuario » (dix ans) et le certificat du Pi5 (800 jours : un iPhone refuse au-delà de 825). L'autorité ne vaut que pour l'adresse et le nom du Pi5 (`nameConstraints`) ; sa clé ne quitte pas le Pi5 |
| Sur chaque appareil | télécharger `maison.crt` depuis l'écran, l'installer : geste de la personne, une fois par appareil |
| Service | seconde écoute, `[https] ecoute = "0.0.0.0:8443"` (`https.rs`, `rustls`) ; sans certificat lisible, l'adresse simple marche quand même et le journal dit pourquoi |
| Application | `service-worker.js` garde une seule page, « Le Pi5 ne répond pas. », **jamais une donnée** ; elle réessaie toutes les cinq secondes et rend l'écran demandé dès que le Pi5 répond. Hors de la maison, elle dit que c'est normal |
| Notifications | Web Push : chiffré pour l'appareil (RFC 8291), signé par une clé créée sur le Pi5 (`notifications.cle`, à côté de la base) ; `webpush.rs`, `notifications.rs` |
| Ce qui part | une alarme **critique** en cours, ni vue, ni en sommeil, ni masquée : une seule fois, même après un redémarrage ; revenue, pas avant 30 min. Trois essais (0, 10 et 60 s) ; gardée quatre heures pour un téléphone éteint. L'appel au portier s'y ajoutera au lot 11 |
| Telegram | ne change pas : c'est le moteur d'alarmes qui l'envoie |
| Synoptique | en HTTPS le navigateur bloque le cadre : l'onglet n'offre que le lien |

L'envoi passe par le service de notification du fabricant du navigateur (Google, Apple, Microsoft, Mozilla) : contenu
chiffré, mais hors du réseau local. Rien ne lui donne le nom ni l'adresse de l'utilisateur.

**iPhone** : les notifications n'existent que pour l'application posée sur l'écran d'accueil (iOS 16.4 ou plus).
**Refaire le certificat** avant son échéance, dite sur l'écran : relancer `certificat.sh`, puis redémarrer
`santuario-maison` ; les téléphones n'ont rien à refaire.

---

## 6. À vérifier

1. Recherche : « lampe chambre 1 », « sdb », « clim cuisine », « tout éteindre » : bon premier résultat ;
   réponse en moins de 16 ms sur 62 appareils et 35 automatismes.
2. Thème : aucun éclair blanc au chargement en sombre ; le bouton Clair ou Sombre est sur chaque page, et le
   choix vaut pour toutes (essai `theme`).
3. iPhone et Android réels, en portrait : barre du bas jamais couverte, aucun zoom involontaire.
4. Tous les liens du § 2 répondent (contrôle automatique : code 200).
5. Adresse sécurisée, abonnement, alarme critique, page hors ligne : essais `https` et `telephone` du banc. Sur un
   iPhone et un Android réels : cadenas sans avertissement, essai reçu écran éteint.
