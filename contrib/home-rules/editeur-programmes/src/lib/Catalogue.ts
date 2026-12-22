// Noms et descriptions en français des blocs de la palette. Les noms techniques (bloc,
// broches) restent ceux du fichier ; les blocs `santuario` ont déjà leur description en
// français côté service.
import type { BlockDesc } from './logic-mesh';

interface Fiche {
  nom: string;
  doc?: string;
  broches?: Record<string, string>;
}

const BLOCS: Record<string, Fiche> = {
  'core/And': { nom: 'Et', doc: 'Vrai si in1 et in2 sont vrais.' },
  'core/Or': { nom: 'Ou', doc: 'Vrai si in1 ou in2 est vrai.' },
  'core/Not': { nom: 'Non', doc: 'Inverse l’entrée.' },
  'core/Equal': { nom: 'Égal', doc: 'Vrai si in1 = in2.' },
  'core/NotEqual': { nom: 'Différent', doc: 'Vrai si in1 ≠ in2.' },
  'core/GreaterThan': { nom: 'Plus grand que', doc: 'Vrai si in1 > in2.' },
  'core/GreaterThanEq': { nom: 'Plus grand ou égal', doc: 'Vrai si in1 ≥ in2.' },
  'core/LessThan': { nom: 'Plus petit que', doc: 'Vrai si in1 < in2.' },
  'core/LessThanEq': { nom: 'Plus petit ou égal', doc: 'Vrai si in1 ≤ in2.' },
  'core/Latch': {
    nom: 'Verrou de valeur',
    doc: 'Recopie in tant que condition est vraie ; garde la dernière valeur sinon.',
  },
  'core/Add': { nom: 'Somme', doc: 'Somme des entrées in0…in15 reliées ou fixées.' },
  'core/Sub': { nom: 'Différence', doc: 'a − b.' },
  'core/Mul': { nom: 'Produit', doc: 'Produit des entrées in0…in15 reliées ou fixées.' },
  'core/Min': { nom: 'Minimum', doc: 'La plus petite de a et b.' },
  'core/Max': { nom: 'Maximum', doc: 'La plus grande de a et b.' },
  'core/Abs': { nom: 'Valeur absolue', doc: '|in|.' },
  'core/Clamp': { nom: 'Borner', doc: 'in ramené entre min et max (inclus).' },
  'santuario/Entree': { nom: 'Valeur d’un objet' },
  'santuario/Action': { nom: 'Commande d’un objet' },
  'santuario/DecisionTable': { nom: 'Table de décision' },
  'santuario/DeadbandP': { nom: 'Hystérésis' },
  'santuario/FlipFlopP': { nom: 'Marche/arrêt' },
  'santuario/IntegratorP': { nom: 'Intégrateur' },
  'santuario/OnDelayP': { nom: 'Retard à l’enclenchement' },
  'santuario/OffDelayP': { nom: 'Retard au déclenchement' },
  'santuario/OneShotP': { nom: 'Impulsion' },
};

const CATEGORIES: Record<string, string> = {
  logic: 'Logique',
  math: 'Calcul',
  control: 'Régulation',
  timers: 'Temporisations',
  santuario: 'Maison',
  misc: 'Divers',
};

const fiche = (d: Pick<BlockDesc, 'lib' | 'name'>) => BLOCS[`${d.lib}/${d.name}`];

export function nomBloc(d: BlockDesc): string {
  return fiche(d)?.nom ?? d.dis ?? d.name;
}

export function docBloc(d: BlockDesc): string {
  return fiche(d)?.doc ?? d.doc ?? '';
}

export function categorie(c: string): string {
  return CATEGORIES[c.toLowerCase()] ?? c.charAt(0).toUpperCase() + c.slice(1);
}

/** Texte cherché dans la palette : nom français, nom technique, catégorie. */
export function texteRecherche(d: BlockDesc): string {
  return `${nomBloc(d)} ${d.name} ${categorie(d.category)}`.toLowerCase();
}

/** Liste « a, b, c » d'une broche fixe (entrees, sorties…), comme le service la lit. */
export function liste(v: unknown): string[] {
  return typeof v === 'string'
    ? v
        .split(',')
        .map((x) => x.trim())
        .filter((x) => x !== '')
    : [];
}

