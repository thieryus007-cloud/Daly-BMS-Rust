/**
 * Contrat entre le service `santuario-maison` et son interface : forme de chaque sujet.
 * Source unique : les documents du service ont exactement ces champs (scripts/contrat.mjs).
 *
 * Unités : W, kWh, °C, %, V, A, Hz. Horodatages : ms Unix. `null` = inconnu, affiché « — », jamais 0.
 * Origine et calcul de chaque champ : docs/dashboards/02-donnees.md.
 */

export type Nombre = number | null;
export type Instant = number | null;
export type Qualite = 'mesuree' | 'estimee' | 'prevue' | 'perimee' | 'absente';

/** Forme de chaque sujet du flux direct. */
export interface Sujets {
  registre: Registre;
  points: Record<string, Valeur>;
  synthese: Synthese;
  ruban: Ruban;
  alarmes: Alarmes;
  batteries: Batteries;
  solaire: Solaire;
  clim: Clim;
  eau: Eau;
  reseaux: Reseaux;
  plan: Plan;
  automatismes: Automatisme[];
  musique: Lecteur;
  acces: Acces;
  cameras: Camera[];
  systeme: Systeme;
  meteo: Meteo;
  radars: Radar[];
}
export type Sujet = keyof Sujets;

// ── Points et registre ──────────────────────────────────────────────────────────────────

/** Valeur d'un point (« matter:2/on »). `d` : appareil joignable. */
export interface Valeur { v: number | string | boolean | null; q: Qualite; ts: Instant; d: boolean }

export type Genre =
  | 'lampe' | 'prise' | 'presence' | 'climat' | 'fumee' | 'fuite' | 'air' | 'bouton' | 'mouvement' | 'enceinte'
  | 'clim' | 'eau' | 'batterie' | 'solaire' | 'energie' | 'acces' | 'camera';

export interface Registre { etages: Etage[]; zones: Zone[]; objets: Objet[] }
export interface Etage { id: string; nom: string; niveau: number }
export interface Zone { id: string; nom: string; court: string; etage: string | null; exterieur: boolean }

export interface Objet {
  id: string;                 // « matter:2 »
  nom: string;                // nom choisi par l'utilisateur (registre)
  court: string;              // nom court, pour une tuile (≤ 14 caractères)
  lieu: string | null;        // id de zone
  genre: Genre;
  points: PointDef[];         // vide pour un appareil jamais vu
  protege: boolean;           // jamais d'arrêt depuis l'interface
  intermittent: boolean;      // souvent coupé à l'interrupteur : jamais une anomalie
  masque: boolean;            // caché des écrans, visible dans Appareils
  hors_piece: boolean;        // posé là sans donner la température de la pièce
  page: string | null;        // page existante de l'appareil (« :8092/… », hôte ajouté par la page)
}
export interface PointDef {
  cle: string;                // « on »
  nom: string;                // « Marche »
  type: 'booleen' | 'nombre' | 'enum' | 'texte' | 'objet';
  unite: string | null;
  libelles: Record<string, string> | null; // enum : valeur → libellé
  actions: string[];          // vide : lecture seule
  min: Nombre; max: Nombre;   // bornes d'une commande (curseur), sinon null
  historique: 'serie' | 'evenements' | null;
}

// ── Synthèse ────────────────────────────────────────────────────────────────────────────

export interface Synthese {
  titre: string;              // « Tout va bien. »
  ton: 'calme' | 'attention' | 'critique';
  phrase: string;
  dehors: { temperature_c: Nombre; humidite_pct: Nombre; q: Qualite };
  energie: Energie;
  a_traiter: ATraiter[];      // déjà trié ; l'interface en montre 3
  conseils: Conseil[];        // du plus utile au moins utile ; l’Accueil n’en montre qu’un
  resumes: Record<'securite' | 'confort' | 'lumieres' | 'automatismes', string>;
  pieces: Record<string, Piece>; // par id de zone
  sources: { nom: string; muette_depuis: number }[];
}

