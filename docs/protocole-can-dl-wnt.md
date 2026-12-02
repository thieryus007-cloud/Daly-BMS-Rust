# Protocole CAN des cartes parallèles Daly DL-WNT

Référence d'implémentation pour `crates/daly-bms-server/src/bms_can.rs` (niveaux 1, 2 et 3 du
plan `docs/TRANSITION-gestion-bms-can.md`). Description rédigée par nous à partir de captures du
bus et de l'analyse de BMSTool V1.14.61.2. Ce document ne contient aucun extrait du code de Daly.

**Statut des champs** :

- **V** = vérifié sur capture (bus de l'installation, BMS R24TS firmware `70_251124_01T4`,
  cartes `03_WNTK`) ;
- **B** = issu de BMSTool, non vérifié sur capture ;
- **?** = inconnu ou à confirmer.

Toutes les valeurs multi-octets sont en big-endian. « °C + 40 » signifie que l'octet vaut la
température plus 40 (0 = −40 °C).

---

## 1. Couche physique et identifiants

- 500 kbit/s, trames étendues (29 bits), DLC 8 (V). Environ 100 trames par seconde (V).
- Identifiant = `TT MM DD SS` : type, message, destination, source (V).
- `0x80` est l'adresse de l'hôte (le « maître ») : les packs lui envoient leurs trames, et
  BMSTool l'utilise comme adresse source pour toutes ses requêtes (B). Les requêtes vues sur le
  bus partent aussi de `0x80` (V).
- **Les cartes ne répondent qu'aux requêtes de source `0x80`** (V, essai du 02/12/2026 à
  11 h 23 : une lecture `0x1601` de source `0x81` vers le pack 2 est restée sans réponse ; la
  même de source `0x80` a reçu sa réponse en 4 ms). Le Pi5 émet donc avec la source `0x80`.
- La carte du pack 1 répond elle aussi sur le bus (V, même essai : réponse en 7 ms), alors que
  l'écran ne lui adresse jamais de requête visible.
- L'adresse d'un pack est le numéro DIP de sa carte (1 à 16) (V).
- Le pack 1 interrompt ses trames temps réel environ 6,3 s puis 2 s toutes les 68 s (V) ; le
  seuil de péremption de 10 s de `daly-bms-server` couvre ce silence.

