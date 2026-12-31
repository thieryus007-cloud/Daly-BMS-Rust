// Petits outils partagés.

import type { Declencheur, Objet, ProgrammeLm } from './types';

/** JSON aux clés triées (le service écrit ses fichiers ainsi) : sert à comparer deux contenus. */
export function canon(v: unknown): string {
  return JSON.stringify(trier(v));
}

function trier(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(trier);
  if (v && typeof v === 'object') {
    const o = v as Record<string, unknown>;
    return Object.fromEntries(
      Object.keys(o)
        .filter((k) => o[k] !== undefined)
        .sort()
        .map((k) => [k, trier(o[k])]),
    );
  }
  return v;
}

export const egaux = (a: unknown, b: unknown) => canon(a) === canon(b);

/** Copie JSON : retire les clés `undefined` et les propriétés internes de l'éditeur (symboles). */
export function json<T>(v: T): T {
  return JSON.parse(JSON.stringify(v));
}

/** Identifiant a-z, 0-9, - et _ tiré d'un nom (« Cuisine 1er » → « cuisine-1er »). */
export function slug(nom: string): string {
  return (
    nom
      .normalize('NFD')
      .replace(/[̀-ͯ]/g, '')
      .toLowerCase()
      .replace(/[^a-z0-9_]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 64) || 'sans-nom'
  );
}

export function idLibre(base: string, pris: Iterable<string>): string {
  const s = new Set(pris);
  if (!s.has(base)) return base;
  for (let i = 2; ; i++) if (!s.has(`${base}-${i}`)) return `${base}-${i}`;
}

export const ID_VALIDE = /^[a-z0-9_-]{1,64}$/;

/** Valeur saisie dans un champ de nœud : nombre si c'est un nombre, booléen si true/false,
 *  sinon texte (un gabarit `{{ … }}` reste du texte). Le moteur ne lit les gabarits que dans
 *  le texte : `600` doit rester un nombre pour une minuterie. */
export function valeurSaisie(t: string | undefined | null): unknown {
  if (t === undefined || t === null) return undefined;
  const s = t.trim();
  if (s === '') return undefined;
  if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s);
  if (s === 'true') return true;
  if (s === 'false') return false;
  return t;
}

export function texteValeur(v: unknown): string {
  if (v === undefined || v === null) return '';
  if (typeof v === 'string') return v;
  return JSON.stringify(v);
}

/** Fusion profonde (objets seulement ; les tableaux et les valeurs sont remplacés). */
export function fusion(base: any, dessus: any): any {
  if (!dessus || typeof dessus !== 'object' || Array.isArray(dessus)) return dessus;
  const r: any = base && typeof base === 'object' && !Array.isArray(base) ? { ...base } : {};
  for (const [k, v] of Object.entries(dessus)) {
    r[k] = v && typeof v === 'object' && !Array.isArray(v) ? fusion(r[k], v) : v;
  }
  return r;
}

const fmtDate = new Intl.DateTimeFormat('fr-FR', {
  day: '2-digit',
  month: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
});

export const date = (ms: number | null | undefined) => (ms ? fmtDate.format(new Date(ms)) : '—');

export function depuis(ms: number | null | undefined): string {
  if (!ms) return 'jamais';
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return `il y a ${s} s`;
  if (s < 3600) return `il y a ${Math.round(s / 60)} min`;
  if (s < 86400) return `il y a ${Math.round(s / 3600)} h`;
  return `il y a ${Math.round(s / 86400)} j`;
}

