/** Radars de présence : phrases et géométrie, fonctions pures (docs/dashboards/ecrans/15-presence.md). */
import { heure, nombre } from '../../format';
import type { CibleRadar, PieceRadar, Radar, ZoneRadar } from '../../types';

export const compter = (n: number) => (n > 1 ? `${n} personnes` : 'Une personne');
export const metres = (x: number, d = 1) => `${nombre(x, d)}\u00a0m`;
const a = (ts: number | null, maintenant: number) => { const t = heure(ts, maintenant); return /^\d\d\//.test(t) ? `le ${t}` : t; };

/** Un silence n'est jamais une absence : il se dit tel quel. */
export function phraseRadar(r: Radar, maintenant: number): string {
  if (r.etat === 'attente') return 'En attente de la première mesure.';
  if (r.etat === 'muet') return `Ne répond plus depuis ${a(r.depuis, maintenant)}. On ne sait pas s’il y a quelqu’un.`;
  if (r.etat === 'fige') return `Le radar ne mesure plus depuis ${a(r.depuis, maintenant)}. On ne sait pas s’il y a quelqu’un.`;
  if (r.presence === null) return 'Première mesure en cours.';
  const depuis = r.presence_ts ? ` depuis ${a(r.presence_ts, maintenant)}` : '';
  return r.presence ? `${compter(r.personnes ?? 1)}${depuis}.` : `Personne${depuis}.`;
}
/** La même chose en deux ou trois mots, pour une carte. */
export function etatRadar(r: Radar, maintenant: number): string {
  if (r.etat === 'muet') return `Muet depuis ${a(r.depuis, maintenant)}`;
  if (r.etat === 'fige') return `Arrêté depuis ${a(r.depuis, maintenant)}`;
  if (r.etat === 'attente' || r.presence === null) return 'En attente';
  return r.presence ? compter(r.personnes ?? 1) : r.presence_ts ? `Personne depuis ${a(r.presence_ts, maintenant)}` : 'Personne';
}
/** Deux radars dans une même pièce voient les mêmes personnes : la pièce compte pour le plus grand des deux. */
export function compterTous(l: Radar[]): number {
  const parPiece = new Map<string, number>();
  for (const r of l) parPiece.set(r.lieu ?? `radar:${r.id}`, Math.max(parPiece.get(r.lieu ?? `radar:${r.id}`) ?? 0, r.personnes ?? 0));
  return [...parPiece.values()].reduce((s, n) => s + n, 0);
}
export function phraseTous(l: Radar[]): string {
  if (!l.length) return 'Aucun radar pour l’instant.';
  const vus = l.filter((r) => r.etat === 'direct'), n = compterTous(vus), muets = l.filter((r) => r.etat === 'muet' || r.etat === 'fige').length;
  const qui = !vus.length ? '' : n ? `${compter(n)} en ce moment.` : 'Personne en ce moment.', silence = muets ? (muets === 1 ? 'Un radar ne répond pas.' : `${muets} radars ne répondent pas.`) : '';
  return [qui, silence].filter(Boolean).join(' ') || 'En attente des premières mesures.';
}

// ── Plan vu de dessus, tourné par quarts de tour ────────────────────────────────────────

export const quart = (q: number) => ((q % 4) + 4) % 4;
export const taille = (p: PieceRadar, q: number): [largeur: number, hauteur: number] => (quart(q) % 2 ? [p.longueur_m, p.largeur_m] : [p.largeur_m, p.longueur_m]);
/** Point de la pièce sur le plan tourné, et retour. */
export function tourner(u: number, v: number, p: PieceRadar, q: number): [number, number] {
  const { largeur_m: L, longueur_m: l } = p;
  return ([[u, v], [l - v, u], [L - u, l - v], [v, L - u]] as [number, number][])[quart(q)];
}
export function detourner(x: number, y: number, p: PieceRadar, q: number): [number, number] {
  const { largeur_m: L, longueur_m: l } = p;
  return ([[x, y], [y, l - x], [L - x, l - y], [L - y, x]] as [number, number][])[quart(q)];
}
export interface Rect { x: number; y: number; w: number; h: number }
/** Rectangle tourné, coupé aux murs ; `null` s'il est entièrement dehors. */
export function rectangle(z: Pick<ZoneRadar, 'u1' | 'v1' | 'u2' | 'v2'>, p: PieceRadar, q: number): Rect | null {
  const [a1, b1] = tourner(z.u1, z.v1, p, q), [a2, b2] = tourner(z.u2, z.v2, p, q), [W, H] = taille(p, q);
  const x1 = Math.max(0, Math.min(a1, a2)), y1 = Math.max(0, Math.min(b1, b2)), x2 = Math.min(W, Math.max(a1, a2)), y2 = Math.min(H, Math.max(b1, b2));
  return x2 - x1 > 0.001 && y2 - y1 > 0.001 ? { x: x1, y: y1, w: x2 - x1, h: y2 - y1 } : null;
}

/** La portée dépasse-t-elle le coin le plus éloigné ? Son cercle est alors hors du plan. */
export function porteeEntiere(r: Radar): boolean {
  if (!r.piece || !r.radar || r.portee_m === null) return false;
  const { largeur_m: L, longueur_m: l } = r.piece, [u, v] = r.radar;
  return r.portee_m >= Math.hypot(Math.max(u, L - u), Math.max(v, l - v));
}
export const vitesse = (c: Pick<CibleRadar, 'vu' | 'vv'>) => Math.hypot(c.vu, c.vv);
/** « à 1,9 m du radar, se déplace » */
export function direCible(c: CibleRadar, r: Radar): string {
  if (!c.dedans) return 'derrière un mur, non comptée';
  const d = r.radar ? Math.hypot(c.u - r.radar[0], c.v - r.radar[1]) : 0;
  return `${d < 0.35 ? (r.piece?.mur ? 'contre le radar' : 'sous le radar') : `à ${metres(d)} du radar`}, ${vitesse(c) > 0.15 ? 'se déplace' : 'immobile'}`;
}
/** Traînées : les dernières places de chaque cible, tant qu'elle est suivie. Un saut de plus de 1,5 m est une autre personne. */
export type Traces = Map<number, [u: number, v: number][]>;
export function suivre(avant: Traces, cibles: CibleRadar[], max = 24): Traces {
  return new Map(cibles.map((c) => {
    const l = avant.get(c.id) ?? [], d = l.at(-1);
    if (d && Math.hypot(d[0] - c.u, d[1] - c.v) > 1.5) return [c.id, [[c.u, c.v]]];
    return [c.id, d && d[0] === c.u && d[1] === c.v ? l : [...l, [c.u, c.v] as [number, number]].slice(-max)];
  }));
}

// ── Vue en volume ───────────────────────────────────────────────────────────────────────

/** Projection parallèle : la pièce tourne autour de son centre (`azimut`, en degrés), vue de 30° au-dessus. */
export function projeter(p: PieceRadar, azimut: number): (u: number, v: number, h: number) => [number, number] {
  const t = (azimut * Math.PI) / 180, c = Math.cos(t), s = Math.sin(t);
  return (u, v, h) => { const x = u - p.largeur_m / 2, y = v - p.longueur_m / 2; return [x * c - y * s, (x * s + y * c) * 0.5 - Math.max(0, h) * 0.866]; };
}
/** Murs du fond : ceux qu'on voit de l'intérieur, dessinés avant les personnes. */
export function mursDuFond(p: PieceRadar, azimut: number): [u1: number, v1: number, u2: number, v2: number][] {
  const { largeur_m: L, longueur_m: l } = p, pr = projeter(p, azimut), centre = pr(L / 2, l / 2, 0)[1];
  return ([[0, 0, L, 0], [L, 0, L, l], [L, l, 0, l], [0, l, 0, 0]] as [number, number, number, number][]).filter(([a1, b1, a2, b2]) => (pr(a1, b1, 0)[1] + pr(a2, b2, 0)[1]) / 2 < centre - 0.001);
}

// ── Carte des positions ─────────────────────────────────────────────────────────────────

export interface CartePositions { pas_m: number; carres: [x: number, y: number, secondes: number][]; premier_ts: number | null }
/** 0 à 1 ; en racine, pour que les passages brefs se voient à côté d'un fauteuil. */
export const force = (s: number, max: number) => (max > 0 ? Math.sqrt(s / max) : 0);
export const direTemps = (s: number) => (s < 60 ? `${Math.round(s)} s` : s < 3600 ? `${Math.round(s / 60)} min` : `${nombre(s / 3600, 1)} h`);

// ── Zones ───────────────────────────────────────────────────────────────────────────────

const dixieme = (x: number) => Math.round(x * 10) / 10;
/** Rectangle tracé du doigt, de n'importe quel coin, au dixième de mètre et dans la pièce. */
export function tracer(d: [number, number], f: [number, number], p: PieceRadar): Pick<ZoneRadar, 'u1' | 'v1' | 'u2' | 'v2'> {
  const dans = (x: number, max: number) => dixieme(Math.min(max, Math.max(0, x)));
  const [u1, u2] = [dans(d[0], p.largeur_m), dans(f[0], p.largeur_m)].sort((x, y) => x - y), [v1, v2] = [dans(d[1], p.longueur_m), dans(f[1], p.longueur_m)].sort((x, y) => x - y);
  return { u1, v1, u2, v2 };
}
/** Bords d'une zone tels qu'on les lit sur le plan tourné : gauche, haut, droite, bas ; et retour. */
export function bords(z: Pick<ZoneRadar, 'u1' | 'v1' | 'u2' | 'v2'>, p: PieceRadar, q: number): [number, number, number, number] {
  const [a1, b1] = tourner(z.u1, z.v1, p, q), [a2, b2] = tourner(z.u2, z.v2, p, q);
  return [Math.min(a1, a2), Math.min(b1, b2), Math.max(a1, a2), Math.max(b1, b2)].map((x) => Math.round(x * 100) / 100) as [number, number, number, number];
}
export function depuisBords([g, h, d, b]: number[], p: PieceRadar, q: number): Pick<ZoneRadar, 'u1' | 'v1' | 'u2' | 'v2'> {
  const [a1, b1] = detourner(g, h, p, q), [a2, b2] = detourner(d, b, p, q), c = (x: number) => Math.round(x * 100) / 100;
  return { u1: c(Math.min(a1, a2)), v1: c(Math.min(b1, b2)), u2: c(Math.max(a1, a2)), v2: c(Math.max(b1, b2)) };
}
/** Pourquoi cette zone ne peut pas partir ; `null` : elle peut. */
export function defautZone(z: ZoneRadar, genre: Radar['genre_zone'], radar: number[] | null): string | null {
  if (!z.active) return null;
  if (z.u2 - z.u1 < 0.2 || z.v2 - z.v1 < 0.2) return 'Une zone fait au moins 20 cm de côté.';
  if (genre === 'surveillee' && radar && (radar[0] - z.u1 < 0.2 || z.u2 - radar[0] < 0.2 || radar[1] - z.v1 < 0.2 || z.v2 - radar[1] < 0.2)) return 'La zone surveillée doit entourer le radar, à 20 cm au moins de chaque côté.';
  return null;
}
export const NOM_ZONE = { surveillee: 'Zone surveillée', ignoree: 'Zone ignorée' } as const;

/** Une adresse IP de la maison : tout ce qu'il faut pour ajouter un radar. */
export const adresseValide = (t: string) => /^(\d{1,3})(\.\d{1,3}){3}(:\d+)?$/.test(t.trim()) && t.trim().split(':')[0].split('.').every((x) => Number(x) <= 255);
export const signal = (dbm: number | null) => (dbm === null ? '—' : dbm >= -60 ? 'Très bon' : dbm >= -70 ? 'Bon' : dbm >= -80 ? 'Moyen' : 'Faible');
export const ABSENCES = [['10', '10 s'], ['30', '30 s'], ['60', '1 min'], ['120', '2 min'], ['300', '5 min'], ['900', '15 min']] as const;
