# Contrats du socle commun de supervision

Phase 0 de `docs/PLAN-socle-supervision.md`. Ce document décrit les formats partagés par les
services du Pi5 : registre de points, qualité des valeurs, arbitrage des commandes,
événements (dont alarmes et changements) et trace de décision. Ils sont adoptés phase par
phase, sans changer les contrats en service (`…/decision/<appareil>`, journaux, alertes) :
registre et valeurs qualifiées (home-rules, phase 1), événements et trace
(`santuario-collecteur`, daly-bms-server, energy-manager, phase 3).

| Élément | Emplacement |
|---|---|
| Types Rust (source de vérité) et validation | `crates/socle/src/` |
| Schémas JSON (2020-12), générés à partir des types | `crates/socle/schemas/*.schema.json` |
| Exemples, tirés de faits réels du 23/12/2026 | `crates/socle/exemples/*.json` |
| Tests (exemples conformes, schémas à jour, écarts détectés) | `crates/socle/tests/contrats.rs` et tests des modules |

Commandes (PC) : `CARGO_TARGET_DIR=C:/t/socle cargo test -p socle`. Après un changement de
type : `SOCLE_ECRIRE_SCHEMAS=1 cargo test -p socle` régénère les schémas, puis les relire et
les commiter avec le changement. Dépendances : `serde`, `serde_json`, `schemars` 1.0.4
(épinglé : la sortie des schémas reste stable d'une compilation à l'autre).

---

## 1. Conventions communes

- **Horodatages** : millisecondes Unix, UTC (`ts`, `expire_ts`, `debut_ts`…), comme le
  contrat de décision de home-rules.
- **Identifiants** (`crates/socle/src/ident.rs`) :

  | Identifiant | Forme | Exemples |
  |---|---|---|
  | objet | `famille:nom` ; famille en minuscules, nom en lettres, chiffres et `:_.-` | `matter:2`, `victron:smartshunt`, `toshiba:Shorai-31`, `lg:chauffe-eau` |
  | point | `objet/cle` ; clé de la passerelle sans traduction, segments `[A-Za-z0-9_]` séparés par `/` | `victron:smartshunt/soc_pct`, `toshiba:Shorai-31/regle/text` |
  | lieu | identifiant de `lieux.json` | `etage-3-chambre-1` |
  | trace | 6 à 80 caractères parmi lettres, chiffres et `:_.-` | `em-1798045564400-1` |
  | événement | 1 à 128 caractères ASCII visibles | `em-1798045564450-2` |

- **Version** : chaque document porte `schema` (`socle.registre/1`, `socle.valeurs/1`,
  `socle.arbitrage/1`, `socle.evenement/1`, `socle.trace/1`). Ajouter un champ facultatif ou
  une valeur d'énumération ne change pas la version ; tout autre changement passe à `/2`.
- **Tolérance** : un consommateur ignore les champs qu'il ne connaît pas. Un consommateur
  TypeScript traite une valeur d'énumération inconnue comme « autre ». Les tests, eux,
  refusent tout champ inconnu dans les exemples (aller-retour exact).
- **Textes** en français. Aucun secret, aucune adresse MAC dans un message ; les exemples
  du dépôt n'utilisent pas d'identifiant `ble:` réel.
- **Services** (`Service`) : `daly-bms-server`, `energy-manager`, `home-rules`,
  `matter-gateway`, `ble-gateway`, `toshiba-suzumi-rs`, `planificateur`, `santuario-mcp`,
  `collecteur`, `deploiement`, `venus` (Cerbo GX), `tasmota`.

### 1.1 Sujets MQTT et API prévus

