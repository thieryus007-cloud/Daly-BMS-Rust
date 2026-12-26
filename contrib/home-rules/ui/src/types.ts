// Types de l'API du service home-rules (voir src/api.rs et src/runtime.rs du service).

export type EtatAut = 'inactif' | 'observation' | 'actif';
export type ModeExecution = 'file' | 'unique' | 'redemarrer';

export type Declencheur =
  | { type: 'evenement'; objet: string; canal?: number; bouton?: number; geste?: string; evenements?: string[] }
  | {
      type: 'etat';
      objet: string;
      cle?: string;
      egal?: unknown;
      au_dessus?: number;
      en_dessous?: number;
      pendant_s?: number;
    }
  | { type: 'heure'; a: string; jours?: number[] }
  | { type: 'soleil'; evenement: 'lever' | 'coucher'; decalage_min?: number }
  | { type: 'intervalle'; secondes: number };

export type CasTest = { nom: string; entree: Record<string, unknown>; attendu: Record<string, unknown> };

export type Meta = {
  id: string;
  nom: string;
  description?: string;
  etat?: EtatAut;
  execution?: ModeExecution;
  objets?: Record<string, string>;
  declencheurs?: Declencheur[];
  tests?: CasTest[];
  /** Règle d'énergie importante : confirmation avant tout changement, alertes Telegram. */
  prioritaire?: boolean;
  /** Brouillon rédigé par l'IA (santuario-mcp). */
  brouillon?: Brouillon;
};

/** Origine d'un automatisme rédigé par l'IA : gardée avec chaque version. */
export type Brouillon = { auteur: string; demande: string; explication: string; cree_ms: number };

/** Changement d'une décision ou d'un document publié dans un rejeu de programme. */
export type ChangementRejeu = { quand: string; ts: number; valeur: unknown; raison?: string | null; valeur_changee?: boolean };

/** Rejeu d'un graphe ou d'un programme sur les derniers jours (`POST /api/rejeu`). */
export type ResultatRejeu = {
  automatisme: { id: string; nom: string };
  /** « programme » : rejeu d'un programme Logic-Mesh (horloge virtuelle). */
  genre?: 'programme';
  periode: { debut: number; fin: number; texte: string; jours: number };
  pas_s: number;
  evaluations?: number;
  declenchements?: Record<string, number>;
  erreurs?: { total: number; premieres: string[] };
  decisions?: Record<string, { changements: number; liste: ChangementRejeu[]; liste_tronquee: boolean }>;
  publications?: Record<string, { changements: number; liste: ChangementRejeu[]; liste_tronquee: boolean }>;
  tables?: { journalisees: number; erreurs: { total: number; premieres: string[] } };
  duree_calcul_s?: number;
  actions: {
    total: number;
    envoyees: number;
    refusees: number;
    par_objet: Record<string, Record<string, number>>;
    max_par_heure?: { heure: string; actions: number } | null;
    par_jour?: { jour: string; actions: number; evaluations: number }[];
    liste: { quand: string; objet: string; objet_id: string; action: string; decision: string; declencheur?: string }[];
    liste_tronquee: boolean;
  };
  notifications: { total: number; exemples: string[] };
  suspension?: { quand: string; raison: string } | null;
  couverture: { role: string; objet: string; source: string; changements: number; remarque?: string }[];
  objets_partages: { id: string; nom: string; etat: string; prioritaire: boolean; objets: string[] }[];
  avertissements: string[];
};

export type Noeud = {
  id: string;
  type?: string;
  name: string;
  description?: string;
  position: { x: number; y: number };
  content?: any;
};

export type Arete = {
  id: string;
  sourceId: string;
  targetId: string;
  sourceHandle?: string | null;
  targetHandle?: string | null;
  type?: string;
};

/** Broche d'un bloc Logic-Mesh : valeur fixe ou reçue par un lien. */
export type Broche = { value?: unknown; isConnected?: boolean };

export type BlocLm = {
  name: string;
  lib: string;
  ver?: string;
  label?: string;
  inputs?: Record<string, Broche>;
  outputs?: Record<string, Broche>;
  [cle: string]: unknown;
};

export type LienLm = {
  id?: string;
  sourceBlockUuid: string;
  targetBlockUuid: string;
  sourceBlockPinName: string;
  targetBlockPinName: string;
};