| Type `TT` | Rôle | Sens |
|---|---|---|
| `0x04` | Données temps réel, envoyées en continu | pack → `0x80` |
| `0x16` | Paramètres, BMS « Power-Battery » (celui de l'installation) | requête `0x80` → pack, réponse pack → `0x80` |
| `0x17` | Paramètres complémentaires (modules, calibration SOC) | idem |
| `0x18` | Paramètres, BMS « Energy-Storage » : même numérotation que `0x16` | non utilisé ici |
| `0x00` | Mise à jour du firmware | **jamais émis par le Pi5** |

---

## 2. Trames temps réel `0x04 MM 80 PP`

Envoyées en continu par chaque pack `PP`. Le pack 1 complète les octets inutilisés par `00`, les
packs 2 et 3 par `ff` (V) : un octet `ff` de remplissage n'est donc pas une valeur.

| MM | Octets | Contenu | Échelle | Statut |
|---|---|---|---|---|
| 0x00 | 0 | Numéro de trame (1 à 6) | — | V |
| | 1–2, 3–4, 5–6 | Tensions de 3 cellules (cellules `3×(n−1)+1` à `3×n`) | mV | V |
| 0x01 | 0 | Numéro de trame | — | V |
| | 1–7 | Températures de 7 sondes | °C + 40 | V |
| 0x02 | 0–1 | Tension du pack | × 0,1 V | V |
| | 2–3 | Courant (positif en charge) | (u16 − 30000) × 0,1 A | V |
| | 4–5 | SOC | × 0,1 % | V |
| | 6 | Compteur de vie | — | B |
| | 7 | — | — | ? |
| 0x03 | 0–1 | Puissance (valeur absolue) | W | V (1065 / 693 / 1298 W pour V×I = 1068 / 710 / 1301 W) |
| | 2–3 | Énergie totale | ? | B (`ffff` sur les packs 2 et 3) |
| | 4 | Température MOS | °C + 40 | B |
| | 5 | Température de la carte | °C + 40 | B (`ff` = absente) |
| | 6 | Température du chauffage | °C + 40 | B |
| | 7 | Courant du chauffage | ? | B |
| 0x04 | 0–1, 2 | Tension cellule max, n° | mV | V |
| | 3–4, 5 | Tension cellule min, n° | mV | V |
| | 6–7 | Écart max − min | mV | B |
| 0x05 | 0, 1 | Température max, n° de sonde | °C + 40 | V |
| | 2, 3 | Température min, n° de sonde | °C + 40 | V |
| | 4 | Écart de température | °C | V (pack 2 : 3 = 8 − 5) |
| | 5 | Température de la sonde de limitation | °C + 40 | B |
| 0x06 | 0 | MOS de charge (1 = fermé) | — | V |
| | 1 | MOS de décharge | — | V |
| | 2 | MOS de précharge | — | B |
| | 3 | MOS de chauffage | — | B |
| | 4 | MOS du ventilateur | — | B |
| 0x07 | 0 | État batterie : 1 = charge, 2 = décharge (0 = repos supposé) | — | V pour 1 et 2 |
| | 1 | Chargeur détecté | — | B |
| | 2 | Charge détectée | — | B |
| | 3 | État des sorties | — | B |
| | 4 | État des entrées | — | B |
| | 5 | État de la clé | — | B |
| 0x08 | 0 | Nombre de cellules | — | V |
| | 1 | Nombre de sondes | — | V |
| | 2–5 | Capacité restante | mAh (u32) | V |
| | 6–7 | Cycles | — | V |
| 0x09 | — | Non traité par BMSTool. Pack 2 : `00 04 00 …`, pack 3 : zéros | — | ? |
| 0x0A | 0 | État de l'équilibrage actif (module) | — | B (reste à 0 pendant l'équilibrage passif) |
| | 1 | Type d'équilibrage | — | B |
| | 2–3 | Courant d'équilibrage actif | u16 − 30000 (mA supposés) | B (reste à 0 pendant l'équilibrage passif) |
| | 4, 5, 6, 7 | Cellules en équilibrage : 1–8, 9–16, 17–24, 25–32 (bit 0 = première cellule du groupe) | masque | V (02/12/2026 : bit 5 de l'octet 5 = cellule 14, la plus haute du pack 3) |
| 0x0B | 0–1 | Temps de charge restant | ? | B (`ffff` = indisponible) |
| | 2 | Source de réveil | — | B |
| 0x0C | 0–5 | Horloge : année − 2000, mois, jour, heure, minute, seconde | — | B (BMSTool corrige un mois 13 en 31/12 de l'année précédente) |
| 0x0D | 0 | État de la limitation de courant | — | B |
| | 1–2 | Courant de limitation | (u16 − 30000) × 0,1 A | B |
| | 3–4 | SOH | × 0,1 % | V (1000 = 100 %) |
| | 5–6 | Rapport cyclique PWM | × 0,1 % | B |
| | 7 | — | — | ? |
| 0x0E | 0 | Numéro de trame (1 ou 2) | — | V |
| | 1–7 | 7 octets d'alarme (trame 1 : octets 0–6, trame 2 : octets 7–13) | voir §3 | B, voir §3 |
| 0x0F | 0–7 | Données de calibration du capteur de courant | — | B, sans utilité ici |

Trame diffusée `0x0400FF80` (`02/03 29 00 20 9c 16 01 20`) : non traitée par BMSTool (?).

---

## 3. Alarmes (trame `0x0E`, 14 octets)

### 3.1 Structure

- **Octets 0 à 8** : chacun porte deux alarmes à niveau et deux alarmes tout-ou-rien.
  - bits 0–2 : niveau (0 = aucune, 1 à 7) de l'alarme à niveau `2 × n` ;
  - bits 3–5 : niveau de l'alarme à niveau `2 × n + 1` ;
  - bit 6 : alarme tout-ou-rien `2 × n` ;
  - bit 7 : alarme tout-ou-rien `2 × n + 1`.
- **Octets 9 à 13** : 40 alarmes tout-ou-rien, bit `k` de l'octet `j` = alarme
  `18 + 8 × (j − 9) + k`.

Vérification du 02/12/2026 à 10 h 30 (V) : octet 2 = `01` (« température de charge basse,
niveau 1 ») sur les packs 1 et 2, `00` sur le pack 3, les trois packs à 5 °C minimum. Les seuils
lus par l'écran (`0x16B8`, §4.3) expliquent exactement cet état : niveau 1 à 10 °C et niveau 2 à
0 °C pour les packs 1 et 2, niveau 1 à −10 °C pour le pack 3.

### 3.2 Alarmes à niveau (B)

| N° | Octet, bits | Alarme |
|---|---|---|
| 0 | 0, 0–2 | Tension cellule haute |
| 1 | 0, 3–5 | Tension cellule basse |
| 2 | 1, 0–2 | Écart de tension entre cellules |
| 3 | 1, 3–5 | Température de charge haute |
| 4 | 2, 0–2 | Température de charge basse |
| 5 | 2, 3–5 | Température de décharge haute |
| 6 | 3, 0–2 | Température de décharge basse |
| 7 | 3, 3–5 | Écart de température |
| 8 | 4, 0–2 | Tension du pack haute |
| 9 | 4, 3–5 | Tension du pack basse |
| 10 | 5, 0–2 | Courant de charge élevé |
| 11 | 5, 3–5 | Courant de décharge élevé |
| 12 | 6, 0–2 | SOC bas |
| 13 | 6, 3–5 | SOH bas |
| 14 | 7, 0–2 | Température MOS haute |
| 15 | 7, 3–5 | Emballement thermique |
| 16 | 8, 0–2 | Température ambiante |
| 17 | 8, 3–5 | Erreur 2 (sens non précisé par BMSTool) |

### 3.3 Alarmes tout-ou-rien (B)

| N° | Octet, bit | Alarme |
|---|---|---|
| 0 | 0, 6 | Chargeur intelligent connecté |
| 1 | 0, 7 | Chargeur intelligent déconnecté |
| 2 | 1, 6 | Décharge intelligente connectée |
| 3 | 1, 7 | Décharge intelligente déconnectée |
| 4 | 2, 6 | Température MOS de charge haute |
| 5 | 2, 7 | Défaut de mesure de température MOS de charge |
| 6 | 3, 6 | Température MOS de décharge haute |
| 7 | 3, 7 | Défaut de mesure de température MOS de décharge |
| 8 | 4, 6 | Protection court-circuit |
| 9 | 4, 7 | Indicateur de mise à jour |
| 10 | 5, 6 | Charge interdite (tension basse) |
| 11 | 5, 7 | Décharge interdite (tension haute) |
| 12 | 6, 6 | Communication parallèle interne correcte |
| 13 | 6, 7 | Communication parallèle interne en défaut |
| 14 | 7, 6 | Erreur de communication Bluetooth |
| 15 | 7, 7 | Programme incohérent entre BMS |
| 16 | 8, 6 | Défaut de communication du module d'équilibrage |
| 17 | 8, 7 | Conditions d'équilibrage non remplies |
| 18–23 | 9, 0–5 | Sans libellé |
| 24 | 9, 6 | Batterie pleine |
| 25 | 9, 7 | Défaut de température ambiante |
| 26 | 10, 0 | Chargeur branché à l'envers |
| 27 | 10, 1 | Charge branchée à l'envers |
| 28 | 10, 2 | MOS de décharge forcé fermé |
| 29 | 10, 3 | Mesure de la sonde de limitation anormale |
| 30–31 | 10, 4–5 | Sans libellé |
| 32 | 10, 6 | B− déconnecté |
| 33 | 10, 7 | Défaut du mode d'équilibrage |
| 34 | 11, 0 | Défaut du circuit AFE |
| 35 | 11, 1 | Défaut de communication AFE |
| 36 | 11, 2 | Défaut de conversion AFE |
| 37 | 11, 3 | Défaut de mesure de tension |
| 38 | 11, 4 | Fil de mesure de tension coupé |
| 39 | 11, 5 | Défaut de mesure de la tension totale |
| 40 | 11, 6 | Défaut de mesure du courant |
| 41 | 11, 7 | Défaut de mesure de température |
| 42 | 12, 0 | Fil de sonde de température coupé |
| 43 | 12, 1 | Défaut EEPROM |
| 44 | 12, 2 | Défaut FLASH |
| 45 | 12, 3 | Défaut d'horloge |
| 46 | 12, 4 | MOS de charge claqué |
| 47 | 12, 5 | MOS de décharge claqué |
| 48 | 12, 6 | Défaut du MOS de précharge, ou « charge complète » (BMSTool affecte deux libellés à ce bit) |
| 49 | 12, 7 | Échec de la précharge |
| 50 | 13, 0 | MOS de charge ouvert par commande |
| 51 | 13, 1 | MOS de décharge ouvert par commande |
| 52 | 13, 2 | MOS de charge ouvert par la clé |
| 53 | 13, 3 | MOS de décharge ouvert par la clé |
| 54 | 13, 4 | Ventilateur en marche |
| 55 | 13, 5 | Chauffage en marche |
| 56 | 13, 6 | Module de limitation de courant actif |
| 57 | 13, 7 | Défaut du chauffage |

Les n° 0–3, 9, 12, 17, 24 et 50–56 sont des états, pas des défauts : à ne pas remonter comme
alarmes vers Victron.

---

## 4. Paramètres (types `0x16` et `0x17`)

### 4.1 Échange

- **Lecture** : requête `0x16 RR PP 80`, 8 octets à zéro ; réponse `0x16 RR 80 PP` (V).
  Délai de réponse observé : environ 3 ms (V). L'écran espace ses requêtes de 15 à 20 ms (V).
- **Écriture** : de `0x01` à `0x2D`, l'écriture d'un paramètre lu en `RR` (impair) se fait en
  `0x16 (RR−1) PP 80`, avec la valeur dans les données ; la réponse revient sur le même numéro
  pair, octet 0 = 1 si accepté, 0 si refusé (B).
- **Attention, la règle « impair = lecture, pair = écriture » ne vaut que de `0x01` à `0x2D`.**
  Au-delà, l'écran lit aussi des numéros pairs avec 8 octets à zéro : `0x1630`, `0x1640`,
  `0x1642`, `0x1644`, `0x1646`, `0x1654` (V), et BMSTool lit `0x1700`. Un identifiant
  d'écriture ne doit jamais être déduit d'un identifiant de lecture hors de la plage vérifiée.
- Les paramètres `0x17` suivent le même schéma (B pour la numérotation, V pour `0x171D`).

### 4.2 Paramètres simples `0x16 RR`

| RR (lecture) | Contenu | Format | Statut |
|---|---|---|---|
| 0x01 | Numéro de carte (« board number ») | u8 | V (1) |
| 0x03 | Nombre de BMU, puis nombre de cellules par BMU | u8 × 4 | B (observé `00 10` : lu jusqu'ici comme « 16 cellules ») |
| 0x05 | Nombre de BMU, puis nombre de sondes par BMU | u8 × 4 | B (observé `00 02`) |
| 0x07 | Capacité nominale | mAh, u32 | V |
| 0x09 | Capacité réelle | mAh, u32 | V |
| 0x0B | Cumul de charge | mAh, u32 | V (pack 2 : 16 504 Ah, cohérent avec 51 cycles × 320 Ah) |
| 0x0D | Cumul de décharge | mAh, u32 | V (pack 2 : 17 010 Ah) |
| 0x0F | Chauffage : température de mise en marche | °C + 40 | V |
| 0x11 | Chauffage : température d'arrêt | °C + 40 | V |
| 0x13 | Courant d'équilibrage réglé | u16 × 0,1 A | V (pack 2 : 1,0 A) |
| 0x15 | Résistance de mesure du courant | u16 / 1000 | B |
| 0x17 | Délai de mise en veille | u16 × 10 | B |
| 0x19 | Seuil de courant de repos | u8 × 0,1 A | B |
| 0x1B | Horloge : année − 2000, mois, jour, heure, minute, seconde | u8 × 6 | V |
| 0x1D | Type de batterie (index) | u8 | B |
| 0x21 | Logique de la clé | u8 | B |
| 0x23, 0x25 | Protocole onduleur (index, type) | u8 | B |
| 0x27 | Dégradation de capacité | u8 × 0,1 | B |
| 0x29 | Courant de limitation | u8 × 0,1 A | B |
| 0x2B | Commande du MOS de charge | u8 | B |
| 0x2D | Commande du MOS de décharge | u8 | B |
| 0x2F, 0x31 | Versions matérielle et plateforme | texte | B |
| 0x33, 0x35 | Numéro de série, code batterie | texte sur plusieurs trames | B |
| 0x47 | Version du module d'équilibrage | texte | B |
| 0x57 | Température de démarrage du ventilateur | °C + 40 | B |
| 0x5B | Date de fabrication : année − 2000, mois, jour | u8 × 3 | B |
| 0x5D | Autoconsommation | u16 | B |
| 0x5F | Chauffage forcé | u8 | B |

### 4.3 Seuils de protection multi-niveaux `0x16B0` à `0x16C1`, `0x16D1`

Un même identifiant sert à la lecture et à l'écriture ; les données distinguent les deux.

- Octet 2 = `niveau × 16 + type`, niveau 1 à 3, type 1 = valeur de protection, 2 = délai de
  protection, 3 = valeur de retour, 4 = délai de retour.
- **Lecture** : `ff 02 NT 00 00 00 00 00` (V, pack 2, `0x16BE`).
- **Réponse** : `01 02 NT VV VV 00 00 00`, valeur sur les octets 3–4 (V).
- **Écriture** : `ff LL NT` suivi de la valeur sur `LL` octets (B).
- **Danger** : BMSTool complète toujours ses trames à 8 octets par des zéros. Une écriture de la
  valeur 0 a donc exactement la même forme qu'une lecture. Le niveau 3 doit interdire la valeur 0
  sur ces paramètres.
- Les délais sont en ms (V : 1000 et 500 ms sur `0x16BE`).

Le statut V des lignes ci-dessous signifie que les réponses des trois packs (capture du
01/12/2026, `can-parallele-3packs-1827.log`) donnent des valeurs cohérentes avec cette échelle.
Les valeurs de niveau 1 et 2 sont indiquées pour les packs 1 et 2, puis le pack 3 s'il diffère.

| ID | Seuil | Échelle de la valeur | Niveaux 1 / 2 relevés | Statut |
|---|---|---|---|---|
| 0x16B0 | Tension cellule haute | mV | 3550 / 3600 mV | V |
| 0x16B1 | Tension du pack haute | × 0,1 V | 56,0 / 56,5 V | V |
| 0x16B2 | Tension cellule basse | mV | 2900 / 2850 mV | V |
| 0x16B3 | Tension du pack basse | × 0,1 V | 48,5 / 48,0 V | V |
| 0x16B4 | Courant de charge élevé | (30000 − u16) × 0,1 A | 144 / 180 A (valeurs de retour à 0 : non renseignées) | V |
| 0x16B5 | Courant de décharge élevé | (u16 − 30000) × 0,1 A | 100 / 120 A (valeurs de retour 0 ou 139 : sens inconnu) | V |
| 0x16B6 | Température de charge haute | °C + 40 | 40 / 50 °C ; pack 3 : 55 / 65 °C | V |
| 0x16B7 | Température de décharge haute | °C + 40 | 55 / 60 °C ; pack 3 : 65 / 70 °C | V |
| 0x16B8 | Température de charge basse | °C + 40 | 10 / 0 °C ; pack 3 : −10 / −20 °C | V |
| 0x16B9 | Température de décharge basse | °C + 40 | 0 / −10 °C (pack 2 : 0 / 0 °C) ; pack 3 : −10 / −20 °C | V |
| 0x16BA | Écart de tension entre cellules | mV | 150 / 250 mV | V |
| 0x16BB | Écart de température | °C | 10 / 15 °C | V |
| 0x16BC | SOC bas | × 0,1 % | 10 / 3 % | V |
| 0x16BD | Température MOS haute | °C + 40 | 90 / 100 °C | V |
| 0x16BE | Température de la carte haute | °C + 40 | 90 / 100 °C | V |
| 0x16BF | Tension d'ouverture de l'équilibrage | mV | B (niveau 1, valeur uniquement) |
| 0x16C0 | Écart d'ouverture de l'équilibrage | mV | B |
| 0x16C1 | Court-circuit : courant et délai | — | B |
| 0x16D1 | Température MOS basse | °C + 40 | B |

L'écran Daly lit, pour chaque seuil `0x16B0` à `0x16BE`, les combinaisons `11`, `21`, `22`, `23`,
`31`, `32` et `33` (V). Délais relevés : niveau 2 = 1000 ms (5000 ms pour les tensions basses,
55 000 ms pour les courants) ; niveau 3 = 500 ms (3000 ms pour les tensions basses, 1000 ms
pour les courants).

### 4.4 Paramètres `0x17 RR`

| RR (lecture) | Contenu | Statut |
|---|---|---|
| 0x00, 0x02, 0x03 | Nom, version et adresse MAC Bluetooth (exceptions à la règle impair = lecture) | B |
| 0x05 | Ventilateur forcé | B |
| 0x07 | Module de limitation de courant activé | B |
| 0x09 | Module d'équilibrage actif activé | B |
| 0x0D | Module parallèle activé | B |
| 0x0F, 0x13 | Protocoles de communication activés | B |
| 0x15 | Communication monofilaire | B |
| 0x1B | Mode voiturette de golf | B |
| 0x1D | Calibration du SOC : tension 0 % (mV), délai (ms), tension 100 % (mV), délai (ms), 4 × u16 ; `ffff` = non renseigné | V (pack 2 = capture BMSTool du 04/03) |

`0x1661` (gestion de la table OCV) et `0x1663` (apprentissage de la capacité) : B, non détaillés.

---

## 5. Écritures

| ID | Commande | Données | Niveau 3 |
|---|---|---|---|
| 0x161A | Réglage de l'horloge | 6 octets, format de 0x161B (B) | Envisagé (premier essai) |
| 0x171C | Calibration du SOC | octet 0 = élément (1 tension 0 %, 2 délai 0 %, 3 tension 100 %, 4 délai 100 %), octets 1–2 = valeur (B) | Envisagé |
| 0x16B0–0x16C1 | Seuils de protection | §4.3 (B) | Envisagé, liste blanche, valeur 0 interdite |
| 0x1612 | Courant d'équilibrage | u16 × 0,1 (B) | Envisagé |
| 0x162A, 0x162C | MOS de charge, de décharge | 1 octet (B) | Seulement sur demande de l'utilisateur |
| 0x1600 | Numéro de carte | — | **Jamais** |
| 0x1602, 0x1604 | Nombre de cellules, de sondes | — | **Jamais** |
| 0x1614 | Résistance de mesure | — | **Jamais** |
| 0x161C | Type de batterie | — | **Jamais** |
| 0x163C | Calibration du courant | étape + courant | **Jamais** |
| Type `0x00` | Mise à jour du firmware | — | **Jamais** |

Aucune commande « régler le SOC à X % » n'a été trouvée dans les fonctions CAN de BMSTool : en
CAN, le SOC se recale par la calibration en tension (0x171C).

---

## 6. Points ouverts

1. Trame `0x09`, octet 7 de `0x02`, octet 7 de `0x0D`, trame diffusée `0x0400FF80` (qui
   alterne `02` et `03` en octet 0).
2. Octets 0 à 3 de `0x0A` (état et courant de l'équilibrage actif) : toujours à 0 sur cette
   installation, où l'équilibrage observé est passif ; sens non vérifiable ici.
3. Valeur 0 de l'état batterie (`0x07`) en repos, non observée.
4. Gestion des nouvelles tentatives et du nombre de requêtes simultanées : non déterminée dans
   BMSTool (il émet dès que la file contient une trame).