export type Usage = 'eau' | 'clim' | 'electro' | 'froid' | 'autres';
export interface Energie {
  q: Qualite;                 // la plus mauvaise des quatre mesures
  soleil_w: Nombre; maison_w: Nombre; batterie_w: Nombre; soc_pct: Nombre; // batterie_w > 0 : charge
  soleil_jour_kwh: Nombre; soleil_prevu_kwh: Nombre;                       // prévu : total attendu ce soir
  maison_jour_kwh: Nombre; charge_jour_kwh: Nombre; decharge_jour_kwh: Nombre;
  pleine_ts: Instant; bas: { soc_pct: number; ts: number } | null;         // d'après le plan, 24 h
  niveau: 'abondante' | 'suffisante' | 'a_economiser' | null; niveau_detail: string;
  flux: { soleil_maison: number; soleil_batterie: number; batterie_maison: number; pertes: number } | null;
  usages: { id: Usage; w: Nombre; jour_kwh: Nombre }[];                    // toujours les 5, ordre fixe
}

export interface ATraiter {
  id: string;                 // stable : « alarme:<regle>:<instance> », « pile:matter:16 »…
  genre: 'alarme' | 'danger' | 'injoignable' | 'pause' | 'pile' | 'reseau' | 'source' | 'derive'; // derive : panne lente ; danger : un détecteur de fumée, de CO ou de fuite
  gravite: 'critique' | 'haute' | 'moyenne' | 'basse';
  titre: string; detail: string; depuis: Instant;
  lien: string | null;        // route de l'interface
  actions: ('acquitter' | 'sommeil' | 'reprendre' | 'normal')[]; // normal : « c'est habituel pour cet appareil »
  alarme: { regle: string; instance: string } | null;
  automatisme: string | null;
  objet: string | null;       // appareil concerné : sa feuille s'ouvre
}
export interface Conseil { genre: 'lave_linge' | 'aerer'; lieu: string | null; titre: string; detail: string; pourquoi: string[]; fin_ts: number }

export interface Piece {
  temperature_c: Nombre; humidite_pct: Nombre; q: Qualite | null;
  presence: boolean | null; dernier_passage: Instant;
  lumiere: 'chaude' | 'froide' | 'eteinte' | null; // null : aucune lampe joignable
  clim: 'chauffe' | 'refroidit' | 'arret' | null;
  icone: string | null; texte: string | null;      // complément de la case (« 94 % », « Prêt »)
  vide: boolean;                                   // aucun appareil : case en filigrane
}

// ── Énergie ─────────────────────────────────────────────────────────────────────────────

/**
 * Au quart d'heure : 48 h passées et 48 h prévues. `ts` = FIN du quart ; une puissance est la moyenne
 * des 15 min qui précèdent (à dessiner à `ts - pas_s * 500`), le SOC est la valeur à `ts`.
 */
export interface Ruban {
  pas_s: number; debut_ts: number;
  passe: { ts: number[]; soleil_w: Nombre[]; soleil_prevu_w: Nombre[]; maison_w: Nombre[]; soc_pct: Nombre[] }; // prevu : annoncé la veille
  futur: { ts: number[]; soleil_w: number[]; soleil_bas_w: number[]; soleil_haut_w: number[]; maison_w: number[]; soc_pct: number[] };
  blocs: Bloc[];
}
export interface Bloc { usage: Usage; debut_ts: number; fin_ts: number; prevu: boolean; noms: string[] } // du plus long au plus court

