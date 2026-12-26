# Mise en service d'une unité Toshiba Shorai (ESP32 `toshiba-suzumi-rs`)

**Projet clos le 12/12/2026 — les trois unités sont en service :**

| Unité | IP | MAC carte | Firmware | Liaison clim | Home Assistant |
|---|---|---|---|:---:|:---:|
| Shorai-31 | `192.168.1.41` | `68:09:47:26:d7:6c` | OTA, Wi-Fi en NVS | Online | ✓ |
| Shorai-32 | `192.168.1.42` | `68:09:47:26:e0:40` | OTA, Wi-Fi en NVS | Online | ✓ |
| Shorai-33 | `192.168.1.43` | `38:3e:51:c1:1b:c0` | OTA, Wi-Fi en NVS | Online | ✓ |

Pour chaque unité, les vérifications suivantes sont faites : état, horloge et masque de
fonctions reçus, commandes relues après écriture, découverte HA publiée, OTA validée.
Consommation de l'unité extérieure et règles automatiques d'hiver : § 8.

![Page /dashboard/toshiba — les trois unités](images/toshiba-dashboard-3-unites.png)

![Card télécommande — /dashboard/toshiba](images/toshiba-card-telecommande.png)

---

## 1. Matériel (par unité)

| Élément | Référence |
|---|---|
| Carte ESP32 | ESP32-WROOM-32U DevKit (CP2102, USB-C) + antenne IPEX |
| Bornier | plaque à borniers DT-Y6549 |
| Adaptateur de niveaux | BSS138 4 voies (HV1–4 / LV1–4, pull-ups 10 kΩ) |
| Connecteur clim | CN22 de la carte de l'unité intérieure (JST PA 2,0 mm, 5 voies) |

Photos de référence : [carte ESP32](../firmware/toshiba-suzumi-rs/ESP32U.jpeg),
[level shifter](../firmware/toshiba-suzumi-rs/levelshifter.jpeg).

## 2. Câblage — **validé**

| CN22 | Couleur | Rôle côté clim | Level shifter | ESP32 |
|:---:|:---:|---|:---:|:---:|
| 1 | Bleu | RX clim (← ESP) | **HV2** ↔ **LV2** | **GPIO 25** (TX) |
| 2 | Rose | GND | **GND** | GND |
| 3 | Noir | +5 V | **HV** | — |
| 4 | Blanc | TX clim (→ ESP) | **HV1** ↔ **LV1** | **GPIO 26** (RX) |
| 5 | Rose (extérieur) | — | **ne rien brancher** | — |
| — | — | — | **LV** | 3V3 de l'ESP |

⚠️ Règles :

1. **Rose = GND, noir = +5 V.** Inverser ces deux fils alimente le level shifter à
   l'envers : sur Shorai-31, les broches 32/33 de l'ESP ont été rendues inutilisables
   (lignes tirées à la masse). Vérifier à l'ohmmètre, clim hors secteur : le fil
   branché sur GND est en continuité avec la masse de la carte de la clim.
2. **Ne pas utiliser** les broches marquées TX/RX de l'ESP (UART0 = console USB),
   ni GPIO 32/33 : le firmware utilise **25 (TX) / 26 (RX)**.
3. Brancher / débrancher l'ESP **uniquement clim hors secteur** (disjoncteur).
4. Broche 5 du CN22 : jamais connectée.

## 3. Premier flash USB (carte neuve)

Depuis `firmware/toshiba-suzumi-rs`, sous **PowerShell** :

```powershell
.\tools\flash-and-monitor.ps1 -NodeName Shorai-32     # ou Shorai-33
```

- Le mot de passe WiFi est **demandé de façon masquée** (ou lu dans `$env:WIFI_PASS`) ;
  il n'est jamais écrit dans un fichier. Le firmware l'enregistre en NVS : les mises à
  jour suivantes se font par OTA, sans mot de passe.
