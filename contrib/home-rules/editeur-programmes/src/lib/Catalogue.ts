// Noms et descriptions en français des blocs de la palette. Les noms techniques (bloc,
// broches) restent ceux du fichier ; les blocs `santuario` ont déjà leur description en
// français côté service.
import type { BlockDesc } from './logic-mesh';

interface Fiche {
  nom: string;
  doc?: string;
  /** Mémoire interne non gardée par le service, ou heure réelle (non simulée dans les tests). */
  note?: 'memoire' | 'heure';
}

const BLOCS: Record<string, Fiche> = {
  // Logique
  'core/And': { nom: 'Et', doc: 'Vrai si in1 et in2 sont vrais.' },
  'core/Or': { nom: 'Ou', doc: 'Vrai si in1 ou in2 est vrai.' },
  'core/Xor': { nom: 'Ou exclusif', doc: 'Vrai si une seule des deux entrées est vraie.' },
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
    note: 'memoire',
  },
  'core/Trigger': {
    nom: 'Détection de front',
    doc: 'Vrai pendant un cycle quand in change ; operation : RisingEdge (front montant, par défaut), FallingEdge (descendant), RisingOrFallingEdge (les deux), Off.',
    note: 'memoire',
  },
  // Calcul
  'core/Add': { nom: 'Somme', doc: 'Somme des entrées in0…in15 reliées ou fixées.' },
  'core/Sub': { nom: 'Différence', doc: 'a − b.' },
  'core/Mul': { nom: 'Produit', doc: 'Produit des entrées in0…in15 reliées ou fixées.' },
  'core/Div': { nom: 'Quotient', doc: 'a ÷ b.' },
  'core/Mod': { nom: 'Reste', doc: 'Reste de la division de a par b.' },
  'core/Min': { nom: 'Minimum', doc: 'La plus petite de a et b.' },
  'core/Max': { nom: 'Maximum', doc: 'La plus grande de a et b.' },
  'core/Average': { nom: 'Moyenne', doc: 'Moyenne des entrées in0…in15 reliées ou fixées.' },
  'core/Median': { nom: 'Médiane', doc: 'Médiane des entrées in0…in15 reliées ou fixées.' },
  'core/Abs': { nom: 'Valeur absolue', doc: '|in|.' },
  'core/Neg': { nom: 'Opposé', doc: '−in.' },
  'core/Pow': { nom: 'Puissance', doc: 'base élevé à la puissance exponent.' },
  'core/Sqrt': { nom: 'Racine carrée', doc: '√in.' },
  'core/Exp': { nom: 'Exponentielle', doc: 'e puissance in.' },
  'core/Log10': { nom: 'Logarithme décimal', doc: 'log₁₀(in).' },
  'core/Logn': { nom: 'Logarithme népérien', doc: 'ln(in).' },
  'core/Sin': { nom: 'Sinus', doc: 'sin(in), in en radians.' },
  'core/Cos': { nom: 'Cosinus', doc: 'cos(in), in en radians.' },
  'core/Tan': { nom: 'Tangente', doc: 'tan(in), in en radians.' },
  'core/ArcSin': { nom: 'Arc sinus', doc: 'asin(in), en radians.' },
  'core/ArcCos': { nom: 'Arc cosinus', doc: 'acos(in), en radians.' },
  'core/ArcTan': { nom: 'Arc tangente', doc: 'atan(in), en radians.' },
  'core/Even': { nom: 'Pair', doc: 'Vrai si in est pair.' },
  'core/Odd': { nom: 'Impair', doc: 'Vrai si in est impair.' },
  // Bits
  'core/BitwiseAnd': { nom: 'ET bit à bit', doc: 'in1 & in2 (entiers).' },
  'core/BitwiseOr': { nom: 'OU bit à bit', doc: 'in1 | in2 (entiers).' },
  'core/BitwiseXor': { nom: 'OU exclusif bit à bit', doc: 'in1 ^ in2 (entiers).' },
  'core/BitwiseNot': { nom: 'NON bit à bit', doc: '~in (entier).' },
  // Régulation
  'core/Clamp': { nom: 'Borner', doc: 'in ramené entre min et max (inclus).' },
  'core/Reset': {
    nom: 'Mise à l’échelle',
    doc: 'in ramené de [inMin..inMax] vers [outMin..outMax], borné ; une plage de sortie inversée est admise (consigne qui baisse quand la température extérieure monte).',
  },
  'core/Pid': {
    nom: 'Régulateur PID',
    doc: 'Sortie P + I + D bornée à [min..max] (0 à 100 par défaut), erreur = sp − input ; kp, ki, kd : gains ; interval : période de calcul (200 ms par défaut) ; bias : filtre de la dérivée (s).',
    note: 'memoire',
  },
  'core/Sequencer': {
    nom: 'Étagement',
    doc: 'demand de 0 à 1 → nombre d’étages en marche (0…stages) ; montée après upDelay ms, descente après downDelay ms (évite les cycles courts).',
    note: 'memoire',
  },
  'core/LeadLag': {
    nom: 'Alternance A/B',
    doc: 'Deux appareils : demand = nombre à faire tourner (0, 1 ou 2), le meneur d’abord ; un front montant de rotate échange les rôles ; enable faux : les deux arrêtés.',
    note: 'memoire',
  },
  'core/PriorityArray': {
    nom: 'Tableau de priorités',
    doc: 'La valeur de l’entrée la plus prioritaire qui en a une (de ManualLifeSafety, priorité 1, à priority16), sinon default.',
  },
  'core/TrimRespond': {
    nom: 'Ajustement par demandes',
    doc: 'Toutes les period ms : si requests ≤ ignore, consigne += trim ; sinon consigne += respond × (requests − ignore), limité à maxChange ; bornée à [min..max], départ initial.',
    note: 'memoire',
  },
  'core/Economizer': {
    nom: 'Économiseur',
    doc: 'enable vrai quand oa < ra − deadband et oa < highLimit, faux quand oa > ra ou oa > highLimit, gardé entre les deux ; mêmes unités (températures ou enthalpies).',
    note: 'memoire',
  },
  // Divers
  'core/HasValue': { nom: 'A une valeur', doc: 'Vrai si in est connue (non nulle).' },
  'core/ParseNumber': { nom: 'Texte → nombre', doc: 'Lit un nombre dans le texte in.' },
  'core/ParseBool': { nom: 'Texte → vrai/faux', doc: 'Lit true ou false dans le texte in.' },
  'core/ChangeOfValue': {
    nom: 'Filtre de variation',
    doc: 'Recopie in seulement quand il a changé d’au moins delta depuis la dernière valeur recopiée.',
    note: 'memoire',
  },
  'core/Derivative': { nom: 'Dérivée', doc: 'Variation de in par seconde, mesurée toutes les interval ms.', note: 'memoire' },
  'core/Ema': {
    nom: 'Moyenne lissée',
    doc: 'Lissage : out = alpha × in + (1 − alpha) × out précédent (alpha de 0 à 1), toutes les interval ms.',
    note: 'memoire',
  },
  'core/MovingAverage': {
    nom: 'Moyenne glissante',
    doc: 'Moyenne des window dernières mesures de in, prises toutes les interval ms.',
    note: 'memoire',
  },
  'core/SampleHold': {
    nom: 'Échantillonneur',
    doc: 'Sur un front montant de trigger, prend la valeur de in et la garde jusqu’au front suivant.',
    note: 'memoire',
  },
  'core/Random': { nom: 'Aléatoire', doc: 'Nombre au hasard entre min et max (0 et 100 par défaut), à la fréquence freq.' },
  'core/SineWave': { nom: 'Sinusoïde', doc: 'Signal sinusoïdal de fréquence freq et d’amplitude amplitude (essais).' },
  // Psychrométrie
  'core/Dewpoint': { nom: 'Point de rosée', doc: 'Température de rosée : température t (°C) et humidité relative rh (%).' },
  'core/WetBulb': { nom: 'Température humide', doc: 'Température de bulbe humide : t (°C), rh (%).' },
  'core/Enthalpy': {
    nom: 'Enthalpie',
    doc: 'Enthalpie de l’air humide en kJ par kg d’air sec : t (°C), rh (%), p pression (Pa, 101 325 par défaut).',
  },
  // Texte
  'core/Concat': { nom: 'Mise bout à bout', doc: 'Textes in0…in15 mis bout à bout.' },
  'core/Replace': { nom: 'Remplacer', doc: 'Le texte in où find est remplacé par replace.' },
  'core/StrLen': { nom: 'Longueur du texte', doc: 'Nombre de caractères de in.' },
  // Collections
  'core/List': { nom: 'Liste', doc: 'Liste des entrées in0…in15 reliées ou fixées.' },
  'core/Dict': { nom: 'Dictionnaire', doc: 'Dictionnaire formé des listes keys (clés) et values (valeurs).' },
  'core/GetElement': { nom: 'Élément', doc: 'Élément de input (liste ou dictionnaire) au rang ou à la clé key.' },
  'core/Keys': { nom: 'Clés', doc: 'Liste des clés du dictionnaire input.' },
  'core/Values': { nom: 'Valeurs', doc: 'Liste des valeurs du dictionnaire input.' },
  'core/Length': { nom: 'Nombre d’éléments', doc: 'Nombre d’éléments de la liste ou du dictionnaire input.' },
  // Heure
  'core/Schedule': {
    nom: 'Plage horaire',
    doc: 'Vrai entre start et end (« HH:MM » ; la plage peut passer minuit) les jours days (lettres M T W R F S U = lundi … dimanche ; « MTWRF » : en semaine) ; heure locale = UTC + tzOffset (minutes, ou « 1h »).',
    note: 'heure',
  },
  'core/Calendar': {
    nom: 'Jours particuliers',
    doc: 'Vrai si aujourd’hui (UTC + tzOffset) est dans dates : « AAAA-MM-JJ » séparées par des virgules. Avec une plage horaire : plage ET NON jours particuliers.',
    note: 'heure',
  },
  'core/Sun': {
    nom: 'Soleil',
    doc: 'Lever (sunrise) et coucher (sunset) en minutes depuis minuit local ; isDay vrai entre les deux ; lat, lon en degrés, tzOffset en minutes.',
    note: 'heure',
  },
  'core/Now': { nom: 'Heure actuelle', doc: 'Heure du Pi en ms Unix UTC, mise à jour toutes les resolution ms.', note: 'heure' },
  // Temporisations
  'core/RateLimit': {
    nom: 'Limiteur de pente',
    doc: 'out suit in sans monter plus vite que rising ni descendre plus vite que falling (par seconde).',
    note: 'memoire',
  },
  'core/CycleCount': {
    nom: 'Compteur de démarrages',
    doc: 'Nombre de fronts montants de in ; un front montant de reset le remet à zéro.',
    note: 'memoire',
  },
  'core/Runtime': {
    nom: 'Compteur d’heures',
    doc: 'Heures cumulées pendant lesquelles in est vrai (sortie hours) ; un front montant de reset remet à zéro.',
    note: 'memoire',
  },
  // Maison et blocs à mémoire du service (description en français côté service)
  'santuario/Entree': { nom: 'Valeur d’un objet' },
  'santuario/Plan': { nom: 'Plan d’un appareil' },
  'santuario/Declencheur': { nom: 'Déclencheur' },
  'santuario/Action': { nom: 'Commande d’un objet' },
  'santuario/Musique': { nom: 'Ordre à l’enceinte' },
  'santuario/Notification': { nom: 'Notification Telegram' },
  'santuario/Decision': { nom: 'Décision publiée' },
  'santuario/DecisionTable': { nom: 'Table de décision' },
  'santuario/Publication': { nom: 'Document publié' },
  'santuario/DeadbandP': { nom: 'Hystérésis' },
  'santuario/FlipFlopP': { nom: 'Marche/arrêt' },
  'santuario/IntegratorP': { nom: 'Intégrateur' },
  'santuario/OnDelayP': { nom: 'Retard à l’enclenchement' },
  'santuario/OffDelayP': { nom: 'Retard au déclenchement' },
  'santuario/OneShotP': { nom: 'Impulsion' },
  // Affichage et commandes
  'santuario/Display': { nom: 'Afficheur', doc: 'Montre la valeur de in, avec un libellé et une unité.' },
  'santuario/Label': { nom: 'Étiquette', doc: 'Montre in tel quel (texte ou valeur).' },
  'santuario/Led': { nom: 'Voyant', doc: 'Allumé quand in est vrai ; couleur et libellé réglables.' },
  'santuario/Gauge': { nom: 'Cadran', doc: 'Aiguille de in entre min et max.' },
  'santuario/Bar': { nom: 'Barre', doc: 'Niveau de in entre min et max.' },
  'santuario/Chart': { nom: 'Courbe', doc: 'Courbe de in depuis l’ouverture de la page.' },
  'santuario/MultiChart': { nom: 'Courbes', doc: 'Courbes de in, in1, in2 et in3 depuis l’ouverture de la page.' },
  'santuario/Slider': {
    nom: 'Curseur',
    doc: 'Consigne réglée dans l’éditeur entre min et max : appliquée tout de suite au programme en service, gardée au redémarrage, valeur de départ une fois enregistrée.',
  },
  'santuario/Input': { nom: 'Saisie', doc: 'Valeur saisie dans l’éditeur (nombre ou texte), comme le curseur.' },
  'santuario/Checkbox': { nom: 'Case à cocher', doc: 'Vrai ou faux, réglé dans l’éditeur, comme le curseur.' },
  'santuario/Button': { nom: 'Bouton', doc: 'Un appui dans l’éditeur donne une impulsion d’une seconde (vrai).' },
  'santuario/ComboBox': { nom: 'Liste de choix', doc: 'Une valeur choisie dans l’éditeur parmi une liste (réglage « choix »).' },
  'santuario/Table': {
    nom: 'Table de valeurs',
    doc: 'Dictionnaire clé → valeur réglé dans l’éditeur (pour Élément, Clés, Valeurs).',
  },
};

