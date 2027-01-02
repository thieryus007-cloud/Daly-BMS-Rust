# santuario-planificateur

Prévision solaire et de consommation, puis plan énergie sur 48 h. Ce service correspond aux
phases 4 et 5 du plan `docs/PLAN-socle-supervision.md`.

Le plan tourne **en ombre** : il est calculé et publié, mais aucune commande n'est envoyée
et aucun appareil n'est piloté. Le service lit l'historique de daly-bms-server et la météo
d'Open-Meteo. Il publie sur le broker du Pi5 et sert une API locale en lecture seule.

## Cycle

Le cycle tourne à chaque quart d'heure, 75 s après la fin du quart.

1. **Collecte.** Il lit les quarts d'heure écoulés depuis daly-bms-server (PromQL
   `avg_over_time(…[15m])`) :
   - production de chaque champ PV ;
   - consommation totale ;
   - charges pilotées (chauffe-eau, Shorai) ;
   - SOC.

   Au premier démarrage, il reprend jusqu'à 8 jours d'historique.
2. **Météo.** Il demande à Open-Meteo les quarts d'heure de rayonnement global, direct et
   diffus, de température et de vent, sur 7 jours passés au démarrage puis sur 1 jour, et sur
   3 jours à venir. La prévision est la moyenne de plusieurs modèles météo (`[sources] modeles`).
   Toutes les trois heures, il lit aussi le rayonnement vu par satellite : c'est lui, et non celui
   des modèles, qui sert au recalage des panneaux et aux comptes rendus d'ombre.
3. **Prévision 48 h.** Il calcule pour chaque série les quantiles P10, P50 et P90 :
   - **PV, par champ.** Le soleil est placé avec l'algorithme NOAA. Le rayonnement est
     transposé sur le plan du champ (modèle Hay-Davies, albédo 0,2), puis corrigé en
     température de cellule (α 0,004/°C). Un coefficient `k` est recalé par moindres carrés
     robustes, sur les quarts d'heure où le SOC est sous 95 %, car au-dessus les chargeurs
     peuvent brider.
     - L'orientation est d'abord 30° plein sud.
     - À partir de 48 quarts d'heure de jour exploitables, elle est estimée sur une grille si elle
       réduit l'écart de plus de 10 %.
     - Elle peut aussi être saisie dans la configuration.
     - **Masque d'horizon**, appris par champ. Il tient compte du relief, qui cache le
       soleil d'hiver avant 10:30-11:00 et après 15:00-15:30.
       - Une case de position du soleil (azimut 5°, hauteur 2°) passe à l'ombre quand le réel y
         reste plus près du diffus seul que du modèle complet, au moins deux jours et deux fois
         plus souvent qu'au soleil. Elle passe au soleil, vue ainsi deux fois, plus souvent
         qu'à l'ombre. Sinon, elle garde son état d'une nuit à l'autre : le masque suit la
         course du soleil au fil des saisons.
       - Derrière une montagne, le soleil caché l'après-midi le reste jusqu'au coucher, et
         celui caché le matin l'était depuis le lever. Une case à l'ombre cache donc aussi les
         positions plus basses et plus loin du sud, du même côté, sur 30° d'azimut. Les cases
         vues au soleil font exception.
       - Soleil caché : diffus du ciel seul, multiplié par un facteur appris (médiane du réel
         sur le diffus modélisé, entre 0,2 et 1,5), puisque le relief cache aussi une part du
         ciel.
       - `k` est recalé sur les quarts d'heure au soleil. Le masque sert au recalage, à la
         prévision et au potentiel du compte rendu d'ombre.
   - **Consommation.**
     - Le talon non pilotable suit un profil par quart d'heure local, distinct selon le jour
       de la semaine quand l'historique le permet.
     - Les charges pilotées suivent leur propre profil.
     - Celui du Shorai est corrigé par les degrés-heures prévus.
   - **Batteries** (`[[packs]]`, `src/jauge.rs`). Charge réelle de chaque pack, entre deux bornes qui avancent avec les
     ampères-heures et s'écartent avec le temps. Deux repères les resserrent : la pleine charge (cellule à 3,45 V, courant
     presque nul, une demi-heure) et la marche de tension des cellules LFP au repos (3,29 → 3,32 V vers deux tiers de
     charge, `marche_pct` mesuré pour chaque pack). Sur 461 pleines charges de mai à décembre 2026, le compte tombe à un
     point près (médiane). Il ne remplace pas le SOC du SmartShunt dans le plan ni dans les règles.
   - **Pièces** (`[[pieces]]`, un capteur Matter chacune). La température suit le dehors et le
     soleil, lissés sur douze heures, avec un écart constant ; les trois nombres sont appris chaque
     nuit sur l'historique du capteur. La prévision part de la dernière mesure. Son erreur annoncée
     est mesurée en refaisant des prévisions à 24 h sur les jours passés, sans les avoir vus : rien
     n'est annoncé avant cinq jours de mesures, ni quand le capteur se tait depuis trois heures.
     Le modèle suppose un chauffage comme les jours précédents : il n'en voit pas l'effet tant que
     la puissance des Shorai reste constante (effet mesuré à part, voir le plan de chauffage).
   - **Bandes.** Celle du PV vient du désaccord des modèles météo sur le rayonnement du jour :
     étroite quand ils s'accordent, large quand ils divergent. Elle vaut pour l'énergie du jour :
     un quart d'heure isolé peut en sortir quand des nuages passent. Sans au moins deux modèles,
     elle vient des écarts passés entre la prévision de la veille et le réel, ou des écarts du
     modèle sur l'historique. Les bandes de consommation viennent des profils.
