# Plan — page « Paramétrages BMS » (reproduction de BMSTool sur le bus CAN)

Demande de l'utilisateur (02/12/2026) : mettre en place tout ce que montre
`C:\Victron-captures\BMS\BMSTool-screenCopy.pdf`, en se rapprochant au maximum de la
présentation de BMSTool ; la page Réglages devient **« Paramétrages BMS »**, avec **un onglet
par BMS** (BMS-360, BMS-320, BMS-620).

Référence protocole : `docs/protocole-can-dl-wnt.md`. Suivi général :
`docs/TRANSITION-gestion-bms-can.md`.

## 1. Ce que montre le document (5 écrans BMSTool)

| Écran BMSTool | Contenu | Source sur le bus CAN |
|---|---|---|
| Data Monitoring | tension, courant, SOC, SOH, MOS, puissance, vie ; ventilateur, chauffage, limitation, détection chargeur/charge, précharge ; DI1–7, DO1–7 ; tensions des cellules ; températures ; liste des alarmes ; max/min/écarts ; cycles ; capacité restante ; clé ; versions | trames temps réel `0x04 MM` (déjà décodées, niveau 1) + versions `0x162F`, `0x1631`, `0x1647` |
| Active Balancing | état, courant, position ; marche/arrêt ; courant d'équilibrage, tension d'ouverture, tension de pente, écart d'ouverture, mise en veille, surtension cellule, sous-tension cellule, température haute, température basse | `0x0A` + paramètres `0x1612/13`, `0x1616/17`, `0x168F/16BF`, `0x1690/16C0`, `0x16A0/16D0`, `0x1680/16B0`, `0x1682/16B2`, `0x1687/16B7`, `0x1689/16B9`, `0x1645` |
| Parameter RW | 15 groupes de seuils (niveaux 1–3, délais, retours), équilibrage passif, calibration SOC, horloge, « Restore default » | lecture `0x16B0–0x16C0`, écriture `0x1680–0x1690` (= lecture − 0x30), `0x171C/171D`, `0x161A/161B` |
| Manufacturing | numéro de carte, capacités, cumuls, courant de repos, limitation, SOC, chauffage, autoconsommation, ventilateur, coefficient SOH, affichage, date de fabrication, SN ; cellules, sondes, veille, précharge, court-circuit accéléré, mesure du courant, buzzer, type de batterie, logique de clé, onduleur, port, résistances CAN/RS485, modules, protocoles, apprentissage de capacité | `0x1600–0x165D`, `0x1700–0x171B`, `0x1662/1663` |
| Engineering | données de mise au point (courant, offset, facteur, AFE, PWM, limitation, températures) ; commandes : calibration du courant, mode ingénieur, reset, veille, MOS charge/décharge, équilibrage, limitation, chauffage/ventilateur forcés, court-circuit, résistance de mesure, Bluetooth | `0x0D`, `0x0F` + commandes `0x162A`, `0x162C`, `0x163A–0x163E`, `0x1649`, `0x1651–0x1653`, `0x165E`, `0x1704`, `0x170A`, `0x1691`, `0x1614` |

Non disponibles sur le bus CAN (BMSTool ne les règle qu'en Modbus/Bluetooth) : durée avant
extinction de l'écran, durée avant arrêt, buzzer, luminosité, langue, mode de rétroéclairage.
Ils seront affichés « non disponible sur le bus CAN ».

## 2. Garde-fous (inchangés, `TRANSITION` §8.2–8.3)

- Écritures manuelles uniquement, un pack et un paramètre par action, mot de passe et
  confirmation, vérification par relecture sur le bus CAN, journalisation.
- `[bms_can] write_enabled` : les boutons « Set » ne fonctionnent que s'il vaut `true`.
- **Jamais exposés en écriture** (affichés en lecture seule, cadenas) : numéro de carte,
  nombre de cellules et de sondes, type de batterie, calibration du courant, résistance de
  mesure, paramètres de court-circuit, Bluetooth, mise à jour du firmware, « Restore default ».
  Toute levée de cette liste demande une décision explicite de l'utilisateur.
- « Set All » de BMSTool : remplacé par l'écriture des seuls champs modifiés, après une
  confirmation qui les liste.

## 3. Étapes

| # | Étape | Statut |
|---|---|---|
| 1 | Relevé complet, dans BMSTool décompilé, des identifiants de lecture et d'écriture, formats, plages et listes de choix de chaque champ ; mise à jour de `protocole-can-dl-wnt.md` | fait (`28b9cbc`) |
| 2 | Catalogue déclaratif côté serveur (`bms_can_catalog.rs`) : groupes par écran, lecture, écriture, plage, classe de sécurité | fait (`b4c5be8`) |
| 3 | API : lecture d'un écran entier (« Read All »), écriture d'un champ, commandes Engineering | fait (`b4c5be8`) |
| 4 | Page « Paramétrages BMS » : 3 onglets, menu latéral des 5 écrans, colonnes « valeur actuelle / unité / saisie / Écrire », boutons Tout lire, Écrire les modifications, Enregistrer le fichier, Charger un fichier | fait (`ff4527b`) |
| 5 | Tests (trames réelles), clippy, déploiement avec `write_enabled = false` | fait (`89561e2`, 49 tests) |
| 6 | Validation des lectures sur les 3 packs | fait le 02/12/2026 : 5 écrans × 3 packs, écran Paramètres lu en 2,9 s, 0 sans réponse ; `0x1663` et `0x165F` sans réponse des cartes → passés en commandes |
| 6 bis | Validation des écritures par réécriture de la valeur actuelle (sans changement), avec l'accord de l'utilisateur | **arrêtée** : la première réécriture (seuil `0x1680`, pack 2) a bloqué la carte 2 en boucle pendant 37 min (`TRANSITION` §8.4). Écritures désactivées ; prochaine étape : observer une écriture faite depuis l'écran tactile (photo des réglages modifiables attendue de l'utilisateur) |
| 7 | Mise à jour de la documentation de référence | fait |