/** Programme Logic-Mesh (format du moteur, version 1). */
export type ProgrammeLm = {
  version: number;
  name?: string;
  description?: string;
  blocks: Record<string, BlocLm>;
  links: Record<string, LienLm>;
};

/** Le fichier d'un automatisme : graphe JDM (`nodes`, `edges`) ou programme Logic-Mesh
 *  (`programme`, sans `nodes` ni `edges`), + clé `santuario`. */
export type Contenu = {
  santuario: Meta;
  nodes: Noeud[];
  edges: Arete[];
  programme?: ProgrammeLm;
  [cle: string]: unknown;
};

export type FicheAut = {
  id: string;
  nom: string;
  description: string | null;
  etat: EtatAut;
  execution: ModeExecution;
  objets: Record<string, string>;
  declencheurs: Declencheur[];
  tests: number;
  suspendu: string | null;
  dernier_ms: number | null;
  derniere_erreur: string | null;
  evaluations: number;
  minuteries: { id: string; echeance_ms: number }[];
  genre?: 'graphe' | 'programme';
  /** Programme : chargé sur le moteur Logic-Mesh. */
  charge?: boolean;
  prioritaire?: boolean;
  brouillon?: Brouillon | null;
  /** Brouillon de l'IA en observation : verdict tiré de son journal depuis sa création. */
  observation?: ObservationBrouillon | null;
};

export type ObservationBrouillon = {
  verdict: 'pret' | 'a_observer' | 'a_revoir';
  raison: string;
  evaluations: number;
  derniere_ms: number | null;
};

export type ListeAut = { automatismes: FicheAut[]; erreurs: { fichier: string; erreur: string }[] };

export type Objet = {
  id: string;
  /** Nom affiché : le nom choisi s'il y en a un, sinon celui de la passerelle (`nom_source`). */
  nom: string;
  nom_source?: string;
  genre: string;
  genres: string[];
  source: string;
  commandable: boolean;
  protege: boolean;
  molette: boolean;
  etat: Record<string, any>;
};

export type Etage = { id: string; nom: string; niveau: number; icone?: string };
export type Zone = { id: string; nom: string; genre: 'piece' | 'exterieur'; etage?: string; icone?: string };
/** `noms` : nom choisi pour un appareil (objet → nom), à la place de celui de sa passerelle. */
export type Lieux = {
  etages: Etage[];
  zones: Zone[];
  affectations: Record<string, string>;
  noms?: Record<string, string>;
  /** Prises non essentielles (délestage, marche sur surplus solaire). */
  non_essentiels?: string[];
};

/** Besoin de la pré-liste (GET /api/besoins), calculé en direct par le service. */
export type EtatBesoin = 'possible' | 'a_preciser' | 'en_observation' | 'en_essai' | 'bloque';
export type Besoin = {
  id: string;
  famille: string;
  titre: string;
  raison: string;
  etat: EtatBesoin;
  detail?: string;
  /** Modèle de la page Automatismes (MODELES), absent si rien n'est encore à créer. */
  modele?: string;
  objets?: Record<string, string>;
  declencheurs?: Declencheur[];
  reglages?: { canal?: number; zone?: string };
  lieu?: string;
  appareils: string[];
  couvert_par: { id: string; nom: string; etat: EtatAut; brouillon: boolean }[];
};

export type Sante = {
  version: string;
  moteur: string;
  demarrage_ms: number;
  mqtt: boolean;
  arme: boolean;
  objets: number;
  automatismes: {
    total: number;
    actif: number;
    observation: number;
    inactif: number;
    suspendus: number;
    fichiers_en_erreur: number;
  };
  telegram: boolean;
  compteurs: Record<string, number>;
  minuteries: number;
};

export type ResultatTest = { nom: string; ok: boolean; erreur?: string };
export type ResultatEcriture = { id: string; version: number | null; tests: ResultatTest[]; erreur_chargement?: string | null };

export type ActionJugee = {
  objet?: string;
  zone?: string;
  role?: string;
  action: string;
  valeur?: unknown;
  decision: 'envoyee' | 'observation' | 'simulee' | 'ignoree' | 'refusee' | 'erreur' | string;
  raison?: unknown;
  notification?: string;
};

export type TraceNoeud = {
  id: string;
  name: string;
  input: unknown;
  output: unknown;
  performance: string | null;
  traceData: unknown;
  order?: number;
};