export interface Batteries {
  soc_pct: Nombre; tension_v: Nombre; courant_a: Nombre; puissance_w: Nombre; q: Qualite;
  autonomie_min: Nombre; capacite_wh: number; reserve_pct: number;
  reelle: Reelle | null;
  packs: Pack[];
}
/** Charge recomptée depuis les courants et la tension de repos ; `marge` en points. */
export interface Reelle { pct: number; marge: number; pleine_ts: Instant }
/** Capacité perdue depuis les premières mesures (jours AAAA-MM-JJ) ; `comparable_des` : pas encore de recul, rien à comparer avant. */
export interface Usure { depuis: string; derniere: string; mesures: number; comparable_des: string | null; perte_pct: Nombre; marge_pct: Nombre; pas_avant: string | null; vers: string | null }
export interface Pack {
  id: number; nom: string; court: string; q: Qualite; ts: Instant;
  capacite_ah: Nombre; reste_ah: Nombre; reste_bms_ah: Nombre; soc_pct: Nombre; soh_pct: Nombre;
  tension_v: Nombre; courant_a: Nombre; puissance_w: Nombre; cycles: Nombre;
  temp_min_c: Nombre; temp_max_c: Nombre; temp_mos_c: Nombre;
  cellules_v: Nombre[]; cellule_min: Nombre; cellule_max: Nombre; ecart_mv: Nombre; // n° de cellule 1-16
  cellules_equilibrees: number[];
  reelle: Reelle | null;
  usure: Usure | null;
  faible: { cellule: number; ecart_mv: number } | null; // cellule la plus basse, d'après ses dix derniers jours
  equilibrage: boolean | null; charge_autorisee: boolean | null; decharge_autorisee: boolean | null;
  alertes: { libelle: string; niveau: number }[];  // signalées par le BMS lui-même
}

export interface Solaire {
  q: Qualite; total_w: Nombre; mppt_w: Nombre; micro_w: Nombre; irradiance_wm2: Nombre;
  jour_kwh: Nombre; prevu_kwh: Nombre; bridees: Nombre;
  demain: { kwh: number; bas_kwh: number; haut_kwh: number } | null;
  chargeurs: Chargeur[];
}
export interface Chargeur {
  id: number; nom: string; crete_w: number; azimut: Nombre; inclinaison: Nombre;
  puissance_w: Nombre; jour_kwh: Nombre; max_jour_w: Nombre; tension_v: Nombre; courant_a: Nombre;
  etat: string; q: Qualite;
}

export interface Reseaux {
  ac1: Onduleur; ac2: Onduleur;
  ats: { source: string | null; defaut: string | null; fermes: [boolean | null, boolean | null]; tensions_v: [Nombre, Nombre]; bascules: [Nombre, Nombre]; q: Qualite };
  compteurs: { id: string; nom: string; puissance_w: Nombre; tension_v: Nombre; courant_a: Nombre; importee_kwh: Nombre; exportee_kwh: Nombre; frequence_hz: Nombre; apparente_va: Nombre; facteur: Nombre; q: Qualite }[];
  departs: { id: string; nom: string; reseau: 1 | 2; puissance_w: Nombre; jour_kwh: Nombre; ferme: boolean | null; q: Qualite; tension_v: Nombre; courant_a: Nombre; apparente_va: Nombre; facteur: Nombre; hier_kwh: Nombre; total_kwh: Nombre }[];
  micro: { en_service: boolean | null; coupee_par: string | null; frequence_hz: Nombre; seuil_hz: Nombre; canaux: { nom: string; puissance_w: Nombre; ferme: boolean | null; tension_v: Nombre; courant_a: Nombre; total_kwh: Nombre }[] };
}
export interface Onduleur { nom: string; puissance_w: Nombre; tension_v: Nombre; courant_a: Nombre; frequence_hz: Nombre; etat: string; defaut: string | null; q: Qualite }

/** Plan de santuario-planificateur (prévision : jamais présentée comme une mesure). `ts` = fin de chaque quart d'heure. */
export interface Plan {
  emis_ts: number;
  ts: number[]; soleil_w: number[]; maison_w: number[]; batterie_w: number[]; soc_pct: number[]; perdu_w: number[]; chauffe_w: number[]; etat: string[];
  chauffe: Creneau[]; lave_linge: CreneauConseille[]; prechauffage: CreneauConseille[];
  resume: { soc_min_pct: number; soc_min_ts: number; perdu_kwh: number; chauffe_kwh: number; cout_eur: number; eur_kwh: Nombre; sous_reserve: boolean };
  jours: { jour: string; soleil_kwh: number; soleil_bas_kwh: number; soleil_haut_kwh: number; maison_kwh: number }[];
}
export interface Creneau { debut_ts: number; fin_ts: number }
export interface CreneauConseille extends Creneau { depart_ts: number; solaire_pct: number; economise_wh: number }

