# Plan — tableaux de bord de la maison

Point d'entrée des documents qui décrivent les tableaux de bord de la maison Santuario : ce qu'on
construit, pourquoi, dans quel ordre, et où trouver chaque détail. Le dossier
[dashboards/](dashboards) contient tout ce qu'il faut pour les réaliser, un lot par conversation.

---

## 0. Message pour ouvrir la première conversation

Préalable : ces documents sont dans `main`. À coller tel quel (les lots suivants :
[06-lots.md](dashboards/06-lots.md) § 2) :

> Dépôt `C:\Daly-BMS-Rust`. Lis `docs/PLAN-dashboards-maison.md`, puis `docs/dashboards/06-lots.md` § 1 et
> le lot 0, et les sections que ce lot demande. Crée la copie de travail `C:\Daly-maison` (branche
> `feat/maison`). Fais le lot 0 en entier : code, tests, compilation, installation sur le Pi5, contrôles
> en service, documentation, commits et push de `feat/maison`. Ne commence pas le lot suivant.

---

## 1. Ce qu'on construit

Une seule application web, servie par le Pi5, qui réunit toute la maison : énergie solaire, batteries,
chauffage, eau chaude, lumières, prises, présences, musique, automatismes, alarmes, et bientôt les
caméras. Elle s'ouvre sur un téléphone, une tablette, un ordinateur ou un écran mural.

![Accueil](dashboards/maquette/captures/accueil-1440-clair.jpg)

Trois promesses :

1. **Trois secondes suffisent.** Le titre dit si tout va bien ; une phrase dit pourquoi. Le reste est là
   pour qui veut comprendre.
2. **On voit le passé, le présent et l'avenir d'un seul dessin.** Le ruban du jour montre ce que le soleil
   et la maison ont fait, où en est la batterie, et ce que la nuit réserve.
3. **Chaque geste a une preuve.** Une lampe s'affiche allumée quand elle a répondu, pas quand on a appuyé.
   Une valeur trop vieille se voit. Un « Pourquoi ? » explique chaque décision.

**Rien d'existant ne change.** Le nouveau service (`santuario-maison`, port 8100) lit les services
actuels et leur transmet les commandes. Les pages Batteries, Synoptique, Toshiba, Alertes, Automatismes
et Musique restent en place, telles quelles ; les nouveaux écrans y mènent pour configurer et
diagnostiquer. L'arrêter ne retire que ces écrans.

---

## 2. Ce que font les meilleurs, ce qu'on en fait ici

Référence : les tableaux de bord de Home Assistant, versions 2025.12 à 2026.12, et les cartes les plus
utilisées.