export type ResultatSimulation = {
  entree: Record<string, unknown>;
  sortie: Record<string, unknown>;
  effets: Record<string, unknown>[];
  actions: ActionJugee[];
  minuteries: { id: string; dans_s: number }[];
  annuler_minuteries: string[];
  variables: Record<string, unknown>;
  maison: Record<string, unknown>;
  notifications: string[];
  note: string | null;
  trace: Record<string, TraceNoeud> | null;
  duree_us: number;
};

export type Execution = {
  id: number;
  ts: number;
  automatisme: string;
  mode: string;
  declencheur: Record<string, any>;
  entree: Record<string, any> | null;
  sortie: Record<string, any> | null;
  actions: ActionJugee[] | null;
  note: string | null;
  duree_us: number | null;
  erreur: string | null;
  /** Évaluation d'une table par un bloc `DecisionTable` : nœuds dans l'ordre d'évaluation. */
  trace?: { nom: string; ordre: number | null; duree: string | null; donnees: unknown }[] | null;
};

export type Version = { id: number; ts: number; origine: string; taille: number };

// Socle de supervision (contrats `socle.registre/1` et `socle.valeurs/1`, crate `socle`).

export type Qualite = 'mesuree' | 'estimee' | 'prevue' | 'perimee' | 'absente';

export type PointSocle = {
  id: string;
  objet: string;
  cle: string;
  nom: string;
  type: 'nombre' | 'booleen' | 'texte' | 'enum' | 'objet';
  unite?: string;
  valeurs?: { valeur: unknown; libelle: string }[];
  lieu?: string;
  etiquettes: string[];
  source: { service: string; sujet?: string; pointeur?: string; serie?: string };
  nature: 'mesure' | 'calcul' | 'prevision';
  /** Absent : `periodique`. */
  maj?: 'periodique' | 'sur_changement';
  fraicheur_s: number;
  commande?: { proprietaire: string; protege?: boolean; actions?: string[] };
};

export type RegistreSocle = { schema: string; genere_ts: number; service: string; points: PointSocle[] };

export type ValeurSocle = {
  point: string;
  valeur?: unknown;
  ts?: number;
  age_s?: number;
  disponible?: boolean;
  qualite: Qualite;
};

export type ReleveSocle = { schema: string; ts: number; valeurs: ValeurSocle[] };

// ── Événements et traces de décision (santuario-collecteur, relayé par le service) ──

export type TypeEvenement =
  | 'decision'
  | 'commande'
  | 'relecture'
  | 'changement'
  | 'disponibilite'
  | 'note'
  | 'alarme_declenchee'
  | 'alarme_resolue'
  | 'alarme_acquittee'
  | 'alarme_en_sommeil'
  | 'alarme_reveil';

export type ChangementSocle = {
  domaine: string;
  cible: string;
  auteur: 'utilisateur' | 'ia' | 'deploiement' | 'service';
  par?: string;
  version_avant?: string;
  version_apres: string;
  resume: string;
  etat_apres?: 'inactif' | 'observation' | 'actif';
  diff?: string;
  retour?: string;
};

export type EvenementSocle = {
  schema: string;
  id: string;
  ts: number;
  source: string;
  type: TypeEvenement;
  severite: 'info' | 'avertissement' | 'alarme' | 'critique';
  appareil?: string;
  point?: string;
  message: string;
  trace?: { id: string; etape: string };
  changement?: ChangementSocle;
  donnees?: Record<string, any>;
};

/** Export JSON du socle (`/api/v1/socle/export`) : une série par point qui a un historique. */
export type ExportSocle = {
  debut: number;
  fin: number;
  pas_s: number;
  series: { id: string; point: string; nom: string; unite: string; valeurs: [number, number | null][] }[];
  erreurs: { point: string; erreur: string }[];
};

export type TraceSocle = {
  id: string;
  appareil?: string;
  debut_ts: number;
  fin_ts: number;
  evenements: EvenementSocle[];
  anomalies?: string[];
};

export type ExplicationSocle = {
  appareil: string;
  instant: number;
  fenetre: { debut: number; fin: number };
  journal_depuis?: number | null;
  traces: TraceSocle[];
  contexte: Record<string, EvenementSocle | null>;
};

// ── Planificateur (prévision, plan en ombre) ─────────────────────────────────────────────

