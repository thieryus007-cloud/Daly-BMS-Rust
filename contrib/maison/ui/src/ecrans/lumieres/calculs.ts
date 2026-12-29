/** Phrases et regroupements de l'écran Lumières : fonctions pures (docs/dashboards/ecrans/05-lumieres.md). */
import type { Lire } from '../../presenter';
import type { Automatisme, Objet, Registre } from '../../types';

const NOMBRES = ['Aucune', 'Une', 'Deux', 'Trois', 'Quatre', 'Cinq', 'Six', 'Sept', 'Huit', 'Neuf', 'Dix'];
const enLettres = (n: number) => NOMBRES[n] ?? String(n);

export type EtatLampe = 'allumee' | 'eteinte' | 'muette' | 'inconnue';
export function etatLampe(lire: Lire): EtatLampe {
  const v = lire('on');
  return !v || v.q === 'absente' || v.v === null ? 'inconnue' : !v.d ? 'muette' : v.v === true ? 'allumee' : 'eteinte';
}

/** « Deux lampes allumées. Une lampe ne répond pas. » Une lampe souvent coupée au mur n'est pas une anomalie. */
export function phraseLumieres(lampes: { etat: EtatLampe; intermittent: boolean }[]): string {
  const n = lampes.filter((l) => l.etat === 'allumee').length, muettes = lampes.filter((l) => l.etat === 'muette' && !l.intermittent).length;
  const dit = !lampes.some((l) => l.etat === 'allumee' || l.etat === 'eteinte') ? 'Aucune lampe ne répond pour l’instant.' : !n ? 'Toutes les lampes sont éteintes.' : `${enLettres(n)} lampe${n > 1 ? 's' : ''} allumée${n > 1 ? 's' : ''}.`;
  return muettes && !dit.startsWith('Aucune') ? `${dit} ${enLettres(muettes)} lampe${muettes > 1 ? 's' : ''} ne répond${muettes > 1 ? 'ent' : ''} pas.` : dit;
}

/** « 3 lampes éteintes. », « 2 lampes éteintes, Chambre 1 ne répond pas. » */
export function bilan(eteintes: number, muettes: string[]): string {
  const dit = eteintes ? `${eteintes} lampe${eteintes > 1 ? 's' : ''} éteinte${eteintes > 1 ? 's' : ''}` : 'Aucune lampe éteinte';
  return !muettes.length ? `${dit}.` : `${dit}, ${muettes.length > 1 ? `${muettes.slice(0, -1).join(', ')} et ${muettes.at(-1)} ne répondent` : `${muettes[0]} ne répond`} pas.`;
}

export interface Section { id: string; nom: string; lampes: Objet[] }
/** Par étage, du plus haut au plus bas, l'extérieur ensuite ; dans l'ordre des zones, puis du nom. */
export function sections(r: Registre): Section[] {
  const rang = new Map(r.zones.map((z, i) => [z.id, i])), lampes = r.objets.filter((o) => o.genre === 'lampe' && !o.masque);
  const etageDe = (o: Objet) => { const z = r.zones.find((x) => x.id === o.lieu); return z && !z.exterieur ? z.etage : z ? 'dehors' : null; };
  const places = [...r.etages].sort((a, b) => b.niveau - a.niveau).map((e) => ({ id: e.id as string | null, nom: e.nom }));
  return [...places, { id: 'dehors', nom: 'Extérieur' }, { id: null, nom: 'Sans pièce' }]
    .map(({ id, nom }) => ({ id: id ?? 'sans', nom, lampes: lampes.filter((o) => etageDe(o) === id).sort((a, b) => (rang.get(a.lieu ?? '') ?? 99) - (rang.get(b.lieu ?? '') ?? 99) || a.nom.localeCompare(b.nom, 'fr')) }))
    .filter((s) => s.lampes.length);
}
/** Lampes allumées de la maison, celles que « Tout éteindre » concerne. */
export const allumees = (r: Registre, lire: (id: string) => ReturnType<Lire>): Objet[] => sections(r).flatMap((s) => s.lampes).filter((o) => etatLampe((c) => lire(`${o.id}/${c}`)) === 'allumee');
/** Un capteur ou une heure allume cette lampe sans qu'on la touche. */
export const pilotee = (id: string, l: Automatisme[] | undefined): boolean => !!l?.some((a) => a.etat === 'actif' && a.sans_geste && a.objets.includes(id));

/** Fait `faire` sur chaque élément, `n` à la fois au plus ; rend les réponses dans l'ordre. */
export async function parPaquets<T, R>(l: T[], n: number, faire: (x: T) => Promise<R>): Promise<R[]> {
  const r: R[] = new Array(l.length); let i = 0;
  await Promise.all(Array.from({ length: Math.min(n, l.length) }, async () => { while (i < l.length) { const k = i++; r[k] = await faire(l[k]); } }));
  return r;
}
