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