- Maintenir **BOOT** pendant la phase de flash (seule fois où ce bouton est nécessaire).
- Contrôle préalable conseillé : `python -m esptool --port COM6 flash-id` (BOOT maintenu).
  `Manufacturer: 00 / Device: 0000` = puce flash muette → module défectueux, en prendre
  un autre (cas rencontré sur une carte neuve, flash impossible : `Timeout … FlashDeflBegin`).
- Le nom du nœud fixe l'IP : Shorai-32 → `192.168.1.42`, Shorai-33 → `192.168.1.43`
  (`config::STATIC_IP_PLAN`), topics `santuario/toshiba/<node>/…`.
- **Ajouter la MAC de la nouvelle carte** à `config::NODE_BY_MAC` (MAC affichée par
  espflash au flash) puis committer : une carte connue prend son nom d'après sa MAC,
  quelle que soit l'image reçue. Une carte absente de la table prend le nom compilé
  (`-NodeName`) : une image OTA compilée pour un autre nœud la renommerait.

## 4. Mises à jour suivantes (OTA)

```powershell
cmd /c "powershell -NoProfile -ExecutionPolicy Bypass -File tools\flash-and-monitor.ps1 -Action build -SansMotDePasse -NodeName Shorai-32 > build.log 2>&1"
cmd /c "powershell -NoProfile -ExecutionPolicy Bypass -File tools\ota-deploy.ps1 -NodeName Shorai-32 > ota.log 2>&1"
```

`ota-deploy.ps1` ne recompile pas : il envoie l'ELF de la dernière compilation. Pour les
cartes de `NODE_BY_MAC`, une même compilation sert à tous les nœuds.

Ou bouton **« Mettre à jour (OTA) »** de la card (volet *Informations techniques*).
Durée ≈ 2 min ; en cas de crash répété après mise à jour, retour automatique à l'image
précédente.

## 5. Vérifications après branchement sur la clim

Sur le Pi5 (`mosquitto_sub -h localhost -v -t 'santuario/toshiba/Shorai-32/#'`) :

| Topic | Attendu |
|---|---|
| `…/availability` | `online` |
| `…/uart` | `rx_gpio: 26`, `tx_gpio: 25`, `rx_high_pct: 100` au repos, **`frames_ok` qui augmente** |
| `…/state` | `power`, `mode`, `target_temp`, `current_temp`, `outdoor_temp`… et `clock_set: true` |
| `…/net` | IP du plan, RSSI ≥ −70 dBm |

Puis sur `http://192.168.1.141:8080/dashboard/toshiba` : la card affiche l'état réel ;
tester une touche (▲ consigne) et vérifier que l'écran se recale sur la valeur relue.

## 6. Dépannage (leçons de Shorai-31)