| Contrat | Transport | Phase |
|---|---|---|
| Registre | `GET /api/v1/socle/registre` sur home-rules (jamais en entier sur MQTT) | 1 |
| Valeurs qualifiées | `GET /api/v1/socle/valeurs` sur home-rules ; outils MCP `lire_points`, `historique` | 1-2 |
| Historique | `GET /api/v1/socle/export` sur home-rules (séries de daly-bms-server) | 1 |
| Arbitrage | `santuario/socle/arbitrage/<appareil>`, retenu, QoS 1 | 1 (affichage), 6 (appliqué) |
| Événements | `santuario/socle/evenements/<service>`, non retenus, QoS 1 ; `santuario-collecteur` en SQLite (30 jours) ; `GET /api/v1/socle/evenements` sur le collecteur (127.0.0.1:8095), relayé par home-rules | 3 |
| Trace | assemblée par le collecteur ; `GET /api/v1/socle/traces?appareil=…&instant=…` (traces de la fenêtre, contexte de l'instant) | 3 |
| Prévision | `santuario/plan/prevision`, retenu, QoS 1, schéma `santuario.prevision/1` (48 h au pas de 15 min, P10/P50/P90 du PV et de la consommation) ; `GET /api/v1/plan/{etat,prevision,qualite}` sur `santuario-planificateur` (127.0.0.1:8096), relayé par home-rules ; outil MCP `prevision` | 4 |
| Plan | `santuario/plan/energie`, retenu, QoS 1, schéma `santuario.plan/1`, `mode = "ombre"` (aucune commande) ; plan par appareil `santuario/plan/<appareil>` (`chauffe-eau` : créneaux de chauffe ; `lave-linge` : `nature = "depart"`, créneaux = fenêtres de départ conseillées avec `depart_ts`, `cout_eur`, `solaire_pct`, plus `cycle_wh` et `cycle_duree_s` ; `shorai` : `nature = "prechauffage"`, créneaux de préchauffage avec puissance ajoutée, `cout_eur`, `solaire_pct`, plus `duree_s`), retenu, QoS 1, schéma `santuario.plan.appareil/1` (créneaux `[debut_ts, fin_ts[` en secondes, puissance, horizon, `emis_ts`), lu par le bloc `Plan` de home-rules ; `GET /api/v1/plan/{energie,ombre}` sur le planificateur, relayé par home-rules ; outil MCP `plan_energie` | 5 (ombre), 6 (entrée des automatismes) |
| Alarmes (§ 5.2) | `GET /api/v1/alerts/etat`, `POST /api/v1/alerts/etat/{acquitter,sommeil}`, `GET /api/v1/alerts/indicateurs` sur daly-bms-server (`docs/alertes.md` § 14.11) ; événements `alarme_*` sur `santuario/socle/evenements/daly-bms-server` | 7 |
| Interface | `/socle/barre.js` et `/socle/barre.css` (menu commun, niveaux ISA-101, pastille des alarmes à traiter), `/socle/theme.js` (thème commun, cookie `santuario_theme` = `auto`, `clair` ou `sombre`), `/socle/design-tokens.css`, `/socle/icones.svg` (Lucide, ISC) et `/socle/inter.woff2` (police Inter, OFL) ; liste `socle::interface::RESSOURCES`, servie par daly-bms-server et home-rules depuis le crate `socle` (`crates/socle/interface/`) | 7 |

Le registre est assemblé par home-rules, qui tient le catalogue des appareils, les lieux,
les noms choisis et la liste des appareils commandables (§ 2.2).

---

## 2. Registre de points (`socle.registre/1`)

Document : `schema`, `genere_ts`, `service` (qui l'a assemblé), `points`.

| Champ d'un point | Obligatoire | Règle |
|---|---|---|
| `id` | oui | égal à `objet/cle` |
| `objet`, `cle` | oui | formes du § 1 |
| `nom` | oui | non vide (le nom choisi dans `lieux.json` quand il existe) |
| `type` | oui | `nombre`, `booleen`, `texte`, `enum`, `objet` |
| `unite` | non | type `nombre` seulement ; liste fermée : `%`, `W`, `kW`, `Wh`, `kWh`, `V`, `mV`, `A`, `Ah`, `°C`, `W/m²`, `s`, `min`, `h`, `Hz`, `dBm`, `lx`, `hPa`, `K`, `°`, `m/s²`, `€`, `€/kWh`, `ppm`, `µg/m³` ; absente pour une grandeur sans dimension (compte, état 0/1) |
| `valeurs` | non | obligatoire pour `enum`, interdit sinon : `[{valeur, libelle}]` |
| `lieu` | non | identifiant de `lieux.json` |
| `etiquettes` | non | vocabulaire fermé (§ 2.1), sans doublon |
| `source` | oui | `service`, et selon le cas `sujet` (MQTT), `pointeur` (pointeur JSON, commence par `/`), `serie` (série PromQL) |
| `nature` | oui | `mesure`, `calcul` (moyenne, somme, modèle), `prevision` |
| `maj` | non | `periodique` (défaut, omis) ou `sur_changement` (publié seulement quand la valeur change : Matter) |
| `fraicheur_s` | oui | > 0 ; pour un point périodique, âge au-delà duquel la valeur est périmée |
| `commande` | non | point commandable : `proprietaire` (seul service qui écrit), `protege`, `actions` |

Règles d'un point commandable : nature `mesure` (c'est l'état relu de l'appareil) et
étiquette `cmd` ou `sp`. **`protege: true`** : jamais commandé par un automatisme, un plan ou
une IA. C'est le cas de Frigo 3 (`matter:8`) et de P3 (`matter:25`), vérifié par les tests.

### 2.1 Étiquettes

Vocabulaire inspiré de Project Haystack (ses noms sont repris quand ils existent) ; la liste
de `registre::ETIQUETTES` fait foi.

| Groupe | Étiquettes |
|---|---|
| Rôle | `sensor` mesure, `cmd` commande, `sp` consigne, `forecast` prévision, `avg` moyenne glissante, `diag` diagnostic |
| Grandeur | `power`, `energy`, `volt`, `current`, `freq`, `temp`, `humidity`, `irradiance`, `illuminance`, `pressure`, `air` (qualité de l'air), `soc`, `duration`, `signal`, `mode` |
| Domaine | `elec`, `battery`, `pv`, `inverter`, `charger` (MPPT), `meter`, `load`, `hvac`, `heating`, `water` (eau chaude), `light`, `plug`, `occupancy`, `door`, `button`, `weather`, `safety` (fumée, CO, fuite, gel) |
| Lieu | `outside`, `zone` (pièce) |

Recherche : `Registre::par_etiquettes(&["pv", "power"])` donne toutes les puissances PV,
mesurées ou prévues, sans liste en dur.

### 2.2 Assemblage par home-rules

Module `contrib/home-rules/src/registre.rs`, recalculé à chaque requête depuis le catalogue.

- **Un point par valeur** d'un objet du catalogue. Ne sont pas des points : les valeurs
  ajoutées par le service (`id`, `nom`, `genre`, `disponible`, `age_s`, `lieu`, `etage`),
  l'identité BLE (`name`, `via`, `pid`, `last_seen`), les points d'accès Matter (`*_ep`), les
  redites (`color_temp_mireds`, `ct_*_mireds`, `color_modes`) et les tableaux (`switches`,
  `chargeurs`).
- **Description** : table par famille et clé (nom, type, unité, étiquettes, nature). Une clé
  absente de la table devient un point générique (type déduit de la valeur, sans unité ni
  étiquette). Une moyenne `<clé>_moy_<N>s` reprend la description de sa clé, étiquette `avg`,
  nature `calcul`.
- **Nom** : « nom de l'appareil · libellé » (nom choisi dans `lieux.json` s'il existe) ;
  **lieu** : la zone de l'appareil dans `lieux.json`.
- **Rythme** : Matter `sur_changement` (fraîcheur 3600 s, sans effet) ; BLE périodique 1800 s ;
  sujets MQTT (Victron, Toshiba, chauffe-eau, irradiance, MPPT, objets de daly-bms-server)
  périodiques 120 s. Le catalogue ne date que l'objet : l'âge d'un point est celui de son
  objet.
- **Âge réel des points de daly-bms-server** : il republie chaque seconde son dernier relevé,
  frais ou non, si bien que l'âge MQTT reste proche de zéro. Pour ses points ayant une série,
  la route `valeurs` lit `source_last_update_age_seconds` (`bms_0x01`, `et112_0x08`,
  `tasmota_7`, `shelly`, `ats`, `irradiance`) et retient le plus grand des deux âges, puis requalifie.
  Sans réponse de daly-bms-server, l'âge MQTT est gardé.
- **Source** : service déduit du sujet MQTT (`N/…` venus, `santuario/em/` et
  `santuario/toshiba_rules/` energy-manager, `santuario/toshiba/` toshiba-suzumi-rs,
  `santuario/bms/`, `santuario/grid/`, `santuario/pvinverter/`, `santuario/et112/`,
  `santuario/tasmota/`, `santuario/shelly/`, `santuario/ats/`, `santuario/irradiance/`
  daly-bms-server ; inconnu :
  home-rules, qui lit le sujet). Les agrégats MPPT et les moyennes : home-rules, nature
  `calcul`.
- **Série** (historique de daly-bms-server), déduite du sujet : SmartShunt (`Soc`,
  `Dc/0/Power|Current|Voltage` → `venus_shunt_*`), MultiPlus `IgnoreAcIn1`, irradiance,
  chauffe-eau (`wh_*`), Toshiba (`toshiba_ac_*{zone}`, `toshiba_room_temp_c{zone}`), MPPT
  (`sum(venus_mppt_*{instance=~…})` sur les instances de `[mppt]`). Avec pointeur JSON :
  BMS `santuario/bms/<n>/status#/…` → `bms_*{bms_id="0x0n"}` (SOC, SOH, tension, courant,
  puissance, capacité restante, autonomie, équilibrage, cellules et températures min/max, MOS,
  cycles) ; ET112 `santuario/grid|pvinverter/<n>/venus#/…` → `et112_*{address="0x0n"}`
  (l'indice du sujet est pris pour l'adresse Modbus, ce qui est vrai dans cette
  installation), énergies `et112_energy_import_wh{…} / 1000` en kWh ; bilan
  `santuario/em/solar#/…` → `house_power_w`, `solar_total_w`, `pvinv_power_w`,
  `dc_pv_power_w`, `solar_yield_kwh` ; sans pointeur, `santuario/ats/mode` → `ats_sw_mode`,
  Shelly `santuario/shelly/<id>/power|voltage` → `shelly_power_w|shelly_voltage_v{id}` (sujet
  vidé et pas de série tant que le Shelly ne mesure pas de tension) et
  `santuario/shelly/<id>/ch<n>/power|current|state|energy` →
  `shelly_channel_power_w|shelly_current_a|shelly_output{id,channel}`,
  `shelly_energy_wh{id,channel} / 1000`
  (`santuario/ats/source` n'a pas de série : 0 aucune, 1 source 1, 2 source 2, codage
  différent de `ats_active_source`). Le fichier
  `series.json` du dossier de données en ajoute ou en retire : `{"objet/cle": "série"}`,
  `null` pour retirer (prises Tasmota : `tasmota_power_w{id="…"}`).
- **Commande** : lampe ou prise Matter autorisée par la passerelle (`control`) → propriétaire home-rules,
  `on` (actions `on`, `off`, `toggle`, étiquette `cmd`), `brightness_pct` (`brightness`, %),
  `color_temp_k` (`color_temp`, K) ; `protege` d'après `controle.proteges`. Départ du
  tableau de la liste `proprietaire` → `tasmota:<id>/relais`, `shelly:<id>/canal1_relais` et
  `canal2_relais` (actions `on`, `off`, `cmd`). energy-manager :
  Toshiba `power`, `mode`, `preset` (`cmd`), `target_temp`, `pwr_level` (`sp`) ; chauffe-eau
  `mode` (`cmd`) et `cible_c` (`sp`).

Routes (lecture seule) :

| Route | Paramètres | Réponse |
|---|---|---|
| `GET /api/v1/socle/registre` | `points`, `objet`, `etiquettes` (listes séparées par des virgules ; étiquettes : toutes requises), `format=csv` | registre ; CSV une ligne par point |
| `GET /api/v1/socle/valeurs` | idem | relevé `socle.valeurs/1` ; CSV `point,valeur,unite,qualite,age_s,disponible,ts_ms` |
| `GET /api/v1/socle/export` | filtres, `jour=AAAA-MM-JJ` (jour local) ou `debut`/`fin` (ms Unix, fin exclue), `pas_s` (≥ 10, défaut 60), `format=csv` | points ayant une série : CSV `horodatage,ts_ms,point,valeur,unite` ; JSON `{debut, fin, pas_s, series, erreurs}` |

Limites de l'export : 31 jours, 11 000 valeurs par série (limite de `query_range`), 2 millions
de lignes ; refus en 422 avec le motif. Une série en erreur est listée dans `erreurs` (CSV :
en-tête `x-socle-erreurs`) ; si toutes échouent, 502. Les CSV commencent par une marque UTF-8
pour les tableurs. L'URL de l'historique se règle dans `[socle] historique` (défaut
`http://127.0.0.1:8080`).

---

## 3. Qualité d'une valeur (`socle.valeurs/1`)

| Qualité | Quand | Affichage |
|---|---|---|
| `mesuree` | nature `mesure`, à jour | normal |
| `estimee` | nature `calcul`, à jour | normal, mention « estimée » |
| `prevue` | nature `prevision`, à jour | pointillé |
| `perimee` | source indisponible, ou âge > `fraicheur_s` pour un point périodique ; la dernière valeur est gardée | hachuré gris, avec l'âge |
| `absente` | jamais reçue, ou nulle (moyenne pas encore couverte) ; `valeur` = `null`, ni `ts` ni `age_s` | « — », **jamais zéro** |

« À jour » : source disponible et, pour un point périodique, âge ≤ `fraicheur_s` ; un point
publié au changement n'est jamais jugé sur son âge. `Point::qualifier(age_s, disponible)`
(soit `qualite::qualifier_complet`) applique ce tableau ; un âge négatif, dû à des horloges
décalées, compte pour zéro. Une valeur présente porte `ts` et `age_s` ≥ 0, et `disponible`
quand la passerelle l'annonce.

Tableau de bord de daly-bms-server : il lit `source_last_update_age_seconds` toutes les 15 s
et juge une source périmée au-delà de 120 s (la fraîcheur des objets MQTT du registre). Le
pied du menu donne le nombre de sources à jour, le détail par source au survol ;
l'en-tête de l'ATS porte un badge `mesurée` / `périmée` / `absente` (balise
`data-socle-source="<source>"` dans le gabarit). Batteries, compteurs et prises se lisent dans
l'application de la maison, qui marque elle-même une valeur périmée.

---

## 4. Arbitrage des commandes (`socle.arbitrage/1`)

Plusieurs auteurs proposent une valeur pour un même appareil. Niveaux, du plus fort au plus
faible :

| Rang | Niveau | Auteur aujourd'hui |
|---|---|---|
| 1 | `surete` | gardes d'`energy-manager` : coupure rapide sur décharge, verrou de 1 800 s, DVCC |
| 2 | `manuel` | utilisateur : mode manuel ou suspension d'`energy-manager`, application, page |
| 3 | `delestage` | `energy-manager` : budget de 900 W, démarrages échelonnés |
| 4 | `automatisme` | home-rules, bloc `Decision` (`santuario/home-rules/decision/<appareil>`) |
| 5 | `plan` | planificateur, proposition directe (phase 5 et suivantes) |
| 6 | `regles` | règles intégrées d'`energy-manager` (comportement actuel) |
| 7 | `defaut` | valeur de repli fixe, seulement si l'utilisateur en choisit une |

Un automatisme passe avant le plan : il exprime une intention écrite par l'utilisateur ; le
plan est une proposition d'optimisation. Un automatisme peut aussi lire le plan comme une
entrée (bloc `Plan`, phase 6).

**Calcul** (`Arbitrage::calculer`) :

1. Une proposition échue (`expire_ts` ≤ instant du calcul) est écartée.
2. Tri par niveau, puis de la plus récente à la plus ancienne.
3. `retenue` : la première proposition qui n'est pas en observation.
4. `retenue_si_actif` : la première, observation comprise ; `ecart` = leurs valeurs
   diffèrent. C'est le critère de parité déjà suivi pour la reprise des règles
   d'`energy-manager`.
5. `conflits` : niveaux tenus en même temps par plusieurs auteurs actifs (à niveau égal, la
   plus récente l'emporte).

**Décision de home-rules** (contrat en service, inchangé) → proposition
(`DecisionHomeRules::en_proposition`) : niveau `automatisme`, auteur
`home-rules:<automatisme>`, `observation` tant que `etat` ≠ `actif`, échéance
`ts + 3 × periode_s` (180 s). Le champ facultatif `trace_id` est le seul ajout au contrat de
décision : home-rules le publie (`hr-<ts>-<n>`), nouveau quand la valeur change, repris aux
rappels de la même valeur.

**Statut d'`energy-manager`** (`santuario/toshiba_rules/status`) → propositions, à publier
par `energy-manager` en phase 3 :

| Statut de l'unité | Niveau |
|---|---|
| `mode` = `manual`, ou `suspended` non nul | `manuel` |
| `shed` = vrai | `delestage` |
| `mode` = `auto` | `regles` |
| `mode` = `observe` | `regles`, en observation |

Le propriétaire de l'appareil (registre, `commande.proprietaire`) reste seul à écrire :
`energy-manager` pour le chauffe-eau LG et les Shorai, home-rules pour Matter. En phase 1,
l'arbitrage est seulement **calculé et affiché**, à côté du comportement réel.

---

## 5. Événements (`socle.evenement/1`)

| Champ | Obligatoire | Règle |
|---|---|---|
| `id` | oui | unique pour le service (`<service>-<ts>-<n>`) |
| `ts`, `source` | oui | |
| `type` | oui | `decision`, `commande`, `relecture`, `alarme_declenchee`, `alarme_resolue`, `alarme_acquittee`, `alarme_en_sommeil`, `alarme_reveil`, `changement`, `disponibilite`, `note` |
| `severite` | oui | `info`, `avertissement`, `alarme`, `critique` |
| `appareil` | selon le type | obligatoire pour `decision`, `commande`, `relecture` |
| `point` | non | doit appartenir à `appareil` s'il est donné |
| `message` | oui | 1 à 2 000 caractères, en français |
| `trace` | non | `{id, etape}` (§ 6) |
| `alarme` | pour `alarme_*` seulement | `regle`, `instance`, `etat` (après l'événement), `valeur`, `sommeil_jusqu_ts`, `motif` |
| `changement` | pour `changement` seulement | § 7 |
| `donnees` | non | objet JSON libre (`disponible`, `conforme`, `voulu`, `relu`…) |

### 5.1 Correspondance avec les journaux existants

| Source actuelle | Événement |
|---|---|
| `alert_events` de `daly-bms-server` (`event` = `triggered` ou `cleared`, colonne `acknowledged`) | `alarme_declenchee`, `alarme_resolue`, `alarme_acquittee` ; `severity` `warning` → `avertissement`, `critical` → `critique` (`Severite::depuis_alerte`) ; `rule_id` → `alarme.regle`, étiquettes ou adresse BMS → `alarme.instance` |
| silences du routage des alertes | `alarme_en_sommeil` (fin du silence → `alarme_reveil`) |
| `events` du statut Toshiba d'`energy-manager` (`ts`, `node`, `text`) | `decision` ; `node` → `appareil` `toshiba:<node>` ; écartée si energy-manager a publié la même décision en natif (même appareil, même message, à 5 s près) |
| état de chaque unité dans ce statut (mode, action, échéance, suspension, délestage, texte) | `note` « État de la règle : … » à chaque changement ; `donnees` : état de l'unité, puissance, moyenne 15 min, budget, saison |
| configuration des règles Toshiba (`santuario/toshiba_rules/config`) | `changement` par unité (`toshiba:<node>`) ou pour les réglages communs (`toshiba:budget`), diff champ par champ ; fusionné avec le `changement` natif de daly-bms-server arrivé à 3 s près (auteur et origine du natif, diff déduit) |
| commandes `santuario/toshiba/<node>/command` | `commande` ; déduite (« émetteur non signalé », source `collecteur`) si aucun service ne l'a publiée en natif à 3 s près |
| état relu `santuario/toshiba/<node>/state` | `relecture` de la commande en cours (§ 6) |
| décisions de home-rules (`santuario/home-rules/decision/<appareil>`) | `decision` à chaque changement d'état, de raison ou de valeur |
| journal de home-rules (exécutions, décisions, consignes) | `decision` (bloc `Decision`, table), `commande` (action Matter envoyée), `note` |
| disponibilité des passerelles (`availability`, `online`) | `disponibilite`, `donnees.disponible` |

Le collecteur applique les lignes Toshiba, les décisions de home-rules et la disponibilité des
Shorai ; le journal de home-rules (exécutions, commandes) n'est pas encore collecté. Les
alarmes de daly-bms-server arrivent en événements natifs (ci-dessous) : la ligne
`alert_events` de ce tableau n'a pas d'adaptateur.

**Événements natifs.** daly-bms-server publie un `changement` pour chaque modification des
règles Toshiba faite depuis la page ou l'API (mode, suspension, créneaux, réglages communs ;
`par` : page ou API, adresse du client, navigateur), y compris la levée automatique d'une
suspension échue (`auteur: service`), et une `commande` pour chaque commande envoyée depuis
la page. energy-manager publie, avant chaque commande Toshiba, une `decision` (texte du
journal de ce cycle, entrées dans `donnees`) et la `commande`, avec le même `trace.id`.

daly-bms-server publie aussi les événements d'alarme : `alarme_declenchee` et
`alarme_resolue` à chaque ligne du journal des alertes, `alarme_acquittee`,
`alarme_en_sommeil` et `alarme_reveil` pour les actions de l'opérateur (auteur dans
`donnees.par`) ; `alarme.instance` porte les étiquettes lisibles (`bms_id=0x01`).

home-rules publie un `changement` (`santuario/socle/evenements/home-rules`) pour chaque
création, enregistrement, changement d'état, restauration ou suppression d'un automatisme
(`domaine: automatisme`, versions `v<n>` du journal des versions, `etat_apres`, diff par
feuille JSON, retour : version à restaurer), pour chaque consigne donnée à un bloc de
commande d'un programme en service (curseur, case, liste, champ, table, bouton ; `domaine:
automatisme`, `version_apres` `hr-<ts>-<bloc>`, diff « libellé : avant → après », retour : la
valeur à remettre) et pour chaque modification des lieux (`domaine: lieux`) ; `par` : page,
adresse et navigateur ; rien n'est publié quand le contenu ne change pas.

### 5.2 Cycle de vie d'une alarme (ISA-18.2)

L'AlertEngine a déjà un acquittement par événement (`alert_events.acknowledged`) et des
silences de routage ; le contrat les place dans le cycle de la norme. Un état « hors
service » n'est pas repris : une maintenance est une mise en sommeil avec un motif.

| État \ événement | déclenchée | résolue | acquittée | en sommeil | réveil |
|---|---|---|---|---|---|
| `normale` | active non acquittée | normale | — | en sommeil | — |
| `active_non_acquittee` | (inchangé) | revenue non acquittée | active acquittée | en sommeil | — |
| `active_acquittee` | (inchangé) | normale | — | en sommeil | — |
| `revenue_non_acquittee` | active non acquittée | (inchangé) | normale | en sommeil | — |
| `en_sommeil` | (masquée) | (masquée) | (masquée) | en sommeil | normale, puis réévaluation |

« — » : événement refusé par la validation (`EtatAlarme::apres` rend `None`).

Dans daly-bms-server, l'état est calculé à la demande à partir des alertes déclenchées, du
journal et des silences ; une mise en sommeil est un silence limité à l'alarme, avec une
durée et un motif obligatoire ; une maintenance est un silence sur des étiquettes d'appareil ;
« masquée » reprend les inhibitions du routage (cause racine). Détail et API :
`docs/alertes.md` § 14.11.

---

## 6. Trace de décision (`socle.trace/1`)

Les événements qui portent le même `trace.id` forment la chaîne d'une décision. Étapes, dans
l'ordre : `entrees`, `regle`, `decision`, `arbitrage`, `commande`, `relecture`, `effet`.

- Le **premier émetteur** (la règle ou l'automatisme qui décide) crée l'identifiant
  (`<service>-<ts>-<n>`). Les suivants le reprennent : contrat de décision (`trace_id`),
  proposition d'arbitrage, événements de commande. energy-manager reprend le `trace_id` d'une
  décision de home-rules qu'il applique à une unité Toshiba (source `automatismes` ; celui
  du budget pour un délestage) dans sa `decision` et sa `commande`, pendant 10 min après sa
  première réception ; une correction plus tardive ouvre sa trace `em-…`. Le collecteur range
  la décision de home-rules dans la même trace.
- La **relecture** d'un appareil qui ne connaît pas les traces (firmware Toshiba, Matter) est
  rattachée par le collecteur, qui voit la commande et l'état relu : `relecture` dès que
  l'état relu porte toutes les valeurs commandées, sinon à 35 s avec le dernier état relu.
  `donnees` : `conforme` (la valeur relue est celle qui était commandée), `voulu`, `relu`,
  `delai_ms`. Une commande plus récente sur les mêmes champs remplace la précédente.
- **Assemblage** (`trace::assembler`) : regroupement par identifiant, tri par heure puis par
  étape, bornes `debut_ts` et `fin_ts`.
- **Anomalies** : `relecture_absente` (une commande sans relecture du même point après
  35 s ; le firmware Toshiba relit 0,5 s après l'écriture et toutes les 30 s) et
  `relecture_non_conforme`.

Exemples : `trace-shorai-31-avant-correctif.json` montre l'anomalie `relecture_absente` de
la correction de 16:42:09 UTC le 23/12 (consigne jamais relue, firmware d'avant le
correctif). `trace-shorai-31.json` montre la même correction après le correctif, relue en
0,63 s.

---

## 7. Changements

Un changement est un événement de type `changement` dont le contenu `changement` porte :

| Champ | Règle |
|---|---|
| `domaine` | `automatisme`, `regle_alerte`, `configuration`, `firmware`, `deploiement`, `lieux` |
| `cible` | ce qui change (identifiant d'automatisme, service, unité) |
| `auteur` | `utilisateur`, `ia`, `deploiement`, `service` |
| `par` | précision : modèle IA (`claude-opus-5-5`), script (`tools/ota-deploy.ps1`) |
| `version_avant`, `version_apres` | identifiants de version (version d'automatisme, build firmware) |
| `resume` | une phrase |
| `etat_apres` | `inactif`, `observation` ou `actif` ; obligatoire pour un automatisme ou une règle d'alerte |
| `diff` | au plus 64 Kio |
| `retour` | comment revenir en arrière |

**Garde-fous de l'IA, vérifiés par la validation.** `auteur: ia` désigne un changement fait
par les outils de l'assistant (serveur MCP, assistant intégré). Un tel changement :

- donne le modèle dans `par` ;
- n'a jamais `etat_apres: actif` : l'IA ne crée que des brouillons ;
- ne touche ni au firmware, ni au déploiement, ni à la configuration.

Un déploiement fait avec les scripts du dépôt, avec l'accord de l'utilisateur, a pour
auteur `deploiement`.