const NOTES = {
  memoire: 'Mémoire non conservée : repart de zéro au redémarrage du service ou au rechargement du programme.',
  heure: 'Heure réelle du Pi : non simulée dans les tests du programme.',
};

/** Catégories de la palette, dans l'ordre du menu. */
const CATEGORIES: [string, string][] = [
  ['santuario', 'Maison'],
  ['ui', 'Affichage et commandes'],
  ['logic', 'Logique'],
  ['math', 'Calcul'],
  ['control', 'Régulation'],
  ['timers', 'Temporisations'],
  ['time', 'Heure'],
  ['misc', 'Divers'],
  ['psych', 'Psychrométrie'],
  ['string', 'Texte'],
  ['collections', 'Collections'],
  ['bitwise', 'Bits'],
];

const fiche = (d: Pick<BlockDesc, 'lib' | 'name'>) => BLOCS[`${d.lib}/${d.name}`];

export function nomBloc(d: BlockDesc): string {
  return fiche(d)?.nom ?? d.dis ?? d.name;
}

export function docBloc(d: BlockDesc): string {
  const f = fiche(d);
  const doc = f?.doc ?? d.doc ?? '';
  return f?.note ? `${doc}\n${NOTES[f.note]}` : doc;
}

export function categorie(c: string): string {
  return CATEGORIES.find(([k]) => k === c.toLowerCase())?.[1] ?? c.charAt(0).toUpperCase() + c.slice(1);
}