// ── Confort ─────────────────────────────────────────────────────────────────────────────

export interface Clim {
  exterieur_c: Nombre;
  unites: UniteClim[];
  prevues: PiecePrevue[];     // pièces dont la température est prévue, heure par heure sur 24 h
  chauffage: { actuel_kwh: number; kwh: number; batterie_actuelle_kwh: number; batterie_kwh: number; pieces: PieceChauffee[] } | null; // plan simulé, et ce qui est dépensé aujourd'hui
  budget: { puissance_w: Nombre; moyenne_w: Nombre; budget_w: Nombre; depart_sous_w: Nombre; attente_s: Nombre; decision: string | null; saison: boolean | null; q: Qualite };
}
export interface PiecePrevue { lieu: string; points: [ts: number, c: number][]; min: { ts: number; c: number }; max: { ts: number; c: number }; erreur_c: Nombre }
export interface PieceChauffee {
  lieu: string; heures: [ts: number, w: number, occupee: boolean][];
  presence_jours: Nombre;     // jours de présence relevés ; nul : comptée occupée en permanence
  gain_kwh: number; gain_bas_kwh: number; gain_haut_kwh: number;
  ecart_vide_c: Nombre; ecart_bas_c: Nombre; degre_kwh: Nombre; // écart quand la pièce est vide, au plus froid des heures occupées ; kWh par jour d'un degré
}
export interface UniteClim {
  id: string; lieu: string | null; en_ligne: boolean; q: Qualite;
  marche: boolean | null; mode: 'off' | 'heat_cool' | 'cool' | 'heat' | 'dry' | 'fan_only' | null;
  consigne_c: Nombre; unite_c: Nombre; piece_c: Nombre; piece_source: string | null; // capteur de la pièce, sinon sonde de l'unité
  preset: string | null; niveau_pct: Nombre; ventilation: string | null; balayage: string | null; autonettoyage: boolean | null;
  regle: {
    pilotage: 'auto' | 'observation' | 'manuel' | null; texte: string | null; jusqua: string | null; // « 00:00 »
    suspendue: 'next_slot' | 'manual' | null; delestee: boolean; relance_sous_c: Nombre; arret_a_c: Nombre; priorite: Nombre;
  };
}
export interface Eau {
  q: Qualite; temperature_c: Nombre; cible_c: Nombre; mode: 'VACATION' | 'HEAT_PUMP' | 'TURBO' | null;
  puissance_w: Nombre; jour_kwh: Nombre; relais_ferme: boolean | null; lu_ts: Instant; // lu_ts : dernière relecture chez LG
  raison: string | null; soc_min_pct: Nombre; irradiance_min_wm2: Nombre; plafond_c: Nombre;
  repli: boolean;             // energy-manager décide à la place des automatismes
  prochain: Creneau | null;
  garantie: string | null;    // chauffe garantie, même sans assez de soleil : quand, ou ce qui la retient
  manuel: { mode: 'VACATION' | 'HEAT_PUMP' | 'TURBO'; jusqua_ts: number } | null; // mode choisi à la main, devant toute la logique
}

// ── Alarmes, automatismes, musique, accès, caméras, système ─────────────────────────────

export interface Alarmes {
  resume: { a_traiter: number; critiques_a_traiter: number; active_acquittee: number; en_sommeil: number; masquees: number; revenues: number; silences: number };
  liste: Alarme[];
}
export interface Alarme {
  regle: string; instance: string; description: string; gravite: 'critique' | 'haute' | 'moyenne' | 'basse'; origine: string;
  active: boolean; acquittee: boolean; depuis: number;
  mesure: string | null;      // « 84 mV »
  valeur: Nombre; fois: number; // valeur brute ; déclenchements pas encore vus
  sujet: string;              // ce qu'elle concerne : « Batterie 360 Ah », ou les étiquettes amont
  objet: string | null;       // appareil reconnu
  sommeil: { silence: number; jusqu_ms: number; motif: string } | null; masquee_par: string | null;
}

