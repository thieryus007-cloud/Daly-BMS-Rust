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
export type Lieux = { etages: Etage[]; zones: Zone[]; affectations: Record<string, string>; noms?: Record<string, string> };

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