export interface BandeSerie {
  p10: (number | null)[];
  p50: (number | null)[];
  p90: (number | null)[];
}

export interface ModelePv {
  id: string;
  k: number;
  inclinaison: number;
  azimut: number;
  /** `saisie` (configuration), `estimee` (historique) ou `defaut` (30°, plein sud, en attendant 48 quarts d’heure de jour exploitables). */
  orientation_source: "saisie" | "estimee" | "defaut";
  points: number;
  erreur_relative_pct: number;
  puissance_max_w: number | null;
}

export interface EtatPlanificateur {
  version: string;
  demarrage_ts: number;
  derniere_collecte_ts: number | null;
  derniere_meteo_ts: number | null;
  derniere_prevision_ts: number | null;
  dernier_plan_ts: number | null;
  recale_ts: number;
  historique_depuis_ts: number | null;
  jours_prevision_veille: number;
  modeles: ModelePv[];
  profils_jours: number | null;
  dh_moyens: number;
  chauffe: { puissance_w: number; energie_kwh: number; quarts: number; apprise: boolean };
  rapport_veille_pv: { p10: number; p50: number; p90: number } | null;
  derniere_erreur: { ts: number; message: string } | null;
  noms: Record<string, string>;
}

export interface PrevisionPlan {
  pas_s: number;
  futur: {
    emise_ts: number;
    ts: number[];
    pv: BandeSerie;
    conso: BandeSerie;
    talon: BandeSerie;
    series: Record<string, (number | null)[]>;
    t2m: (number | null)[];
    bande_pv: 'veille' | 'modele';
  } | null;
  passe: {
    ts: number[];
    pv_reel: (number | null)[];
    conso_reel: (number | null)[];
    soc: (number | null)[];
    pv_veille: BandeSerie;
    conso_veille: BandeSerie;
  };
  noms: Record<string, string>;
}

export interface NoteQualite {
  jour: string;
  serie: string;
  mae_w: number;
  biais_w: number;
  quarts: number;
  prevue_kwh: number;
  reelle_kwh: number;
}

export interface ResumePlan {
  cout_eur: number;
  ecrete_kwh: number;
  debit_batterie_kwh: number;
  soc_min_pct: number;
  chauffe_kwh: number;
  chauffe_manquante_quarts: number;
  sous_reserve: boolean;
}

export interface PlanEnergie {
  emis_ts?: number;
  soc0?: number;
  chauffe_faite_quarts?: number;
  parametres?: { capacite_wh: number; reserve_pct: number; cible_soir_pct: number; chauffe_w: number; chauffe_quarts: number; eur_kwh: number; usure_eur_kwh: number };
  resume?: ResumePlan;
  ts?: number[];
  pv_w?: number[];
  conso_w?: number[];
  chauffe_w?: number[];
  batterie_w?: number[];
  soc_pct?: number[];
  ecrete_w?: number[];
  ecretage_evite_w?: number[];
  etat?: string[];
  /** Fenêtres de départ conseillées du lave-linge, une par jour local. */
  lave_linge?: FenetreDepart[];
  /** Préchauffages des Shorai, au plus un par jour local (`depart_ts` = début). */
  shorai?: FenetreDepart[];
  plan?: null;
}

export interface FenetreDepart {
  debut_ts: number;
  fin_ts: number;
  depart_ts: number;
  cout_eur: number;
  solaire_pct: number;
  ecretage_evite_wh: number;
}

export interface CompteRenduOmbre {
  jour: string;
  quarts: number;
  reference: ResumePlan;
  meilleur: ResumePlan;
  plan_publie: ResumePlan | null;
  gain_maximal_eur: number;
  gain_plan_eur: number | null;
  accord_chauffe_pct: number | null;
  energie: {
    pv_reel_kwh: number;
    pv_potentiel_kwh: number;
    ecrete_estime_kwh: number;
    conso_kwh: number;
    chauffe_kwh: number;
    equivalent_reseau_eur: number;
    ecretage_eur: number;
  };
}

export interface OmbrePlan {
  aujourdhui: {
    jour: string;
    ts: number[];
    chauffe_plan_w: (number | null)[];
    soc_plan: (number | null)[];
    chauffe_reelle_w: (number | null)[];
    soc_reel: (number | null)[];
  };
  jours: CompteRenduOmbre[];
}