export interface Automatisme {
  id: string; nom: string; phrase: string; description: string; genre: 'graphe' | 'programme'; etat: 'actif' | 'observation' | 'inactif'; // nom et phrase simples ; description de home-rules
  theme: 'musique' | 'climatisation' | 'eau' | 'lumieres' | 'energie' | 'appareils' | 'surveillance';
  prioritaire: boolean; brouillon: boolean; suspendu: string | null; erreur: string | null;
  dernier: Instant; prochain: Instant; // prochain : départ à heure fixe, s'il est en service
  objets: string[]; reglages: boolean; // réglages modifiables par curseur
  sans_geste: boolean; pausable: boolean; pause: string | null; // part d'une présence, d'une heure ou du soleil ; pause permise d'ici, et ce qu'elle change
}

export interface Lecteur {
  etat: 'lecture' | 'pause' | 'arret' | 'absente'; volume: Nombre; volume_max: Nombre;
  titre: { id: number | null; titre: string; artiste: string | null; album: string | null; pochette: boolean; favori: boolean; qualite: string | null } | null; // qualite : « YouTube Music », « FLAC 16/44,1 »
  piste: number | null; a_restaurer: boolean; // rang dans la file, absent hors de la file ; retour possible à ce qui jouait avant
  position_ms: Nombre; position_ts: Instant; duree_ms: Nombre; aleatoire: boolean; repetition: 'non' | 'tout' | 'titre'; // position_ts : heure de position_ms, en lecture seulement
}

export interface Acces {
  porte: { etat: 'injoignable' | 'inconnu' | 'pret'; dernier: Instant };  // porte du garage : position jamais connue
  gache: { etat: 'injoignable' | 'inconnu' | 'pret'; dernier: Instant };
  commande: boolean;          // vrai seulement après le préalable de sécurité (05-cameras-portier.md § 6)
  appel: Appel | null;        // appel au portier en cours ou terminé depuis moins de 10 s (lot 11)
}
export interface Appel { id: number; ts: number; camera: string; nom: string; etat: 'sonne' | 'repondu' | 'ignore' | 'manque'; par: string | null }

export interface Camera {
  id: string; nom: string; lieu: string | null; en_ligne: boolean; image_ts: Instant; coupee: boolean; // `coupee` : l'utilisateur a coupé les caméras
  direct: 'mjpeg' | 'webrtc' | null; ecrans: number; angle: number; portier: boolean; parole: boolean; gache: boolean; // `ecrans` : ceux qui regardent le direct ; `angle` : 0, 45… 315, sens des aiguilles d'une montre
}

export interface Systeme {
  phrase: string;
  pi5: { cpu_pct: Nombre; cpu_c: Nombre; memoire_pct: Nombre; disque_pct: Nombre; nvme_pct: Nombre; charge: number[]; depuis_s: Nombre; q: Qualite };
  services: { nom: string; etat: EtatVie; vu_ts: Instant }[];
  radio: { nom: string; genre: 'matter' | 'thread' | 'ble'; etat: EtatVie; lieu: string | null; detail: string; vu_ts: Instant }[];
  sauvegardes: { monte: boolean; liste: Sauvegarde[]; libre_octets: Nombre } | null; // monte : le NVMe répond ; null : pas de sauvegardes ici
  reseau: AccesReseau | null;
  appareils: AppareilSuivi[]; // ceux qui s'écartent de leur habitude d'abord
}
/** Appareil comparé à lui-même chaque nuit ; `jours` sur `faut` : où en est l'apprentissage. */
export interface AppareilSuivi {
  id: string; genre: 'solaire' | 'froid' | 'talon' | 'chauffage' | 'batterie' | 'capteur' | 'disque'; nom: string; etat: 'normal' | 'derive' | 'apprend' | 'muet';
  mesure: string | null; habitude: string | null; constat: string | null; cause: string | null; action: string | null; depuis_ts: Instant; jours: Nombre; faut: Nombre;
}
/** Accès au Pi5 par appareil connu (ecrans/11-systeme.md § 4) ; `attend` : un choix pas encore appliqué ; `jusqua_ts` : fin de l'essai. */
export interface AccesReseau { marche: boolean; ferme: boolean; jusqua_ts: Instant; essai_expire: boolean; erreur: string | null; attend: boolean; appareils: AppareilReseau[] }
export interface AppareilReseau {
  id: string; nom: string; nomme: boolean; connu: boolean; adresse: string | null; present: boolean; premier_ts: number; dernier_ts: number; refuse_ts: Instant; services: string[];
}
/** `garder` : copies gardées, de 1 à `max` ; `echec` : pourquoi la dernière a échoué ; `copies` : la plus récente d'abord. */
export interface Sauvegarde {
  cle: string; nom: string; contenu: string; quand: string; garder: number; max: number; en_cours: boolean; retard: boolean; echec: string | null;
  copies: { ts: number; octets: number }[];
}
/** `inconnu` : on ne le voit qu'à travers un service muet. */
export type EtatVie = 'repond' | 'muet' | 'inconnu';

