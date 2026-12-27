/** Géométrie du ruban : fonctions pures (docs/dashboards/04-composants.md § 6). */
import { minuit } from '../format';
import type { Bloc, Nombre, Ruban } from '../types';

export const QUART = 900000, HEURE = 3600000;
export const GOUTTIERE = 36, DROITE = 14, HAUT = 12, ZERO = 134, SOC_HAUT = 156, SOC_BAS = 192, BLOCS = 208;
export type Periode = 'jour' | '48h';

/** Plus petit de 2, 4, 6, 8, 10, 12, 15 kW qui contient la plus grande puissance affichée. */
export const palier = (max: number): number => [2000, 4000, 6000, 8000, 10000, 12000, 15000].find((p) => max <= p) ?? Math.ceil(max / 5000) * 5000;
/** 2 à 4 intervalles, à des kW entiers. */
export function lignes(p: number): number[] {
  const n = [3, 4, 2].find((k) => (p / k) % 1000 === 0) ?? 3;
  return Array.from({ length: n + 1 }, (_, i) => (p / n) * i);
}
export const domaine = (periode: Periode, maintenant: number): [number, number] => (periode === 'jour' ? [minuit(maintenant), minuit(maintenant, 1)] : [maintenant - 12 * HEURE, maintenant + 36 * HEURE]);

export interface Point { t: number; v: Nombre }
/** Une puissance est la moyenne de son quart d'heure : elle se dessine au milieu. */
export const serie = (ts: number[], v: Nombre[], decalage = QUART / 2): Point[] => ts.map((t, i) => ({ t: t - decalage, v: v[i] ?? null }));

/** Passé jusqu'à maintenant, où il rejoint la valeur directe. Le dernier quart, relevé quelques instants après
 *  sa fin, manque un moment : ce n'est pas un trou. Au-delà de deux quarts, c'en est un. */
export function jusqua(l: Point[], maintenant: number, direct: Nombre): Point[] {
  const p = l.filter((q) => q.t < maintenant);
  while (p.length && p[p.length - 1].v === null && p[p.length - 1].t > maintenant - 2 * QUART) p.pop();
  return [...p, { t: maintenant, v: direct }];
}
/** Avenir depuis maintenant, qui repart de la valeur directe ; vide sans prévision. */
export function depuis(l: Point[], maintenant: number, direct: Nombre): Point[] {
  const f = l.filter((p) => p.t > maintenant);
  return f.length ? [{ t: maintenant, v: direct }, ...f] : [];
}

/** Morceaux sans trou : une valeur `null` coupe le trait. */
export function morceaux(l: Point[]): { t: number; v: number }[][] {
  const r: { t: number; v: number }[][] = [[]];
  for (const p of l) {
    if (p.v !== null && Number.isFinite(p.v)) r[r.length - 1].push({ t: p.t, v: p.v });
    else if (r[r.length - 1].length) r.push([]);
  }
  return r.filter((m) => m.length > 0);
}
type Echelle = (x: number) => number;
const f1 = (x: number) => x.toFixed(1);
export const trait = (l: Point[], X: Echelle, Y: Echelle): string => morceaux(l).filter((m) => m.length > 1).map((m) => m.map((p, i) => `${i ? 'L' : 'M'}${f1(X(p.t))} ${f1(Y(p.v))}`).join('')).join('');
export const aire = (l: Point[], X: Echelle, Y: Echelle, base: number): string => morceaux(l).filter((m) => m.length > 1).map((m) => `${trait(m, X, Y)}L${f1(X(m[m.length - 1].t))} ${base}L${f1(X(m[0].t))} ${base}Z`).join('');
/** Fourchette entre deux courbes, qui part d'un point commun. */
export function bande(ts: number[], bas: number[], haut: number[], maintenant: number, direct: Nombre, X: Echelle, Y: Echelle): string {
  const h = depuis(serie(ts, haut), maintenant, direct), b = depuis(serie(ts, bas), maintenant, direct);
  if (h.length < 2 || direct === null) return '';
  return `${trait(h, X, Y)}${b.reverse().map((p) => `L${f1(X(p.t))} ${f1(Y(p.v ?? 0))}`).join('')}Z`;
}

