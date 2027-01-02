/** Liste des appareils : recherche, filtres, ordre (docs/dashboards/ecrans/06-appareils.md § 1). Fonctions pures. */
import { LUS } from '../../presenter';
import type { Genre, Objet, Registre, Valeur, Zone } from '../../types';

export const GENRES: Record<Genre, string> = {
  lampe: 'Lampes', prise: 'Prises', presence: 'Présence', climat: 'Température', fumee: 'Fumée', fuite: 'Fuites', air: 'Qualité de l’air', bouton: 'Boutons', mouvement: 'Mouvement', enceinte: 'Enceintes', clim: 'Climatiseurs', eau: 'Eau chaude',
  batterie: 'Batteries', solaire: 'Solaire', energie: 'Énergie', acces: 'Accès', camera: 'Caméras',
};
export type Vue = 'tous' | 'injoignables' | 'piles' | 'masques';
export type LirePoint = (id: string) => Valeur | undefined;
export interface Filtres { q: string; vue: Vue; genre: string; etage: string }
export interface Rangee { o: Objet; zone: Zone | undefined; etage: string; joignable: boolean; pile: number | null }

/** Sans accents ni majuscules ; « sdb » et « salle de bain » se cherchent l'un pour l'autre. */
export const plat = (t: string): string => t.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/salles? de bains?/g, 'sdb').replace(/sdb-?(\d)/g, 'sdb $1');
/** Tous les mots ; un chiffre seul est un nombre entier : « 2 » ne trouve pas `matter:12`. */
export const trouve = (texte: string, q: string): boolean => plat(q).split(/\s+/).filter(Boolean).every((m) => (/^\d+$/.test(m) ? texte.split(/\D+/).includes(m) : texte.includes(m)));

const PILES = ['battery_pct', 'battery'];
/** Points lus par la liste : l'état, et la pile s'il y en a une. */
export const lus = (o: Objet): string[] => o.points.filter((p) => LUS[o.genre].includes(p.cle) || PILES.includes(p.cle)).map((p) => `${o.id}/${p.cle}`);
/** Comme sa tuile : son point principal est disponible ; sans aucun point, il n'a jamais été vu. */
export function joignable(o: Objet, lire: LirePoint): boolean {
  return o.points.length > 0 && LUS[o.genre].map((c) => lire(`${o.id}/${c}`)).find((v) => v !== undefined)?.d !== false;
}
export function rangees(r: Registre, lire: LirePoint): Rangee[] {
  const rang = new Map(r.zones.map((z, i) => [z.id, i])), nom = new Map(r.etages.map((e) => [e.id, e.nom]));
  return r.objets.map((o) => {
    const zone = r.zones.find((z) => z.id === o.lieu), p = PILES.map((c) => lire(`${o.id}/${c}`)?.v).find((v) => typeof v === 'number');
    return { o, zone, etage: zone ? (nom.get(zone.etage ?? '') ?? 'Dehors') : 'Sans lieu', joignable: joignable(o, lire), pile: typeof p === 'number' ? p : null };
  }).sort((a, b) => (rang.get(a.o.lieu ?? '') ?? 999) - (rang.get(b.o.lieu ?? '') ?? 999) || a.o.court.localeCompare(b.o.court, 'fr'));
}
export function filtrer(l: Rangee[], { q, vue, genre, etage }: Filtres): Rangee[] {
  const x = l.filter(({ o, zone, etage: e, joignable: j, pile }) => (vue === 'masques' ? o.masque : !o.masque || vue === 'injoignables') && (vue !== 'injoignables' || !j) && (vue !== 'piles' || pile !== null) && (!genre || o.genre === genre) && (!etage || e === etage)
    && trouve(plat([o.nom, o.court, zone?.nom, zone?.court, e, GENRES[o.genre], o.id.startsWith('ble:') ? '' : o.id].join(' ')), q));
  return vue === 'piles' ? [...x].sort((a, b) => a.pile! - b.pile!) : x;
}
/** Rangées voisines du même étage sous un titre ; les piles se lisent d'un seul tenant, de la plus basse à la plus haute. */
export function groupes(l: Rangee[], vue: Vue): [titre: string, rangees: Rangee[]][] {
  if (vue === 'piles') return l.length ? [['', l]] : [];
  const g = new Map<string, Rangee[]>();
  l.forEach((x) => g.set(x.etage, [...(g.get(x.etage) ?? []), x]));
  return [...g];
}
export function phrase(l: Rangee[]): string {
  const visibles = l.filter((x) => !x.o.masque), n = visibles.filter((x) => !x.joignable).length;
  return `${visibles.length} appareils, ${n === 0 ? 'tous répondent' : n === 1 ? 'un ne répond pas' : `${n} ne répondent pas`}.`;
}