// ── Météo ───────────────────────────────────────────────────────────────────────────────

/** Prévisions d'OpenWeatherMap (ecrans/14-meteo.md) ; `estimee` : un modèle, jamais une mesure d'ici. */
export interface Meteo {
  etat: 'ok' | 'attente' | 'sans_cle' | 'sans_position' | 'cle_refusee' | 'muette'; q: Qualite; ts: Instant; phrase: string | null; // `ts` : dernière réponse
  maintenant: {
    temperature_c: Nombre; ressenti_c: Nombre; humidite_pct: Nombre; rosee_c: Nombre; pression_hpa: Nombre; vent_kmh: Nombre; rafale_kmh: Nombre; vent_deg: Nombre;
    nuages_pct: Nombre; uv: Nombre; visibilite_m: Nombre; pluie_mm_h: Nombre; ciel: Ciel; texte: string; nuit: boolean; lever_ts: Instant; coucher_ts: Instant;
  } | null;
  pas_h: number; heures: MeteoHeure[]; jours: MeteoJour[];                 // pas_h : 1, ou 3 avec la formule gratuite
  alertes: { titre: string; emetteur: string; debut_ts: number; fin_ts: number; texte: string }[];
}

// ── Radars de présence (ecrans/15-presence.md) ──────────────────────────────────────────

/** Repère de la pièce vue de dessus, en mètres : `u` vers la droite, `v` vers le bas, `h` au-dessus du sol. */
export interface CibleRadar { id: number; u: number; v: number; h: number; vu: number; vv: number; dedans: boolean } // `dedans` faux : derrière un mur, jamais comptée
export interface PieceRadar { largeur_m: number; longueur_m: number; hauteur_m: number; radar_h_m: number; decalage_m: number; mur: boolean }
export interface ZoneRadar { active: boolean; u1: number; v1: number; u2: number; v2: number }
export interface Radar {
  id: string; nom: string; modele: string; lieu: string | null;              // « 6001a-01 » ; l'objet du registre est « radar:6001a-01 »
  etat: 'attente' | 'direct' | 'muet' | 'fige'; depuis: Instant;              // fige : la carte répond, le radar ne mesure plus
  presence: boolean | null; personnes: Nombre; presence_ts: Instant;          // null : on ne sait pas, ce n'est jamais « personne »
  cibles: CibleRadar[]; piece: PieceRadar | null; radar: number[] | null; quarts: number;
  portee_m: Nombre; zones: ZoneRadar[]; genre_zone: 'surveillee' | 'ignoree'; absence_s: number;
  sante: { version: string | null; trames_s: Nombre; rssi_dbm: Nombre; allume_ts: Instant; recuperations: Nombre };
}
/** Réglages lus dans la carte, avec leurs bornes ; `relu` : ce que le radar dit appliquer. */
export interface ReglageRadar { cle: string; nom: string; aide: string; unite: string | null; min: number; max: number; pas: number; avance: boolean; valeur: Nombre; relu: Nombre }
export interface ReglagesRadar { adresse: string; reglages: ReglageRadar[]; zones: ZoneRadar[]; genre_zone: Radar['genre_zone']; piece: PieceRadar | null; memoire_o: Nombre; cote_max_m: number; hauteur_max_m: number }
export interface EssaiRadar { modele: string; version: string | null; nom: string; piece: PieceRadar | null; personnes: Nombre; deja: string | null }