export function duree(s: number): string {
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min${s % 60 ? ` ${s % 60} s` : ''}`;
  return `${Math.floor(s / 3600)} h${Math.floor((s % 3600) / 60) ? ` ${Math.floor((s % 3600) / 60)} min` : ''}`;
}

/** `icone` : caractère, pour les listes et les nœuds des éditeurs ; `dessin` : icône du socle
 *  (composants/Icone.tsx), pour les pages. */
export const GENRES: Record<string, { nom: string; icone: string; dessin: string }> = {
  lampe: { nom: 'Lampe', icone: '💡', dessin: 'lightbulb' },
  prise: { nom: 'Prise', icone: '🔌', dessin: 'plug' },
  bouton: { nom: 'Bouton', icone: '🔘', dessin: 'circle-dot' },
  presence: { nom: 'Présence', icone: '🚶', dessin: 'footprints' },
  contact: { nom: 'Contact', icone: '🚪', dessin: 'door-closed' },
  serrure: { nom: 'Serrure', icone: '🔒', dessin: 'lock' },
  climat: { nom: 'Climat', icone: '🌡️', dessin: 'thermometer' },
  luminosite: { nom: 'Luminosité', icone: '🔆', dessin: 'sun' },
  capteur: { nom: 'Capteur', icone: '📡', dessin: 'radio' },
  batterie: { nom: 'Batterie', icone: '🔋', dessin: 'battery-charging' },
  solaire: { nom: 'Solaire', icone: '☀️', dessin: 'sun' },
  irradiance: { nom: 'Irradiance', icone: '🌤️', dessin: 'cloud-sun' },
  'chauffe-eau': { nom: 'Chauffe-eau', icone: '🚿', dessin: 'shower-head' },
  energie: { nom: 'Énergie', icone: '⚡', dessin: 'zap' },
  enceinte: { nom: 'Enceinte', icone: '🎵', dessin: 'music-2' },
  autre: { nom: 'Autre', icone: '•', dessin: 'tag' },
};

export const genre = (g: string) => GENRES[g] ?? { nom: g, icone: '•', dessin: 'tag' };

/** Départ du tableau électrique (Tongou, voies du Shelly) : jamais visé par une action de zone. */
export const estDepart = (id?: string): boolean => /^(tasmota|shelly):/.test(id ?? '');

/** Actions admises par le service pour un genre d'objet (garde-fous de runtime.rs). */
export function actionsPour(o?: Pick<Objet, 'genre' | 'genres'> & { id?: string }): string[] {
  if (!o) return ACTIONS;
  if (estDepart(o.id)) return ['on', 'off'];
  const g = [o.genre, ...(o.genres ?? [])];
  if (g.includes('enceinte')) return ACTIONS_MUSIQUE;
  if (g.includes('lampe')) return ACTIONS;
  if (g.includes('prise')) return ['on', 'off', 'toggle'];
  return [];
}

export const ACTIONS = ['on', 'off', 'toggle', 'brightness', 'color_temp', 'color'];

/** Ordres à l'enceinte (musique.rs du service). */
export const ACTIONS_MUSIQUE = ['jouer', 'arreter', 'volume', 'pause', 'reprendre', 'basculer', 'suivant', 'precedent', 'annoncer'];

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
};

export const GESTES = [
  'appui',
  'double_appui',
  'appuis_multiples',
  'appui_long',
  'fin_appui_long',
  'rotation_horaire',
  'rotation_antihoraire',
  'bascule',
];

export const EVENEMENTS_MATTER = [
  'multi_press_complete',
  'long_press',
  'switch_latched',
  'initial_press',
  'short_release',
  'long_release',
  'multi_press_ongoing',
];

export const JOURS = ['lun', 'mar', 'mer', 'jeu', 'ven', 'sam', 'dim'];

/** Résumé lisible d'un déclencheur. */
export function resumeDeclencheur(d: Declencheur): string {
  switch (d.type) {
    case 'evenement': {
      const p = [d.canal ? `canal ${d.canal}` : '', d.bouton ? `bouton ${d.bouton}` : '', d.geste ?? '']
        .filter(Boolean)
        .join(', ');
      return `appui sur ${d.objet}${p ? ` (${p})` : ''}`;
    }
    case 'etat': {
      const c = [
        d.egal !== undefined ? `= ${JSON.stringify(d.egal)}` : '',
        d.au_dessus !== undefined ? `> ${d.au_dessus}` : '',
        d.en_dessous !== undefined ? `< ${d.en_dessous}` : '',
      ]
        .filter(Boolean)
        .join(' et ');
      return `${d.objet}${d.cle ? `.${d.cle}` : ''} ${c || 'change'}${d.pendant_s ? ` pendant ${duree(d.pendant_s)}` : ''}`;
    }
    case 'heure':
      return `à ${d.a}${d.jours?.length ? ` (${d.jours.map((j) => JOURS[j - 1]).join(', ')})` : ''}`;
    case 'soleil':
      return `${d.evenement === 'lever' ? 'lever' : 'coucher'} du soleil${d.decalage_min ? ` ${d.decalage_min > 0 ? '+' : ''}${d.decalage_min} min` : ''}`;
    case 'intervalle':
      return `toutes les ${duree(d.secondes)}`;
  }
}

export const COULEUR_ETAT: Record<string, string> = {
  actif: 'green',
  observation: 'blue',
  inactif: 'default',
};

export const COULEUR_DECISION: Record<string, string> = {
  envoyee: 'green',
  observation: 'blue',
  simulee: 'cyan',
  ignoree: 'gold',
  refusee: 'red',
  erreur: 'red',
};

/** UUID v4 ; `crypto.randomUUID` n'existe qu'en contexte sécurisé (pas en http://ip:8092). */
export function uuid(): string {
  const o = crypto.getRandomValues(new Uint8Array(16));
  o[6] = (o[6] & 0x0f) | 0x40;
  o[8] = (o[8] & 0x3f) | 0x80;
  const h = Array.from(o, (x) => x.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

/** Copie d'un programme Logic-Mesh avec de nouveaux identifiants de blocs et de liens : un bloc
 *  n'appartient qu'à un programme (son état est rangé sous son identifiant). */
export function renouvelerUuids(p: ProgrammeLm): ProgrammeLm {
  const n: Record<string, string> = {};
  for (const u of Object.keys(p.blocks ?? {})) n[u] = uuid();
  const blocks = Object.fromEntries(Object.entries(p.blocks ?? {}).map(([u, b]) => [n[u], json(b)]));
  const links = Object.fromEntries(
    Object.values(p.links ?? {}).map((l) => {
      const id = uuid();
      return [id, { ...l, id, sourceBlockUuid: n[l.sourceBlockUuid] ?? l.sourceBlockUuid, targetBlockUuid: n[l.targetBlockUuid] ?? l.targetBlockUuid }];
    }),
  );
  return { ...json(p), blocks, links };
}