// ── Objets de la maison (catalogue du service) ────────────────────────────────────────

export interface Objet {
  id: string;
  nom: string;
  genre: string;
  genres?: string[];
  source?: string;
  commandable?: boolean;
  protege?: boolean;
  etat: Record<string, unknown>;
}

export interface Lieux {
  etages: { id: string; nom: string; niveau?: number }[];
  zones: { id: string; nom: string; genre?: string; etage?: string }[];
  affectations?: Record<string, string>;
}

const GENRES: Record<string, { nom: string; icone: string }> = {
  lampe: { nom: 'Lampe', icone: '💡' },
  prise: { nom: 'Prise', icone: '🔌' },
  bouton: { nom: 'Bouton', icone: '🔘' },
  presence: { nom: 'Présence', icone: '🚶' },
  contact: { nom: 'Contact', icone: '🚪' },
  serrure: { nom: 'Serrure', icone: '🔒' },
  climat: { nom: 'Climat', icone: '🌡️' },
  luminosite: { nom: 'Luminosité', icone: '🔆' },
  capteur: { nom: 'Capteur', icone: '📡' },
  batterie: { nom: 'Batterie', icone: '🔋' },
  solaire: { nom: 'Solaire', icone: '☀️' },
  irradiance: { nom: 'Irradiance', icone: '🌤️' },
  'chauffe-eau': { nom: 'Chauffe-eau', icone: '🚿' },
  energie: { nom: 'Énergie', icone: '⚡' },
};

export const genreObjet = (g: string) => GENRES[g] ?? { nom: g, icone: '•' };

export const NOMS_ACTIONS: Record<string, string> = {
  on: 'allumer',
  off: 'éteindre',
  toggle: 'basculer',
  brightness: 'luminosité (%)',
  color_temp: 'température (K)',
  color: 'couleur',
};

/** Actions admises par le service pour un objet (garde-fous de runtime.rs) ; vide : lecture seule. */
export function actionsPour(o: Objet | undefined): string[] {
  if (!o || o.source !== 'matter') return [];
  const g = [o.genre, ...(o.genres ?? [])];
  if (g.includes('lampe')) return ['on', 'off', 'toggle', 'brightness', 'color_temp', 'color'];
  if (g.includes('prise')) return ['on', 'off', 'toggle'];
  return [];
}

const HORS_COMPOSANTS = new Set(['id', 'nom', 'genre', 'lieu', 'etage']);

/**
 * Composants lisibles d'un objet par un bloc « Valeur d'un objet » : valeurs simples de sa
 * vue, aussi dans les sous-objets (`reglage.mode`) ; pas les tableaux (le service lit un
 * chemin de clés).
 */
export function composants(etat: Record<string, unknown>): { cle: string; valeur: unknown }[] {
  const r: { cle: string; valeur: unknown }[] = [];
  const parcourir = (v: Record<string, unknown>, prefixe: string, profondeur: number) => {
    for (const [k, x] of Object.entries(v)) {
      if (!prefixe && HORS_COMPOSANTS.has(k)) continue;
      const cle = prefixe ? `${prefixe}.${k}` : k;
      if (x !== null && typeof x === 'object') {
        if (!Array.isArray(x) && profondeur < 3) parcourir(x as Record<string, unknown>, cle, profondeur + 1);
      } else {
        r.push({ cle, valeur: x });
      }
    }
  };
  parcourir(etat ?? {}, '', 1);
  return r.sort((a, b) => a.cle.localeCompare(b.cle));
}

/** Nom de rôle libre tiré du nom de l'objet (« Shorai-32 » → shorai_32) : identifiant des tables. */
export function roleLibre(nom: string, pris: Iterable<string>): string {
  const s = new Set(pris);
  let b = nom
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, '_')
    .replace(/^_+|_+$/g, '');
  if (!b) b = 'objet';
  if (/^[0-9]/.test(b)) b = `o_${b}`;
  if (!s.has(b)) return b;
  for (let i = 2; ; i++) if (!s.has(`${b}_${i}`)) return `${b}_${i}`;
}

export function nomLieu(l: Lieux | null, id: unknown): string {
  if (!l || typeof id !== 'string' || !id) return '';
  return l.zones.find((z) => z.id === id)?.nom ?? l.etages.find((e) => e.id === id)?.nom ?? id;
}