export type Ciel = 'clair' | 'eclaircies' | 'couvert' | 'brume' | 'bruine' | 'pluie' | 'neige' | 'orage';
export interface MeteoHeure { ts: number; temperature_c: Nombre; pluie_pct: Nombre; pluie_mm: Nombre; vent_kmh: Nombre; ciel: Ciel; nuit: boolean } // début de l'heure
export interface MeteoJour { jour: string; min_c: Nombre; max_c: Nombre; pluie_pct: Nombre; pluie_mm: Nombre; vent_kmh: Nombre; ciel: Ciel; texte: string }

// ── Réponses des autres routes (01-architecture.md § 9 à 11) ────────────────────────────

/** Clés de `valeurs` : 02-donnees.md § 7 (« pv_kwh », « obj:matter:3_kwh »…). */
export interface JourEnergie { jour: string; complet: boolean; valeurs: Record<string, Nombre> }
export interface MoisEnergie { mois: string; jours: number; jours_du_mois: number; valeurs: Record<string, Nombre> }

/** Un réglage d'un programme : curseur ou case à cocher (ecrans/09-automatismes.md § 4). */
export interface Reglage {
  bloc: string; libelle: string; genre: 'curseur' | 'case'; valeur: number | boolean;
  cle: 'turbo_haut' | 'turbo_bas' | 'budget' | 'depart' | 'priorite' | null; // réglages qui dépendent l'un de l'autre
  min: Nombre; max: Nombre; pas: Nombre; unite: string | null;
}
export interface EntreeJournal { ts: number; texte: string; actions: string[]; erreur: string | null; nombre: number; sans_effet: boolean } // `nombre` évaluations sans effet, réunies

/** Bibliothèque de musique, lue à la demande (ecrans/08-musique.md § 4). */
export interface ListesMusique { auto: { cle: string; nom: string; contenu: string; titres: number }[]; listes: { id: number; nom: string; titres: number }[] }
export interface Album { id: number; album: string; artiste: string | null; titres: number; pochette_de: number | null }
export interface TitreEcoute { titre_id: number; titre: string; artiste: string | null; debut_ts: Instant }

/** Chaîne de décision mise en phrases (ecrans/06-appareils.md § 5). */
export interface Pourquoi {
  objet: string; instant: number; question: string;
  etapes: { ts: Instant; icone: string; texte: string }[]; // de la plus ancienne à la plus récente
  note: string | null;                                     // ce que la maison ne sait pas dire
}
export interface Evenement {
  id: string; ts: number; type: string; gravite: 'critique' | 'haute' | 'moyenne' | 'basse' | 'info';
  objet: string | null; texte: string; par: string | null; // par : « page Toshiba, Safari (macOS) »
  duree_ms: Nombre;           // d'une alarme terminée
}
export interface EtatService {
  service: string; commit: string; demarre_ts: number; commandes: boolean; pages: number;
  sources: { nom: string; etat: 'ok' | 'lente' | 'muette'; age_s: Nombre; latence_ms: Nombre; echecs: number }[];
}

// ── Messages du flux et des commandes ───────────────────────────────────────────────────

export interface Enveloppe<S extends Sujet = Sujet> { sujet: S; ts?: number; donnees: Sujets[S] }
export interface Bonjour { id: number; version: string; ts: number; commandes: boolean } // commandes : en service

export interface Commande { objet: string; cle: string; valeur: number | string | boolean | Record<string, unknown>; id_client: string }
export interface Suivi {
  id: number; id_client: string; objet: string; cle: string;
  etat: 'envoyee' | 'confirmee' | 'refusee' | 'sans_confirmation';
  message: string | null; delai_ms: Nombre; relu: number | string | boolean | null;
}
/** Une ligne du journal des commandes. */
export interface CommandeFaite {
  id: number; ts: number; objet: string; cle: string; valeur: unknown; par: string;
  etat: Suivi['etat']; message: string | null; delai_ms: Nombre;
}