/** Rang d'une catégorie (nom français) dans le menu ; les inconnues à la fin. */
export function rangCategorie(nom: string): number {
  const i = CATEGORIES.findIndex(([, n]) => n === nom);
  return i < 0 ? CATEGORIES.length : i;
}

/** Blocs d'affichage et de commande (bibliothèque `santuario`, catégorie `ui`). */
export const AFFICHAGES = ['Display', 'Label', 'Led', 'Gauge', 'Bar', 'Chart', 'MultiChart'];
export const COMMANDES = ['Slider', 'Input', 'Checkbox', 'Button', 'ComboBox', 'Table'];
export const estUi = (d: Pick<BlockDesc, 'lib' | 'name'>) =>
  d.lib === 'santuario' && (AFFICHAGES.includes(d.name) || COMMANDES.includes(d.name));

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
  enceinte: { nom: 'Enceinte', icone: '🎵' },
};

export const genreObjet = (g: string) => GENRES[g] ?? { nom: g, icone: '•' };

export const NOMS_ACTIONS: Record<string, string> = {
  on: 'allumer',
  off: 'éteindre',
  toggle: 'basculer',
  brightness: 'luminosité (%)',
  color_temp: 'température (K)',
  color: 'couleur',
  jouer: 'jouer une liste',
  arreter: 'arrêter en douceur',
  volume: 'volume',
  pause: 'pause',
  reprendre: 'reprendre',
  basculer: 'lecture ou pause',
  suivant: 'titre suivant',
  precedent: 'titre précédent',
  annoncer: 'annoncer à voix haute',
  Turbo: 'turbo pendant (heures)',
  'Pompe à chaleur': 'pompe à chaleur pendant (heures)',
  Arrêt: 'à l’arrêt pendant (heures)',
  Auto: 'retour à la logique',
};

/** Actions admises par le service pour un objet (garde-fous de runtime.rs) ; vide : lecture seule. */
export function actionsPour(o: Objet | undefined): string[] {
  if (o?.source === 'musique') return ['jouer', 'arreter', 'volume', 'pause', 'reprendre', 'basculer', 'suivant', 'precedent', 'annoncer'];
  if (o?.id === 'lg:chauffe-eau') return ['Turbo', 'Pompe à chaleur', 'Arrêt', 'Auto'];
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
