# Mise en service d'une unité Toshiba Shorai (ESP32 `toshiba-suzumi-rs`)

**Projet clos le 12/12/2026 — les trois unités sont en service :**

| Unité | IP | MAC carte | Firmware | Liaison clim | Home Assistant |
|---|---|---|---|:---:|:---:|
| Shorai-31 | `192.168.1.41` | `68:09:47:26:d7:6c` | OTA, Wi-Fi en NVS | Online | ✓ |
| Shorai-32 | `192.168.1.42` | `68:09:47:26:e0:40` | OTA, Wi-Fi en NVS | Online | ✓ |
| Shorai-33 | `192.168.1.43` | `38:3e:51:c1:1b:c0` | OTA, Wi-Fi en NVS | Online | ✓ |

Pour chaque unité, les vérifications suivantes sont faites : état, horloge et masque de
fonctions reçus, commandes relues après écriture, découverte HA publiée, OTA validée.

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

## 8. Hors périmètre (suites éventuelles)

- Consommation (puissance, kWh du jour) : **non fournie par ces unités**. Leur masque de
  fonctions `0xEE` vaut `2c 00` (2ᵉ octet bit 0 = 0 → pas de compteur d'énergie, même
  règle que PowerLabs-be/esphome_toshiba_suzumi ; ex. RAS-13NKVRG = `2c 03` avec énergie).
  Vérifié par capture brute le 10/12/2026 : aucune réponse à `0xD8`/`0xE4`/`0xE5`. Le
  firmware ne les interroge donc que si le bit est présent ; une mesure externe (prise /
  disjoncteur mesurant le circuit de la clim) est nécessaire pour la consommation.
- Règles énergie (comme le chauffe-eau LG) : phase 2, projet distinct.