export interface Graduation { t: number; texte: string; minuit: boolean }
/** Heures écrites sous l'axe ; celles qui touchent « maintenant » disparaissent. */
export function graduations([a, b]: [number, number], periode: Periode, etroit: boolean, X: Echelle, maintenant: number): Graduation[] {
  const pas = (periode === 'jour' ? 3 : 6) * (etroit ? 2 : 1), r: Graduation[] = [];
  for (let j = 0; j < 4; j++) {
    for (let h = 0; h < 24; h += pas) {
      const d = new Date(minuit(a, j)); d.setHours(h);
      const t = d.getTime();
      if (t < a || t > b) continue;
      const texte = h > 0 ? `${h} h` : periode === 'jour' ? (t === b ? '24 h' : '0 h') : t === minuit(maintenant, 1) ? 'demain' : '0 h';
      r.push({ t, texte, minuit: h === 0 });
    }
  }
  // Aux deux bords, l'heure s'écrit vers l'intérieur : son milieu est décalé d'autant.
  return r.filter(({ t }) => Math.abs(X(t) + (t === a ? 12 : t === b ? -12 : 0) - X(maintenant)) > 40);
}

/** Périodes de lumière : soleil prévu au-dessus de 20 W, une par jour. */
export function lumiere(r: Ruban): [number, number][] {
  const passe = r.passe.ts.map((t, i): [number, number] => [t, r.passe.soleil_prevu_w[i] ?? r.passe.soleil_w[i] ?? 0]);
  const futur = r.futur.ts.map((t, i): [number, number] => [t, r.futur.soleil_w[i]]), s: [number, number][] = [];
  for (const [t, w] of [...passe, ...futur]) {
    if (w <= 20) continue;
    const d = s[s.length - 1];
    if (d && t - d[1] < 4 * HEURE) d[1] = t; else s.push([t - QUART, t]);
  }
  return s;
}

/** Haut d'un axe qui part de 0 : au moins `mini`, pour qu'un début de journée ne grossisse pas des miettes. */
export const plafond = (v: Nombre[], mini: number): number | undefined => (Math.max(0, ...v.map((x) => x ?? 0)) < mini ? mini : undefined);
/** Bornes d'un axe libre, sur des multiples de `pas`, écartées d'au moins deux pas. */
export function encadrer(v: Nombre[], pas: number): [number, number] {
  const l = v.filter((x): x is number => x !== null), bas = Math.floor(Math.min(...(l.length ? l : [0])) / pas) * pas;
  return [bas, Math.max(bas + 2 * pas, Math.ceil(Math.max(...(l.length ? l : [0])) / pas) * pas)];
}

/** Le plus long nom qui tient dans la largeur, sinon aucun. */
export const libelle = (noms: string[], largeur: number): string => noms.find((n) => largeur > n.length * 6.5 + 14) ?? '';
/** Blocs visibles, avec leur rangée : la deuxième seulement s'ils se chevauchent. */
export function rangees(blocs: Bloc[], [a, b]: [number, number]): (Bloc & { rang: 0 | 1 })[] {
  let fin = -Infinity;
  return blocs.filter((x) => x.fin_ts > a && x.debut_ts < b).sort((x, y) => x.debut_ts - y.debut_ts).map((x) => {
    if (x.debut_ts < fin) return { ...x, rang: 1 as const };
    fin = x.fin_ts;
    return { ...x, rang: 0 as const };
  });
}
/** Usages en cours puis à venir, pour les puces du téléphone. Un bloc en cours prend la fin prévue. */
export function avenir(blocs: Bloc[], maintenant: number): { bloc: Bloc; enCours: boolean }[] {
  const cours: { bloc: Bloc; enCours: boolean }[] = [], pris = new Set<Bloc>();
  for (const x of blocs.filter((y) => !y.prevu && y.fin_ts >= maintenant - 120000)) {
    const suite = blocs.find((y) => y.prevu && y.usage === x.usage && Math.abs(y.debut_ts - x.fin_ts) < 120000);
    if (suite) { pris.add(suite); cours.push({ bloc: { ...x, fin_ts: suite.fin_ts }, enCours: true }); }
  }
  const suivants = blocs.filter((x) => x.prevu && !pris.has(x) && x.fin_ts > maintenant).sort((x, y) => x.debut_ts - y.debut_ts);
  return [...cours, ...suivants.map((bloc) => ({ bloc, enCours: false }))];
}

export interface Lecture { t: number; debut: number; prevu: boolean; soleil: Nombre; maison: Nombre; soc: Nombre }
/** Valeurs du quart d'heure qui contient `t`. */
export function lecture(r: Ruban, t: number, maintenant: number): Lecture | null {
  const prevu = t > maintenant, l = prevu ? r.futur : r.passe, i = l.ts.findIndex((x) => x >= t), k = i < 0 ? l.ts.length - 1 : i;
  if (k < 0 || Math.abs(l.ts[k] - t) > 2 * QUART) return null;
  return { t: l.ts[k] - QUART / 2, debut: l.ts[k] - QUART, prevu, soleil: l.soleil_w[k] ?? null, maison: l.maison_w[k] ?? null, soc: l.soc_pct[k] ?? null };
}