| Idée reprise | D'où | Ici |
|---|---|---|
| Favoris, pièces et résumés sur l'écran d'accueil ; sur téléphone, les résumés d'abord | [2026.1](https://www.home-assistant.io/blog/2026/01/07/release-20261/), [2026.2](https://www.home-assistant.io/blog/2026/02/04/release-20262/) (« Overview ») | une phrase avant tout ; la maison dessinée en coupe, étage par étage, avec la lumière, la chaleur et les présences |
| Une section d'alertes qui n'existe que si quelque chose demande l'attention | [2026.9](https://home-assistant.io/blog/2026/09/02/release-20269), tableau Sécurité | sur l'Accueil, limitée à trois lignes, avec « J’ai vu », « Plus tard » et « C’est habituel » |
| La tuile, brique unique, avec sa commande intégrée | [chapitre 2](https://www.home-assistant.io/blog/2024/07/26/dashboard-chapter-2/) : une action principale évidente par carte, rien de superflu | treize états, dont « demandée », « sans réponse », « trop vieille », « protégée », « manuelle jusqu’à… » |
| Des places fixes d'un écran à l'autre, pour la mémoire visuelle | [chapitre 1](https://home-assistant.io/blog/2024/03/04/dashboard-chapter-1) | ordre des blocs écrit et testé pour trois largeurs |
| Le flux animé entre soleil, batterie et maison | [cartes d'énergie](https://www.home-assistant.io/dashboards/energy/), [power-flow-card-plus](https://github.com/flixlix/power-flow-card-plus), [sunsynk-power-flow-card](https://github.com/slipx06/sunsynk-power-flow-card) | cinq usages nommés, les pertes, l'heure de batterie pleine tirée du plan (soleil et consommation prévus), et une disposition propre au téléphone |
| La barre de répartition proportionnelle | 2026.2 (« distribution card ») | par usage et par appareil, avec l'énergie du jour |
| La recherche par Ctrl+K | 2026.2 | l'appareil trouvé se commande sur place ; « tout éteindre », « sdb » et « clim » sont compris ; les pages existantes en font partie |
| Trier : ce qu'on commande, ce qu'on regarde, ce qu'on laisse de côté | [guide raspberry.tips](https://raspberry.tips/en/smart-home/home-assistant-dashboard-design) | la règle de chaque écran : une valeur affichée répond à une question |

**Ce qui est propre à cette maison**

- **Un avenir calculé** : le planificateur connaît les 48 h qui viennent. L'écran conseille l'heure du
  lave-linge, annonce la batterie pleine, montre le créneau d'eau chaude, et dit le lendemain si la
  prévision était juste.
- **Des décisions expliquées** : la chaîne « mesure, décision, commande, confirmation » existe déjà dans le
  socle ; ici elle se lit en quatre phrases.
- **Une honnêteté visible** : mesuré, calculé, prévu, périmé ou inconnu ne se ressemblent jamais.
- **Des réglages sûrs** : un réglage manuel dit jusqu'à quand il tient ; un réfrigérateur ne se coupe pas ;
  une règle prioritaire ne se met pas en pause d'ici.

---

## 3. Les écrans

| Écran | Question | Route | Document |
|---|---|---|---|
| Accueil | Tout va bien ? | `/` | [01](dashboards/ecrans/01-accueil.md) |
| Énergie (7 onglets) | D'où vient-elle, où va-t-elle, en aurai-je assez ? | `/energie` | [02](dashboards/ecrans/02-energie.md) |
| Pièces (23) | Comment va cette pièce ? | `/pieces` | [03](dashboards/ecrans/03-pieces.md) |
| Confort | Fait-il bon, et pourquoi chauffe-t-on ? | `/confort` | [04](dashboards/ecrans/04-confort.md) |
| Météo | Quel temps fait-il, et que prévoir ? | `/meteo` | [14](dashboards/ecrans/14-meteo.md) |
| Lumières | Qu'est-ce qui est allumé ? | `/lumieres` | [05](dashboards/ecrans/05-lumieres.md) |
| Appareils | Où est-il, marche-t-il, pourquoi a-t-il fait cela ? | `/appareils` | [06](dashboards/ecrans/06-appareils.md) |
| Sécurité | Est-il passé quelqu'un ? | `/securite` | [07](dashboards/ecrans/07-securite.md) |
| Musique | Qu'est-ce qui joue ? | `/musique` | [08](dashboards/ecrans/08-musique.md) |
| Automatismes | Que fait la maison toute seule ? | `/automatismes` | [09](dashboards/ecrans/09-automatismes.md) |
| Alarmes | Qu'est-ce qui ne va pas ? | `/alarmes` | [10](dashboards/ecrans/10-alarmes.md) |
| Système | L'informatique va-t-elle bien ? | `/systeme` | [11](dashboards/ecrans/11-systeme.md) |
| Kiosques (3) | L'essentiel, vu à trois mètres | `/kiosque/…` | [12](dashboards/ecrans/12-kiosque.md) |
| Plus, recherche, téléphone | | `/plus` | [13](dashboards/ecrans/13-plus-recherche-telephone.md) |
| Présence | Qui est dans la pièce, et où ? | `/presence` | [15](dashboards/ecrans/15-presence.md) |
| Maquette et plans | Où est cette pièce, quelles sont ses dimensions ? | `/pieces/maquette` | [16](dashboards/ecrans/16-maquette.md) |

**Navigation** : un rail à gauche sur grand écran, cinq entrées en bas sur téléphone (Accueil, Énergie,
Pièces, Sécurité, Plus). Tout appareil s'ouvre dans la même feuille, depuis n'importe quel écran.

---

## 4. Tous les appareils

Les 65 appareils du registre ont leur place ; la table complète est dans
[02-donnees.md](dashboards/02-donnees.md) § 4.

| Famille | Nombre | Écrans |
|---|---|---|
| Lampes Matter, dont une en couleur | 6 | Lumières, Pièces, Accueil |
| Prises Matter (deux protégées, une mesurée seulement) | 8 | Pièces, Énergie, Sécurité |
| Disjoncteurs mesurés, Shelly des micro-onduleurs | 9 | Énergie › Usages, Solaire |
| Présences | 10 | Sécurité, Pièces, Accueil |
| Capteurs de climat ; de porte et de mouvement | 3 ; 3 | Confort, Pièces ; Sécurité |
| Boutons et molettes | 4 | Pièces, Appareils |
| Climatiseurs, chauffe-eau | 3 ; 1 | Confort, Pièces, Accueil |
| Enceinte | 1 | Musique, Accueil |
| **BMS** (3 packs, 48 cellules) et SmartShunt | 4 | Énergie › Batteries, Accueil |
| **Victron** : chargeurs, MultiPlus, Inverter RS | 3 | Énergie › Maintenant, Solaire, Usages |
| Irradiance, compteurs, commutateur, règle DEYE, bilan, unité extérieure | 8 | Énergie, Confort |

**La visualisation d'énergie existante** a son onglet : Énergie › Synoptique l'affiche telle quelle sur
grand écran, et y mène ailleurs.

**Un nouvel appareil** ajouté au registre de home-rules apparaît seul dans Appareils et dans sa pièce,
avec la bonne tuile. Rien à programmer.

**À venir** : quatre caméras déjà en possession, un portier vidéo à choisir, la commande du garage après
un préalable de sécurité. Tout est décrit dans [05-cameras-portier.md](dashboards/05-cameras-portier.md).

---

## 5. Décisions

| Décision | Pourquoi |
|---|---|
| Un service à part, port 8100 | l'existant ne bouge pas ; il se retire en une commande |
| Rust pour le service, React pour l'interface | mêmes outils que home-rules et la musique |
| Un seul flux par page, venant du service | le navigateur ne parle ni au broker MQTT, ni aux autres ports |
| Calculs, phrases et seuils dans le service | un seul endroit, testé ; tous les écrans disent la même chose |
| Agrégats journaliers gardés par le service, dès le lot 0 | les mesures brutes ne remontent qu'à 7 jours |
| Confirmation par relecture de l'appareil | un écran qui affirme sans savoir ne sert à rien |
| Réglage manuel d'un climatiseur = suspension jusqu'au prochain créneau | sinon la règle l'annule ; aucune règle n'est jamais coupée en silence |
| Création d'automatismes et de règles d'alerte : pages existantes | une seule autorité par sujet |
| Pas de mot de passe, réseau local seulement | choix de l'utilisateur |
| Caméras sans enregistrement ni détection | choix de l'utilisateur ; le Pi5 a d'autres tâches |
| Police Inter, thèmes clair et sombre, Musique toujours sombre | choix de l'utilisateur |
| Compilation et essais avant toute installation, commandes coupées pendant le développement | la maison est habitée |

---

## 6. Lots

| Lot | Contenu | Demande |
|---|---|---|
| 0 | Service, flux direct, banc d'essai, agrégats journaliers, coquille | — |
| 1 | Accueil | — |
| 2 | Énergie | — |
| 3a | Commandes, Lumières | — |
| 3b | Pièces, Appareils, climatiseurs, enceinte | — |
| 4 | Confort, eau chaude, réglages | — |
| 5 | Sécurité, Alarmes, « Pourquoi ? » | — |
| 6 | Musique, Automatismes | — |
| 7 | Système | — |
| 8 | Kiosques, favoris, recherche | une tablette ou un vieux téléphone, facultatif |
| 9 | Caméras | accord pour leur mise à jour, emplacements |
| 10 | HTTPS local, application installée, notifications | accord, certificat sur chaque appareil |
| 11 | Portier vidéo | achat, accord pour la gâche |
| 12 | Mois et année | deux mois d'agrégats |

Étapes, fichiers, tests et critères de fin de chaque lot : [06-lots.md](dashboards/06-lots.md).

---

## 7. État

| Élément | État |
|---|---|
| Documents, maquette, références de code | prêts |
| Lot 0 : service, contrat, banc | **en service** sur le Pi5, port 8100 |
| Lot 1 : Accueil | **en service** (`a3fde30`) ; vérifié au banc (calme, nuit, alarme, dégradé ; 360 à 1 920 px ; 81,6 Ko sur 120 ; alarme à l’écran en 3,9 s) et sur la maison réelle, valeurs égales à `reference_calculs.py` ; validé par l’utilisateur |
| Lot 2 : Énergie | **en service** (`3166d20`) : sept onglets en lecture seule ; vérifié au banc (360 à 1 920 px, flux de nuit, bridé et sans mesure, première heure du jour, CSV) et sur la maison réelle, valeurs égales à `reference_calculs.py` ; Accueil à 84,8 Ko sur 120, graphiques chargés à part (170 Ko) ; validé par l’utilisateur |
| Lot 3a : commandes suivies, Lumières, feuilles d’une lampe et d’une prise, clair ou sombre sur chaque page | **en service** (`80cf313`) ; vérifié au banc (geste → tuile 30 ms, geste → confirmé 0,6 s, appareil muet, refus, deux écrans) ; Accueil à 90,7 Ko sur 120 |
| Lot 3b : Pièces, Appareils, feuilles des climatiseurs, de l’enceinte et des capteurs | **en service** (`477ad73`) ; vérifié au banc (16 essais : 62 feuilles ouvertes, règle suspendue avant le réglage, trois pas réunis en une commande) et sur la maison réelle, clair et sombre ; Accueil à 95,1 Ko sur 120 |
| Lot 4 : Confort (climatiseurs, eau chaude, budget, pièces mesurées, réglages des programmes, conseil « aérer ») | **en service** (`4a2eac6`) ; vérifié au banc (18 essais : réglage changé et relu en 0,5 s, réglage incohérent refusé avant l’envoi, été, unité injoignable) et sur la maison réelle, clair et sombre ; Accueil à 96,3 Ko sur 120 |
| Commandes vers les appareils | **en service** ; essais réels, chacun remis à l’état d’origine : lampe de la chambre 1 (40 % confirmé en 2,4 s, extinction en 0,9 s), Shorai-33 (règle suspendue avant le réglage, consigne confirmée en 1,8 s, automatique repris en 7,2 s), un réglage du chauffe-eau renvoyé à sa valeur (0,1 s) |
| Lot 5 : Sécurité, Alarmes, journal de la maison, « Pourquoi ? » | **en service** (`de6961f`) ; vérifié au banc (21 essais : cycle d’alarme complet, passages égaux à un calcul indépendant, les quatre origines d’une lampe, 40 alarmes) et sur la maison réelle, clair et sombre ; Accueil à 99,1 Ko sur 120 |
| Lot 6 : Musique, Automatismes | **en service** (`b4c1e7d`) ; vérifié au banc (23 essais : aucun son sans un geste, aucun prioritaire pausable, démarrage refusé si la configuration en nomme un, pause faite ailleurs visible sans recharger) et sur la maison réelle : veilleuse mise en pause puis remise en 0,3 s, aucun son ; Accueil à 100,3 Ko sur 120. L’écran Musique a les commandes de la carte de lecture de la bibliothèque (`ea14329`) : favori, liste, paroles, file d’attente, position, aléatoire, répétition, couper le son, badge de la source, pochettes voisines, suppression avec corbeille de 30 jours |
| Lot 7 : Système | **en service** (`69eb2e5`), en lecture seule, sauf les sauvegardes du Pi5 (`ea14329`, 37 essais) : trois sauvegardes sur le NVMe, « Sauvegarder », nombre de copies gardées ; vérifié au banc (25 essais : un service coupé se voit en 48 s, un service relayé en 12 s) et sur la maison réelle : deux relais Bluetooth muets signalés, aucun identifiant matériel ; Accueil à 100,6 Ko sur 120 |
| Lot 8 : écrans muraux, favoris, recherche | **en service** (`0f5c586`) ; vérifié au banc (29 essais : cinq tailles d’écran sans débordement, luminance de nuit 0,24 %, retour à l’écran mural après une minute sans toucher, mémoire stable) et sur la maison réelle ; une lettre de recherche en 5 ms ; Accueil à 105,1 Ko sur 120 |
| Lot 12 : mois, année et 12 mois | **en service** (`6009cc8`) ; somme des mois égale à celle des jours, au banc (34 essais) et sur la maison réelle ; vues « Année » et « 12 mois » glissante, origine de la consommation (soleil, batterie, réseau). L’historique commence le 17 décembre 2025 : 365 jours repris de l’ancien historique et de Victron VRM (`dashboards/02-donnees.md` § 7 bis). La comparaison à l’année précédente se remplit à partir de janvier 2027 |
| Lot 9 : caméras | **en service** (`ca573da`), avec go2rtc et les quatre XIAO, en essai : elles se montrent dans Sécurité seulement. Orientation de l’image par pas de 45°, pour tous les écrans. Vérifié au banc (32 essais, quatre caméras dessinées) et avec la vraie caméra : direct en 1 s, trois écrans pour une seule connexion, orientation vue sur les autres écrans en 27 ms, connexion fermée quand personne ne regarde. Aucun enregistrement (choix de l’utilisateur). Mêmes réglages et adresse fixe pour les quatre ; deux directs à la fois au plus. **Attend le choix de l’utilisateur** : garder ces caméras ou en prendre d’un autre type |
| Lot 10 : adresse sécurisée, application, notifications | **en service** (`683fa4a`), `https://<adresse du Pi5>:8443` ; vérifié au banc (32 essais : message déchiffré et signature contrôlée par une autre bibliothèque, alarme critique reçue en 3,1 s et une seule fois, page hors ligne revenue seule) et depuis la production : notification d’essai reçue dans un vrai Chrome en 0,9 s. essayé sur un téléphone de la maison et validé par l’utilisateur le 29/12/2026 |
| Lot 11 : portier UniFi G6 Pro Entry et Door Hub Mini | **préparé** (`dashboards/05-cameras-portier.md` § 7 et 8, quatre étapes au `06-lots.md` § 16) ; appareils attendus à la mi-janvier 2027. À prévoir avant : alimentation PoE++, contact de porte, applications Protect et Access ; accord écrit à donner pour l’ouverture |
| Lot 13 : Météo (OpenWeatherMap) | **en service** (`b572987`) ; vérifié au banc (clé absente, posée, refusée, formule gratuite) ; sur la maison réelle, formule complète (48 h, 8 jours, alertes) ; clé et position sur le Pi5 seulement |
| Lot 14 : radars de présence HLK-LD6001A et HLK-LD6001B | **en service** (`85fb577`) avec le relais `santuario-radars` et deux radars, aucun micrologiciel changé ; vérifié au banc (35 essais, fausses cartes des deux modèles) et sur les vrais radars : modèle reconnu seul à partir de l’adresse IP, en direct 1 s après l’ajout, un réglage écrit puis remis sur le 6001B. Un silence du radar donne une présence inconnue, jamais une absence. **À régler par l’utilisateur** : les dimensions de la pièce et la hauteur de chaque radar (Présence → Réglages) |
| Lot 15 : maquette 3D et plans des étages | **en service** (`ce810c2`), deux onglets de l’écran Pièces : la maison entière, étages écartés ou un seul niveau, avec la température, les lampes et la présence de chaque pièce ; plans cotés et PDF. Les fichiers de la maison sont sur le Pi5 seulement, dans `/usr/local/share/santuario-maison/plans`, jamais dans ce dépôt. Vérifié au banc (39 essais, maison inventée) et sur la maison réelle : maquette affichée en 1,6 s, 17 pages sans erreur ; Accueil à 113,2 Ko sur 120. **À venir** : les jardins, que l’utilisateur placera plus tard |
| Départs du tableau | **en service** (`c3c83cb`) : dix disjoncteurs Tongou (chauffe-eau et climatiseurs compris, avec ce que leur coupure arrête) et les deux voies du Shelly des DEYE se commandent depuis leur feuille. Couper demande toujours une confirmation ; l’arrêt d’une voie DEYE est tenu par `energy-manager`, dont la coupure de sécurité reste prioritaire (`dashboards/ecrans/06-appareils.md` § 3) |
| Habillage commun avec les pages de `:8080` et `:8092` | **en service** (`6b495d5`) : même menu, même police, mêmes couleurs, même thème clair ou sombre, sur PC et téléphone ; adresses, boutons et demandes inchangés, synoptique et télécommande Toshiba conservés (`PLAN-socle-supervision.md`, phase 7) |
| Pages en double retirées | **en service** (`4d910de`) : batteries, compteurs, prises et alarmes en cours n'ont plus qu'un écran, celui de l'application, complété de ce que seules les anciennes pages savaient faire (seize tensions en chiffres, mesures électriques d'un départ, mode du chauffe-eau, maintenance et acquittement groupé). Leurs anciennes adresses y mènent (`app-daly-bms-server.md` § 8.1) |
| Accès hors de la maison (Tailscale) | **en service** le 29/12/2026, port 8443 seulement (`dashboards/01-architecture.md` § 19) ; essayé sur l’iPhone de l’utilisateur, Wi-Fi coupé : Accueil affiché, lampe éteinte puis rallumée, confirmée en 1,1 s |

Page : `http://192.168.1.141:8100/`. Retrait : `sudo systemctl disable --now santuario-maison`.
Retour à la version précédente : `sudo install -m 755 /usr/local/bin/santuario-maison.bak-20270101-maquette /usr/local/bin/santuario-maison && sudo systemctl restart santuario-maison` ; même forme pour les autres services, avec leur dernière sauvegarde (`ls /usr/local/bin/*.bak-*`) ; `santuario-musique` : suffixe `habillage`. Interfaces : `sudo rsync -a --delete /usr/local/share/santuario-maison/ui.bak-20270101-maquette/ /usr/local/share/santuario-maison/ui/` (interface de `home-rules` : suffixe `habillage`). Couper seulement la météo : `[meteo] source = ""` puis redémarrer.
Radars : arrêter la lecture par `sudo systemctl disable --now santuario-radars` ; l’écran Présence dit alors que le relais ne répond pas. Ne plus en parler du tout : `radars = ""` sous `[amont]` dans `/etc/santuario-maison/config.toml`, puis redémarrer `santuario-maison`. Rien n’est à défaire sur les cartes.
Retirer seulement la maquette : `[plans] dossier = ""` dans la même configuration, puis redémarrer ; l’écran Pièces n’a alors plus d’onglet.
Retirer seulement une caméra : effacer son bloc `[[camera]]` de `/etc/santuario-maison/config.toml`, puis redémarrer `santuario-maison`.
Adresse sécurisée seule : `[https] ecoute = ""` puis redémarrer. Certificat à refaire avant le **8 mars 2029** (`dashboards/01-architecture.md` § 16).
Branche `feat/maison`. Commandes vers les appareils : `[commandes] actives = true` dans
`/etc/santuario-maison/config.toml` ; `false` puis `sudo systemctl restart santuario-maison` les coupe.

---

## 8. Documents, dans l'ordre de lecture

| Document | Contenu |
|---|---|
| [01-architecture.md](dashboards/01-architecture.md) | service, flux, commandes, historique, sécurité, installation |
| [02-donnees.md](dashboards/02-donnees.md) | origine, calcul et libellé de chaque valeur ; les 65 appareils |
| [03-systeme-visuel.md](dashboards/03-systeme-visuel.md) | couleurs, typographie, grille, états, mots |
| [04-composants.md](dashboards/04-composants.md) | tuiles, commandes, dessins, graphiques |
| [ecrans/](dashboards/ecrans) | un document par écran |
| [05-cameras-portier.md](dashboards/05-cameras-portier.md) | caméras, garage, portier |
| [06-lots.md](dashboards/06-lots.md) | quoi faire, dans quel ordre, quand c'est fini |
| [07-recette.md](dashboards/07-recette.md) | banc d'essai, captures, contrôles |
| [maquette/maquette.html](dashboards/maquette/maquette.html) | à ouvrir dans un navigateur ; menu en bas pour changer d'écran, de thème et de cas |
| [reference/](dashboards/reference) | code éprouvé, à copier |
| [outils/](dashboards/outils) | contrôle des sources, calculs de référence, captures |

---

## 9. Ce qui demanderait de changer l'existant

Rien de cette liste n'est nécessaire, et rien n'est prévu dans les lots, sauf la première ligne. Chaque
point est une décision séparée.

| Changement | Où | Ce qu'il apporterait |
|---|---|---|
| Ajouter `santuario-maison` au script d'installation commun (lot 0) | `scripts/installer-binaire-pi5.sh` | installation et retour arrière identiques aux autres services ; ajout seul, correctif prêt |
| « Chauffer l'eau maintenant », avec une heure de fin | energy-manager | un forçage visible, qui s'arrête seul |
| Garage et gâche | pont Remootio | commande sûre ([05-cameras-portier.md](dashboards/05-cameras-portier.md) § 6) |
| Refuser l'arrêt des prises protégées dans la passerelle elle-même | passerelle Matter | la protection ne dépend plus de l'écran utilisé |
| Enregistrer l'origine des changements des lampes et prises Matter | collecteur d'événements | un « Pourquoi ? » complet pour elles aussi |
| Un mot de passe, si la maison s'ouvre un jour à d'autres réseaux | tous les services | à décider avant toute ouverture |

---

## 10. Choix qui reviendront à l'utilisateur

| Quand | Choix | Sans réponse |
|---|---|---|
| Lot 8 | écrans muraux : quel appareil, quelle pièce | les trois profils existent, sans écran dédié |
| Lot 9 | emplacement et nom des quatre caméras | « Caméra 1 » à « Caméra 4 » |
| Lot 10 | HTTPS local et notifications | Telegram continue seul |
| Lot 11 | injecteur ou switch PoE++, contact de porte, applications Protect et Access | `dashboards/05-cameras-portier.md` § 7 |