4. **Plan 48 h.** C'est une programmation dynamique sur le SOC (pas de 0,5 %) et sur les
   quarts de chauffe déjà faits.
   - Il place la chauffe du chauffe-eau dans sa fenêtre de la journée. Chaque démarrage
     coûte 0,10 € dans l'optimisation, sans entrer dans les coûts affichés. Entre des
     placements de coût voisin, la chauffe reste donc d'un seul tenant. Une chauffe en
     cours au moment du calcul n'est pas comptée comme un démarrage.
   - Un quart de chauffe n'est placé que là où la règle du chauffe-eau d'energy-manager
     l'autoriserait : SOC prévu au moins au SOC minimum de la règle, irradiance du site au
     moins à son irradiance minimale (champ le moins incliné, masque d'horizon compris), et PV
     qui couvre la chauffe (décharge d'au plus `chauffe_decharge_max_w`). Les deux seuils
     viennent des curseurs de home-rules, document retenu `chauffe_seuils_sujet`
     (`santuario/em/water_heater/seuils`), lu à chaque connexion au broker ; à défaut, ceux de
     la configuration. Un jour peut rester sans chauffe.
   - Il respecte la réserve et vise un SOC du soir.
   - Il valorise l'énergie à 0,40 €/kWh, une usure batterie à 0,03 €/kWh et l'écrêtage.
   - Puissance et énergie d'une chauffe sont apprises sur l'historique, sauf si elles sont saisies
     dans la configuration. L'énergie est la médiane des jours de vraie chauffe (2 kWh au moins) des
     14 derniers jours ; sans aucun, celle apprise auparavant, sinon 3,5 kWh. Les jours sans chauffe
     ne comptent pas : ils ne disent rien du besoin.
   - La chauffe garantie d'energy-manager (jusqu'à 5 % de batterie, tous les deux jours au plus)
     n'est pas dans le plan : le SOC prévu ne la compte pas à l'avance.
   - **Lave-linge** (cycle lancé à la main) : hors de l'optimisation. Le cycle de la
     configuration (`lave_linge_profil_w`, puissance de chaque quart d'heure depuis le départ)
     est rejoué sur le plan obtenu, chauffe-eau compris, à chaque départ possible de la
     journée (de `lave_linge_debut_h`, cycle fini à `lave_linge_fin_h`). La fenêtre conseillée
     part du départ le moins cher et garde les départs voisins à moins de
     `lave_linge_marge_eur` de plus. Elle donne aussi la part du cycle couverte par le PV en
     surplus et l'écrêtage évité. Une fenêtre par jour local.
   - **Shorai** (préchauffage avant la fin du soleil) : hors de l'optimisation. La puissance
     ajoutée par le préchauffage (`shorai_prechauffage_w`, pendant
     `shorai_prechauffage_quarts`) est rejouée de même, du début possible
     (`shorai_debut_h`) à la fin au plus tard (`shorai_fin_h`). Est retenu le plus tard des
     préchauffages couverts au moins à `shorai_solaire_min_pct` par le PV en surplus et
     n'ajoutant pas plus de `shorai_cout_max_eur` au plan (0 : PV sinon écrêté, ou surplus
     dont la batterie n'a pas besoin pour le SOC visé du soir). Au plus un par jour local.
5. **Publication.** Messages retenus, QoS 1 :
   - `santuario/plan/prevision` (schéma `santuario.prevision/1`) ;
   - `santuario/plan/energie` (schéma `santuario.plan/1`, `mode = "ombre"`) ;
   - `santuario/plan/chauffe-eau` (schéma `santuario.plan.appareil/1`) : créneaux de chauffe.
     Un jour dont la chauffe ne peut pas être finie dans le plan n'a qu'un créneau
     `libre: true` (puissance 0), du début de la fenêtre (ou de l'heure du plan) à l'échéance :
     la règle seule y décide, la prévision ne bloque donc jamais une chauffe que la règle
     admettrait ;
   - `santuario/plan/lave-linge` (même schéma, `nature = "depart"`) : fenêtres de départ
     conseillées, avec meilleur départ (`depart_ts`), coût ajouté, part solaire, énergie et
     durée du cycle ;
   - `santuario/plan/shorai` (même schéma, `nature = "prechauffage"`) : créneaux de
     préchauffage, avec puissance ajoutée, coût, part solaire, écrêtage évité et durée
     (`duree_s`) ; publié aussi sans créneau.

   Les plans d'appareil sont lus par le bloc `Plan` de home-rules.
6. **21:00 locale.** La prévision et le plan du lendemain sont archivés. C'est la
   « prévision de la veille », la seule utilisée pour noter la qualité.

**Travail de nuit** (une fois par jour, à partir de 01:00 locale) :
- note de la veille : erreur absolue moyenne et biais, en W, pour le PV total, chaque champ
  et la consommation ;
- compte rendu d'ombre ;
- recalage des modèles et des profils ;
- purge au-delà de la rétention ;
- surveillance de la veille (ci-dessous), reprise au cycle suivant, jusqu'à 6:00, si une source n'a pas répondu.

**Surveillance** (`src/surveillance.rs`). Un nombre par jour et par appareil, gardé sans limite dans la table `jour`, puis
comparé aux jours d'avant (`src/derives.rs`). L'écart compte s'il dépasse le seuil du genre et trois fois ce qui varie
d'habitude. Rien n'est jugé avant huit à dix jours de mesures.

| Suivi | Nombre du jour | Écart qui compte |
|---|---|---|
| Chaînes solaires d'un même toit (`groupe`) | production rapportée à celle des autres, jours ensoleillés, batterie non pleine | −8 % |
| Autres champs solaires | watts par W/m² reçu (satellite, horizon appris), jours ensoleillés | −20 % |
| Réfrigérateurs et congélateurs (`[surveillance] froids`) | kWh de leur prise Matter | +25 % ou −50 % |
| Consommation de la nuit | médiane de 1:00 à 5:00, hors charges pilotées | +30 % |
| Pièces chauffées (`clim`) | degrés que le dehors et le soleil n'expliquent pas | −1,5 °C |
| Cellules des batteries | écart à la médiane du pack, sur le palier de tension | ±8 mV |
| Capteurs des pièces | relevés reçus | −60 % |
| Disques (`[surveillance] disques`) | taux d'occupation | plein dans moins de 45 jours |

Un jour est ensoleillé s'il donne au moins 65 % du meilleur des 45 derniers : par temps couvert, une chaîne saine s'écarte
de ses jumelles de 10 à 25 %.

**Usure des batteries** (`src/usure.rs`). Ampères-heures entre une pleine charge et la marche de tension qui suit (3,303 V au
repos), quand la décharge la franchit en cinq jours au plus. Cette distance diminue avec le lithium perdu. Mesurée en octobre
et en décembre 2026, elle se répète à 1,5 point de la capacité près. L'usure se compte depuis ces premières mesures, celle
de la batterie neuve n'étant pas connue ; elle est annoncée quand six mois séparent deux périodes, et la date de
remplacement (30 % perdus) quand elle dépasse la marge.

Le compte rendu d'ombre rejoue la journée écoulée avec le même modèle de batterie et compare
trois coûts :
- le réel, avec la chauffe effectivement faite ;
- le plan publié la veille ;
- le meilleur plan possible, connaissant la journée.

Chaque quart d'heure y est jugé avec les seuils de la règle du chauffe-eau en vigueur à son
début : chaque document de seuils reçu est gardé avec son heure (table `seuils` de la base,
une ligne par changement, jamais purgée). Avant le premier document daté, le jour est jugé sans
seuils. Le compte rendu liste les seuils qui ont jugé le jour (`seuils_chauffe`, vide : sans
seuils).

Le PV potentiel est le réel. Quand le SOC dépassait le seuil de bridage, c'est le modèle
appliqué à la météo observée.

**Plan de chauffage, en simulation** (`src/chauffage.rs`). Rien n'est commandé ni publié.

- **Effet.** La température de chaque pièce chauffée est expliquée par le dehors, le soleil (lissés sur 12 h) et la
  puissance de l'unité extérieure (lissée sur 24 h). Mesuré du 10/12/2026 au 2/1/2027 sur 506 h : 490 W tenus réchauffent
  la chambre 1 de 3,0 °C ± 0,6 et la chambre 2 de 3,2 °C ± 0,8 (`effet`). Refait chaque nuit sur la base du service, il
  remplace cette mesure quand il est plus sûr ; il lui faut quatorze jours où la puissance varie.
- **Présence** (`presence`, objet de home-rules). Une heure est occupée si quelqu'un y a été vu au moins un jour sur deux.
  Avant trois jours de relevés, la pièce compte comme occupée jour et nuit. Un détecteur de mouvement ne voit pas un
  dormeur immobile.
- **Plan.** Par pièce, les puissances des 24 heures à venir qui donnent la même température moyenne aux heures occupées avec
  le moins d'énergie, le soleil en surplus d'abord. Paliers de l'unité extérieure : 0, 255, 490 et 850 W, sous son budget de
  900 W, partagés également entre les pièces chauffées (leurs puissances ne sont pas mesurées à part).
- **Gain.** Calculé pour une inertie de 24 h ; la fourchette va de 12 à 48 h. Un degré tenu toute la journée vaut environ
  2 kWh par jour et par pièce.

## API (boucle locale, `127.0.0.1:8096`)

home-rules la relaie sous `/api/v1/plan/{nom}` pour la page Énergie, et santuario-mcp la lit
avec les outils `prevision` et `plan_energie`.

- `GET /api/v1/plan/etat` :
  - version et heures de collecte, de météo, de prévision, de plan et de recalage ;
  - modèles PV (`k`, orientation et sa source, points, erreur relative ; horizon : hauteur
    sous laquelle le soleil est caché par azimut, cases jugées au dernier recalage, facteur
    du diffus) ;
  - chauffe-eau appris ;
  - seuils de la règle du chauffe-eau en service (`seuils_chauffe` : SOC, irradiance, source
    `home-rules` ou `configuration`, heure de réception, dernier refus) ;
  - dernier quart d'heure vu par satellite, et désaccord des modèles météo par jour (%) ;
  - nombre de jours de prévision de la veille ;
  - dernière erreur.
- `GET /api/v1/plan/prevision?passe_h=` : prévision à venir (bandes, séries, température) et,
  sur `passe_h` heures (336 au plus), réel et prévision de la veille. `batteries` : charge recomptée et affichée de chaque pack et de l'ensemble, usure et cellule la plus basse. `derives` : résultat de la dernière surveillance. `chauffage` : plan de chauffage simulé. `pieces` : température de
  chaque pièce heure par heure sur 24 h, marge, plus froid, plus chaud, erreur à 24 h et erreur de
  « comme hier ».
- `GET /api/v1/plan/energie` : plan en cours, quart d'heure par quart d'heure (PV,
  consommation, chauffe, batterie, SOC, écrêtage, état), résumé, hypothèses, fenêtres de
  départ du lave-linge (`lave_linge`), préchauffages des Shorai (`shorai`), seuils du
  chauffe-eau (`seuils_chauffe`) et fenêtres libres (`chauffe_libre`).
- `GET /api/v1/plan/qualite?jours=` : notes quotidiennes.
- `GET /api/v1/plan/et-si?panneaux_kwc=&batterie_ah=&consommation_pct=&chauffe_h=` (`src/et_si.rs`) : les douze
  derniers mois refaits quart d'heure par quart d'heure avec l'installation et la consommation d'aujourd'hui
  (`base`), puis avec l'essai. Météo d'archive d'Open-Meteo relue tous les trente jours ; production ramenée à celle
  relevée (`calage`). Panneaux neufs : `[et_si]`, même rendement par kWc que le champ de référence.
- `GET /api/v1/plan/ombre?jours=` : comptes rendus d'ombre, et plan du jour face à la chauffe
  et au SOC réels.

## Configuration

Partir de `config.example.toml`. La latitude et la longitude du lieu sont celles de
`[energy_manager.open_meteo]` dans `/etc/daly-bms/config.toml`. Elles ne s'écrivent que sur
le Pi5, jamais dans le dépôt. Le fichier installé est lisible par le seul groupe du service
(mode 640).

Les séries non listées ne sont pas prévues : la MPPT 289 (150/35 sans panneaux) et le PV du
DEYE (`pvinv_power_w`), où rien n'est raccordé. Le DEYE reste compté dans la consommation,
pour quelques watts, en prévision du jour où des panneaux y seront branchés.

## Installation (Pi5)

```sh
cargo test --release             # tests unitaires
cargo build --release            # binaire target/release/santuario-planificateur
sudo install -m 755 target/release/santuario-planificateur /usr/local/bin/
sudo install -m 644 santuario-planificateur.sysusers /usr/lib/sysusers.d/santuario-planificateur.conf
sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-planificateur
# config.example.toml complété de la position du lieu :
sudo install -m 640 -g santuario-planificateur config.toml /etc/santuario-planificateur/config.toml
sudo install -m 644 santuario-planificateur.service /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now santuario-planificateur
```

Pour revenir en arrière : `sudo systemctl disable --now santuario-planificateur`. Aucun
service n'en dépend pour fonctionner. La page Énergie et les outils MCP indiquent alors que
le planificateur est injoignable.

Rejeu du modèle PV sans et avec masque d'horizon, sur une **copie** de la base (rien n'est
écrit). Chaque jour est jugé par un apprentissage qui l'exclut, puis le modèle est appris sur
tous les jours, comme en service. Le rejeu affiche par champ, par tranche horaire et par
demi-heure le réel, le modèle sans masque et le modèle avec masque :

```sh
PLANIF_CONFIG=copie-config.toml PLANIF_BASE=copie.sqlite \
  cargo test --release -- --ignored rejeu --nocapture
```

Le `client_id` MQTT est propre au planificateur. Une instance d'essai en prend un autre, et
la faire pointer sur un port fermé l'empêche de publier sur le broker de production.
