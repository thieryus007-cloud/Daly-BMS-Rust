import { expect, test } from 'vitest';
import type { Bloc, Ruban } from '../types';
import { avenir, bande, depuis, domaine, graduations, HEURE, jusqua, lecture, libelle, lignes, lumiere, morceaux, palier, QUART, rangees, serie, trait, encadrer, plafond } from './echelles';

const H = (h: number) => new Date(2026, 11, 27).getTime() + h * HEURE, T = H(13.3);
const NOMS = ['Lave-linge conseillé', 'Lave-linge', 'Linge'];
const bloc = (a: number, b: number, prevu = false, usage: Bloc['usage'] = 'eau'): Bloc => ({ usage, debut_ts: H(a), fin_ts: H(b), prevu, noms: NOMS });

test('échelles', () => {
  expect([palier(0), palier(2000), palier(4820), palier(9000), palier(17000)]).toEqual([2000, 2000, 6000, 10000, 20000]);
  expect([lignes(6000), lignes(4000), lignes(2000), lignes(10000)]).toEqual([[0, 2000, 4000, 6000], [0, 1000, 2000, 3000, 4000], [0, 1000, 2000], [0, 5000, 10000]]);
  expect(domaine('jour', T)).toEqual([H(0), H(24)]);
  expect(domaine('48h', T)).toEqual([T - 12 * HEURE, T + 36 * HEURE]);
  const [a, b] = domaine('jour', new Date(2026, 9, 25, 12).getTime());
  expect((b - a) / HEURE).toBe(25);
});

test('un trou ne se relie jamais, le passé rejoint le direct', () => {
  const l = serie([H(1), H(2), H(3), H(4)], [10, null, 30, 40]);
  expect(l[0].t).toBe(H(1) - QUART / 2);
  expect(morceaux(l).map((m) => m.map((p) => p.v))).toEqual([[10], [30, 40]]);
  expect(jusqua(l, H(3.5), 35).map((p) => p.v)).toEqual([10, null, 30, 35]);
  const retard = [{ t: H(1), v: 10 }, { t: H(1.25), v: null }];
  expect(jusqua(retard, H(1.4), 12).map((p) => p.v)).toEqual([10, 12]);
  expect(jusqua(retard, H(2), 12).map((p) => p.v)).toEqual([10, null, 12]);
  expect(depuis(l, H(3.5), 35).map((p) => p.v)).toEqual([35, 40]);
  expect(depuis(l, H(9), 35)).toEqual([]);
  expect(trait([{ t: 0, v: 1 }, { t: 1, v: 2 }, { t: 2, v: null }, { t: 3, v: 4 }], (x) => x, (y) => y)).toBe('M0.0 1.0L1.0 2.0');
  expect(bande([H(4)], [1], [3], H(3), 2, (t) => (t - H(3)) / HEURE, (v) => v)).toBe('M0.0 2.0L0.9 3.0L0.9 1.0L0.0 2.0Z');
});

test('graduations', () => {
  const X = ([a, b]: [number, number], l: number) => (t: number) => ((t - a) / (b - a)) * l, j = domaine('jour', T), q = domaine('48h', T);
  expect(graduations(j, 'jour', false, X(j, 900), T).map((g) => g.texte)).toEqual(['0 h', '3 h', '6 h', '9 h', '12 h', '15 h', '18 h', '21 h', '24 h']);
  expect(graduations(j, 'jour', true, X(j, 340), T).map((g) => g.texte)).toEqual(['0 h', '6 h', '18 h', '24 h']);
  expect(graduations(q, '48h', false, X(q, 900), T).map((g) => g.texte)).toEqual(['6 h', '18 h', 'demain', '6 h', '12 h', '18 h', '0 h']);
  // Le soir sur téléphone, « 24 h » laisse la place à l'heure.
  expect(graduations(j, 'jour', true, X(j, 276), H(20.2)).map((g) => g.texte)).toEqual(['0 h', '6 h', '12 h']);
});

test('blocs', () => {
  expect([libelle(NOMS, 160), libelle(NOMS, 90), libelle(NOMS, 40)]).toEqual(['Lave-linge conseillé', 'Lave-linge', '']);
  expect(rangees([bloc(14, 16), bloc(10, 12), bloc(11, 13), bloc(40, 41)], [H(0), H(24)]).map((b) => b.rang)).toEqual([0, 1, 0]);
  const l = avenir([bloc(12.5, 13.3), bloc(13.3, 14.25, true), bloc(14.5, 17, true, 'clim'), bloc(9, 10)], T);
  expect(l.map((x) => [x.enCours, x.bloc.usage, x.bloc.fin_ts])).toEqual([[true, 'eau', H(14.25)], [false, 'clim', H(17)]]);
});

test('lecture et lumière', () => {
  const r: Ruban = {
    pas_s: 900, debut_ts: 0, blocs: [],
    passe: { ts: [H(13), H(13.25)], soleil_w: [100, 200], soleil_prevu_w: [null, 50], maison_w: [1, 2], soc_pct: [80, null] },
    futur: { ts: [H(13.5), H(13.75)], soleil_w: [300, 10], soleil_bas_w: [0, 0], soleil_haut_w: [0, 0], maison_w: [3, 4], soc_pct: [81, 82] },
  };
  expect(lecture(r, H(13.2), T)).toMatchObject({ debut: H(13), prevu: false, soleil: 200, soc: null });
  expect(lecture(r, H(13.6), T)).toMatchObject({ prevu: true, soleil: 10, maison: 4 });
  expect(lecture(r, H(20), T)).toBeNull();
  expect(lumiere(r)).toEqual([[H(12.75), H(13.5)]]);
});

test('axes : un début de journée garde une échelle lisible', () => {
  expect([plafond([0.05, null], 4), plafond([], 4), plafond([12, 3], 4)]).toEqual([4, 4, undefined]);
  expect([encadrer([11.5, 11.7], 5), encadrer([3.4, 16.6], 5), encadrer([-2.1, null, 4], 5), encadrer([], 5)]).toEqual([[10, 20], [0, 20], [-5, 5], [0, 10]]);
});