- **`rx_bytes: 0` et `rx_high_pct: 0`** (ligne de réception à l'état bas en permanence) :
  débrancher d'abord **les deux fils côté ESP** et mesurer HV1/HV2.
  - 5 V ESP débranché, ~0,3 V branché → ce sont les broches de l'ESP qui tirent la ligne :
    changer de broches (commande `uart_pins`, puis constantes `DEFAULT_TX_PIN`/`DEFAULT_RX_PIN`).
  - Bas même ESP débranché → côté clim / level shifter.
- Ne pas enchaîner les inversions TX/RX : le câblage ci-dessus est le bon.
- `…/uart` contient aussi : `replies` (code de réponse : longueur, ex. `80:17 … ee:18`),
  `last_bad` (dernière trame en erreur de checksum/longueur), `d8_raw` (octets reçus
  1 s après une requête énergie), `rx_dropped` (petites trames de service `02 00 02 …`
  de la clim, jetées normalement). En régime établi : `phase` toujours `Online` et
  `tx_frames` +2 par minute (maintien `0x80` toutes les 30 s).
- Réglages de diagnostic à chaud (topic `…/diag`, non persistants) :
  `{"uart_pins":[25,26]}`, `{"uart_swap":true}`, `{"rx_invert":true}`,
  `{"handshake_fb":true}`, `{"restart":true}` — réponse sur `…/diag/result`.
- Référence protocole et brochage : [plan §3.2 et §6](toshiba-suzumi-rs-plan.md),
  projet pedobry/esphome_toshiba_suzumi.

## 7. Home Assistant

HA (192.168.1.10) utilise le broker Mosquitto du Pi5. Chaque carte publie à chaque
connexion des messages de découverte MQTT retenus (`homeassistant/<composant>/toshiba_<node>_<entité>/config`,
module `ha_discovery.rs`) : HA crée **un appareil par clim** (ex. « Shorai-31 »), sans
configuration côté HA, avec :

| Entité | Source | Rôle |
|---|---|---|
| Thermostat (`climate`) | `…/state` → `…/command` | Marche/arrêt et mode (auto=`heat_cool`, froid, chaud, déshum., ventil.), consigne 17–30 °C, ventilation, volets, préréglages (aucun = `standard`) |
| Température intérieure / extérieure | `…/state` | Capteurs °C (historique) |
| Puissance max | `…/state` → `…/command` | 50 / 75 / 100 % |
| Signal WiFi | `…/net` | Diagnostic (dBm) |
| Liaison climatiseur | `…/uart` | Diagnostic : connecté si `phase` = `Online` |

Prérequis côté HA : **découverte MQTT activée** (Paramètres → Appareils et services → MQTT
→ Options MQTT → « Activer la découverte », préfixe `homeassistant`) — désactivée à
l'origine sur cette installation, activée le 10/12/2026.

Disponibilité : `…/availability` (LWT). Pas d'entité énergie (voir § 8). Une nouvelle carte
apparaît d'elle-même dans HA dès sa première connexion.

## 8. Consommation et règles automatiques (page /dashboard/toshiba)

La page a deux onglets : **Shorai** (ouvert par défaut : les trois télécommandes, avec la
barre « Règle » de chaque unité, puis la carte « Règles automatiques » : état
d'energy-manager, liens vers les réglages et journal des décisions) et **Consommation**
(`#consommation`). Les réglages des règles se font dans les automatismes de home-rules
(voir *Modifier les règles* ci-dessous).

### 8.1 Consommation

Onglet **Consommation**. Mesurée par le Tasmota **« Climatisation »** (`tongou_3BC764`, alimentation de l'unité
extérieure, donc les trois unités ensemble — pas de mesure par unité intérieure). La page
affiche :

- puissance instantanée, **moyenne 15 min** (celle des règles) face au budget, kWh
  aujourd'hui / hier ;
- courbe 24 h / 48 h / 7 j avec la ligne de budget, les créneaux « Marche » grisés et,
  dessous, une bande par Shorai en marche, couleur = préréglage (vert ECO, orange
  standard, rouge Hi POWER, gris autre), préréglage et puissance max dans l'infobulle
  (séries `toshiba_ac_preset_code` / `toshiba_ac_mode_code`) ;
- énergie par jour sur 31 jours.

Ordres de grandeur mesurés (puissance totale de l'unité extérieure ; « lit » = capteur de
pièce provisoire de la chambre 2, cf. § 8.2). Les puissances sont fiables ; les
températures « lit » et « unité » sont à reprendre avec les capteurs de pièce définitifs,
jugés plus fiables que les deux capteurs actuels :

| Situation | Puissance | Effet mesuré |
|---|---|---|
| Tout arrêté | ≈ 13 W | — |
| Une unité qui démarre à 100 % | jusqu'à ≈ 3 kW pendant près d'1 h | — |
| Shorai-32 seule, ECO 50 % ou 75 % (extérieur 10-14 °C) | ≈ 300-440 W | lit ≈ 14 °C en lente baisse ; 50 % et 75 % identiques |
| Shorai-32 seule, standard 50 % | ≈ 1140-1600 W | air repris par l'unité 14 → 19 °C, lit + 0,1 °C en 40 min |
| Shorai-32 seule, silent 1 | ≈ 525 W | pas plus chaud qu'en ECO |
| Shorai-32 seule, 8 °C (hors gel) | ≈ 16 W | lit − 1,7 °C/h |
| 32 en standard + 31 en ECO | ≈ 835 W | 32 ne chauffe plus (16 → 13 °C lus) |
| 31 et 32 en ECO 50 %, nuit (extérieur 4-6 °C) | ≈ 290-385 W, moyenne ≈ 340 W (≈ 3,7 kWh en 11 h) | lit 13,3 → 12,1 °C (≈ − 0,1 °C/h) |
| 31 et 32 en ECO 50 %, consigne 18 à 21 °C (extérieur 6-15 °C) | deux paliers : ≈ 255 W ou ≈ 490 W (≈ 6 ou ≈ 12 kWh/24 h) ; pics ≈ 950 W de quelques minutes environ toutes les 10 h | palier bas, nuit : lit − 0,18 °C/h ; palier haut, matin : + 0,5 °C/h |
| 32 en régulation ECO ↔ standard sur « le plus chaud des 2 », 16/17 °C | ≈ 950 W en moyenne | aucun gain au lit |

Ce qu'il faut en retenir pour régler les créneaux :

- C'est le **préréglage** qui fixe la consommation : en ECO, la puissance max (50 / 75 %)
  ne change rien. Une unité en ECO bride tout le groupe extérieur (multi-split) : les
  autres unités en marche ne chauffent presque plus, même en standard.
- Le **capteur de l'unité** (air repris, pas de 1 °C) lit 0,5 °C (standard) à 3 °C (ECO)
  de moins que la pièce, et monte vite en standard sans que la pièce suive : il ne
  représente pas la température au lit.
- En standard, l'unité ralentit dès que son propre capteur atteint la consigne : un
  créneau de relance doit imposer une consigne haute (≥ 21 °C), sinon la relance s'arrête
  aussitôt (à 17 °C, elle s'arrête quand l'unité lit 17 °C).
- Les relances en standard (≈ 1,5 kW) chauffent l'air autour de l'unité mais presque pas
  le lit ; les volets en vertical n'y changent rien. Aucun réglage testé n'a donné à la
  fois plus de 18 °C au lit et moins de 400 W avec une seule unité.
- En ECO, la **consigne affichée ne suffit pas à prévoir la consommation** : à 20 °C,
  31 et 32 ont tenu ≈ 490 W ou ≈ 255 W selon la consigne envoyée auparavant (baisse à
  18 °C → palier bas, conservé après retour à 20 °C ; passage à 21 °C → palier haut).

Bilans détaillés (réglages, extérieur, puissance, températures, période par période et
heure par heure) : [toshiba-bilan-2026-12-15-17.md](toshiba-bilan-2026-12-15-17.md). Pour
en produire un autre, sur le Pi5 : `python3 scripts/toshiba_bilan.py --hours 48`
(options `--end "AAAA-MM-JJ HH:MM"`, `--step-hours`).

### 8.2 Règles

Calculées par **energy-manager** (`logic/toshiba_ac/schedule.rs`) toutes les 10 s,
appliquées uniquement pendant la **période d'hiver** (défaut du 1er novembre au 31 mars).

| Unité | Pièce | Priorité | Créneaux (défaut) |
|---|---|:---:|---|
| Shorai-32 | chambre 2 | 1 | 09:00 arrêt · 17:00 ECO 50 % |
| Shorai-31 | chambre 1 | 2 | 09:00 arrêt · 17:00 ECO 50 % · 23:00 arrêt |
| Shorai-33 | cuisine | 3 | 00:00 arrêt (toute la journée) |

Créneaux en service (essai « ECO toute la journée », toutes les unités en Automatique) :

| Unité | Créneau |
|---|---|
| Shorai-32 | 00:00 Marche chauffage ECO 50 %, consigne 21 °C, 🌡 ECO sous 15 °C / ≥ 16 °C sur « le plus chaud des 2 » (sans effet : relance = ECO) |
| Shorai-31 | 00:00 Marche chauffage ECO 50 %, consigne 21 °C, 🌡 ECO sous 15 °C / ≥ 16 °C sur « le plus chaud des 2 » (sans effet : relance = ECO) |
| Shorai-33 | 00:00 arrêt |

- Une action court jusqu'au créneau suivant (cycle de 24 h). **Arrêt** : l'unité est
  arrêtée (et ré-arrêtée si on la rallume). **Marche** : mise en marche automatique avec
  les réglages du créneau — mode (chauffage, froid, auto, déshumidification,
  ventilation), préréglage (ECO, standard, Hi POWER, silent, confort, sommeil, 8 °C…),
  puissance (50 / 75 / 100 %), consigne (17-30 °C), ventilation ; chaque réglage est
  soit imposé (rétabli si on le change), soit « libre » (jamais touché). « ECO 50 % »
  = Marche chauffage, ECO, 50 %. **Libre** : la règle ne fait rien.
- **Démarrage** : les réglages imposés sont envoyés d'abord, l'unité arrêtée ; la mise
  en marche suit une fois ces réglages relus.
- **Réglage non pris** : en marche, un réglage imposé envoyé 3 fois de suite (une fois
  par minute) sans être relu sur l'unité est tenu pour refusé. La règle ne le renvoie
  plus qu'une fois toutes les 30 min et le signale dans le statut (« non pris par
  l'unité : consigne 19 °C (relue 18 °C), nouvel essai dans N min ») et une fois dans le
  journal ; les autres réglages restent rétablis normalement. Le compte repart de zéro
  dès que la valeur relue change (télécommande, page), que le réglage voulu change
  (créneau, régulation) ou que l'unité s'arrête.
- **🌡 Régulation** (option d'un créneau Marche : colonnes « Relance : préréglage », « Seuil
  bas », « Seuil haut » et « Capteur » de la table `toshiba-reglages`) :
  sous le seuil bas → préréglage de relance (ex. standard) ; au seuil haut ou au-dessus →
  retour au préréglage du créneau ; au moins 20 min entre deux bascules ; seuils
  5-30 °C, bas < haut. Température utilisée, au choix :
  - **capteur pièce** (défaut) : le capteur de pièce de l'unité s'il a déjà publié,
    sinon le capteur de l'unité ;
  - **capteur unité** : celui de l'unité ;
  - **le plus chaud des 2** : le plus élevé des deux (capteur de l'unité seul s'il n'y
    a pas de capteur de pièce).

  Capteur de pièce muet depuis plus de 20 min → la régulation ne bascule plus (statut
  « indisponible ») jusqu'à son retour.
- **Capteur de pièce** : une température publiée (retenue) sur
  `santuario/toshiba_rules/room/<node>` est prise comme température de la pièce et
  enregistrée dans redb (`toshiba_room_temp_c{zone="<node>"}`). Shorai-31 : capteur Matter
  Temperature-31 (`matter:31`) ; Shorai-32 : Temperature-32 (`matter:30`) ; Shorai-33 n'a
  pas de capteur de pièce. home-rules les lit sur la passerelle Matter du Pi5
  (`santuario/matter/node/<n>/state`, clé `temp_piece_c` des objets Toshiba) et les
  republie sur le topic de l'unité (`[[relais]]` de sa configuration) à chaque relevé du
  capteur, au plus une fois par minute si la valeur ne change pas : un capteur qui ne
  relève plus n'est plus republié et passe « indisponible » au bout de 20 min. Brancher un
  autre capteur : changer `temp_piece_c` et le `[[relais]]` de l'unité dans
  `/etc/home-rules/config.toml`, puis redémarrer home-rules. Capteur suivi par la
  régulation, au choix pour chaque créneau (`reg_sensor`) : pièce (sinon l'unité), unité
  seule, ou le plus chaud des deux.
- **Budget** (défaut **900 W**, moyenne glissante 15 min de la puissance mesurée) :
  - démarrages **un par un** par ordre de priorité, au moins 15 min entre deux, et
    seulement si la moyenne est sous 750 W ;
  - moyenne au-dessus du budget (15 min après le dernier changement) → arrêt de l'unité
    en créneau « Marche » **la moins prioritaire** ; l'unité la plus prioritaire en
    marche n'est jamais arrêtée par le budget ; relance après 30 min minimum, quand la
    moyenne le permet ;
  - mesure absente (Tasmota muet) : aucun démarrage ; unité hors ligne : aucune action.
  - choix de l'unité à délester et de l'unité à démarrer : programme
    `toshiba-budget-programme` de home-rules (table `toshiba-budget`), appliqué par
    energy-manager selon l'interrupteur `budget_pilote` (ci-dessous), sinon sa propre règle,
    la même.
- **Mode par Shorai** (liste « pilotage » de chaque unité dans le programme
  `toshiba-reglages-programme`, appliquée tout de suite ; affiché en lecture seule dans la
  barre « Règle » de chaque card) :
  - **Automatique** : la règle envoie les commandes ;
  - **Observation** : tout est calculé et affiché (journal marqué « observation »),
    aucune commande n'est envoyée à cette unité ;
  - **Manuel** : la règle ne fait rien, l'unité se pilote librement (page, HA,
    télécommande).

  En Automatique, *Suspendre jusqu'à HH:MM* laisse l'unité libre jusqu'au prochain
  créneau, puis la règle reprend (*Reprendre la règle* l'annule). Quel que soit le mode,
  la consommation de l'unité reste comptée dans le budget ; le délestage ne vise que des
  unités en Automatique, et une unité en Observation ne bloque pas le démarrage des
  autres. Une commande envoyée depuis une card à une unité en Automatique propose
  d'abord de **suspendre la règle jusqu'au prochain créneau** (heure affichée) : la
  commande tient jusque-là, puis la règle reprend seule. Seule la liste « pilotage » du
  programme passe une unité en Manuel, sans limite de durée.
- **Garde-fous** : daly-bms-server lève chaque minute les suspensions « prochain
  créneau » échues (la configuration publiée reste exacte pour home-rules, la page et
  santuario-mcp) ; en hiver, le bilan Telegram de 21:00 rappelle toute unité en mode
  Manuel ou Observation (« la règle ne pilote pas cette unité »).
- **Modifier les règles** : page Automatismes de home-rules (`http://<Pi5>:8092/`), liens
  depuis la carte « Règles automatiques ».
  - Programme `toshiba-reglages-programme` : saisies « Début de l'hiver » et « Fin de
    l'hiver » (`MM-JJ`, fin incluse), curseurs budget, démarrage sous, stabilisation, arrêt
    minimal d'une unité délestée ; pour chaque unité, liste « pilotage » (automatique,
    observation, manuel) et curseur « priorité » (1 = la plus prioritaire). Un réglage
    s'applique tout de suite au programme en service.
  - Table `toshiba-reglages` : une table de créneaux par unité, une ligne par créneau, par
    heure croissante (heure `HH:MM`, action `on`, `off` ou `free`, mode, préréglage,
    puissance, consigne, ventilation, relance, seuils, capteur `room`, `unit` ou `max` ;
    case vide = non imposé). Une table enregistrée est une nouvelle version ; le programme
    la prend quand on choisit cette version dans son bloc « Configuration des règles ».
  - La table compose la configuration au schéma d'energy-manager et la contrôle comme lui ;
    le bloc « Configuration publiée pour energy-manager » la publie, retenue, dès qu'elle
    diffère de celle en vigueur. Non conforme (voyant « Configuration conforme » éteint,
    texte « Contrôle ») : rien n'est publié, la configuration en vigueur reste.
  - Suspensions : depuis les cards (daly-bms-server les écrit dans la configuration, le
    programme les reprend telles quelles).
- **Pilote par unité** (`[energy_manager.toshiba_ac] pilotes`, toutes les unités sur
  `energy-manager` par défaut) : une unité en `automatismes` suit la décision de home-rules
  (programme `shorai-3x-programme`, `santuario/home-rules/decision/toshiba:<unité>` :
  action `on`, `off` ou `free` et réglages imposés) à la place de son créneau, si cette
  décision vient d'un automatisme **actif**, a au plus `decision_max_age_secs` (180 s) et
  n'a que des valeurs acceptées par la règle. Sinon, **retour automatique** au créneau,
  signalé une fois dans le journal (`retour aux règles d'energy-manager (raison)`) et dans le
  statut. Les garde-fous restent ceux de la règle : mode Manuel, suspension, hors saison,
  unité hors ligne, budget (délestage, démarrages échelonnés), préparation avant la mise en
  marche, réglages refusés, et au moins 20 min entre deux changements de préréglage en
  marche. Statut de l'unité : `pilote`, `source` (`automatismes` ou `energy-manager`),
  `retour` (raison du retour au créneau), `decision` (raison et programme) ; texte suivi de
  « · décision de home-rules » ou « · retour aux règles d'energy-manager (…) ». Bascule :
  `pilotes = { Shorai-33 = "automatismes" }` sous `[energy_manager.toshiba_ac]` dans
  `/etc/daly-bms/config.toml`, puis
  `curl -s -X POST http://127.0.0.1:8081/api/v1/em/rules/reload -d '{"name":"toshiba_ac"}'`
  (pris en compte en 10 s au plus) ; retour : unité retirée de `pilotes` (ou mise sur
  `energy-manager`), puis même commande. Seules les unités de `zones` sont acceptées.
  **En service** : `pilotes = { Shorai-31 = "automatismes", Shorai-32 = "automatismes",
  Shorai-33 = "automatismes" }` depuis le 25/12 (programmes actifs) ; retour à la
  configuration d'avant : `/etc/daly-bms/config.toml.bak-20261225-avant-pilote-33`.
- **Pilote du budget** (`[energy_manager.toshiba_ac] budget_pilote`, `energy-manager` par
  défaut) : en `automatismes`, l'unité à délester et l'unité à démarrer viennent de la
  décision `toshiba:budget` de home-rules (`santuario/home-rules/decision/toshiba:budget`,
  `valeur` = `{delester, demarrer}`, chacune nulle ou une unité de `zones`), si elle vient
  d'un automatisme **actif** et a au plus `decision_max_age_secs` (180 s) ; sinon **retour
  automatique** au choix de la règle, signalé une fois dans le journal
  (`toshiba_ac budget : … retour au choix d'energy-manager (raison)`). Garde-fous gardés :
  stabilisation entre deux changements, arrêt minimal d'une unité délestée, préparation
  avant la mise en marche, délai entre deux commandes, délestage d'une unité en marche et
  en Automatique seulement, et **jamais de démarrage tant que la moyenne dépasse le
  budget**. Le statut publie `budget` : `pilote`, `source`, `retour`, `decision`, les
  entrées du choix lues **avant** les commandes du tick (`moyenne_w`, `donnees_ok`,
  `stabilisation_s`, `unites` : nom, priorité, automatique, `marche` / `attente` /
  `delestee`, par priorité puis nom), le choix de la règle (`regle`) et le choix appliqué
  (`applique`) : `{delester, demarrer, attente}`. Le programme les lit (valeur
  `regle_budget` de l'objet `toshiba:budget`) et journalise l'écart avec `regle`. Bascule :
  `budget_pilote = "automatismes"` sous `[energy_manager.toshiba_ac]`, puis la même commande
  de rechargement ; retour : `energy-manager`, puis même commande. **En service** :
  `budget_pilote = "automatismes"` depuis le 26/12 (programme `toshiba-budget-programme`
  actif) ; retour à la configuration d'avant :
  `/etc/daly-bms/config.toml.bak-20261226-avant-budget-pilote`.

Technique :

| Élément | Détail |
|---|---|
| Activation | `[energy_manager.toshiba_ac]` : `enabled = true`, `rules_enabled = true`, `tasmota_id = "tongou_3BC764"` |
| Configuration | `santuario/toshiba_rules/config` (JSON retenu ; publié par home-rules, programme `toshiba-reglages-programme` et table `toshiba-reglages`, bloc `Publication` ; suspensions écrites par `POST /api/v1/toshiba/rules/<node>/suspend` ; `PUT /api/v1/toshiba/rules` et `POST /api/v1/toshiba/rules/<node>/mode` refusés (409) ; défauts publiés par energy-manager s'il n'existe pas) |
| Statut | `santuario/toshiba_rules/status` (JSON retenu, toutes les 10 s : moyenne, mode et texte par unité, journal, `budget`) |
| Commandes | `santuario/toshiba/<node>/command` (mêmes commandes que la page) |
| Capteur de pièce | `santuario/toshiba_rules/room/<node>` (°C, retenu) → redb `toshiba_room_temp_c` ; capteur de régulation par créneau : `reg_sensor` = absent (pièce) / `unit` / `max` |
| Historique | redb `toshiba_ac_preset_code`, `toshiba_ac_mode_code`, `toshiba_ac_current_temp_c`, `toshiba_ac_target_temp_c`, `toshiba_ac_power` par `zone` ; puissance `tasmota_power_w{id="1"}` |
| Journal | `journalctl -u energy-manager \| grep 'règle'` ; chaque changement fait depuis la page ou l'API est aussi journalisé par daly-bms-server avec son origine (page ou API, adresse du client, navigateur) |
| Pilote (phases 6 et 9.2) | `pilotes` (par unité : `energy-manager` ou `automatismes`), `budget_pilote` (décision `toshiba:budget`) et `decision_max_age_secs` (180 s), rechargeables (`POST /api/v1/em/rules/reload` `{"name":"toshiba_ac"}`) ; `decision_prefix` (`santuario/home-rules/decision/toshiba:`, redémarrage requis) |
| Événements du socle | `santuario/socle/evenements/daly-bms-server` (changements de réglage, commandes de la page) et `…/energy-manager` (décision et commande, même trace) ; journal 30 jours dans `santuario-collecteur`, lu par la fiche de l'appareil (home-rules) et l'outil MCP `expliquer_decision` |

## 9. Hors périmètre (suites éventuelles)

- Consommation (puissance, kWh du jour) : **non fournie par ces unités**. Leur masque de
  fonctions `0xEE` vaut `2c 00` (2ᵉ octet bit 0 = 0 → pas de compteur d'énergie, même
  règle que PowerLabs-be/esphome_toshiba_suzumi ; ex. RAS-13NKVRG = `2c 03` avec énergie).
  Vérifié par capture brute le 10/12/2026 : aucune réponse à `0xD8`/`0xE4`/`0xE5`. Le
  firmware ne les interroge donc que si le bit est présent ; une mesure externe (prise /
  disjoncteur mesurant le circuit de la clim) est nécessaire pour la consommation.
- Pilotage par présence (capteurs Aqara FP2, `control_enabled`) : code présent, désactivé
  (aucun capteur installé) ; ne pas l'activer en même temps que les règles horaires.
