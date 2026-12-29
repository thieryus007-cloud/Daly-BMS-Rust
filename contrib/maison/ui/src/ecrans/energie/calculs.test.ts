import { expect, test } from 'vitest';
import { cleJour, jourDe, jourLong, periodeDe } from '../../dates';
import { duree } from '../../format';
import type { JourEnergie } from '../../lecture';
import type { Batteries, Energie, Plan, Ruban } from '../../types';
import { autonomie, comparer, couverture, echelleCellules, faits, heuresDuPlan, partages, phraseEnergie, plusBas, plusHaut, prochaines, ranger, somme } from './calculs';

const H = (h: number) => new Date(2026, 11, 27).getTime() + h * 3600000, simple = (t: string) => t.replace(/[\u00a0\u202f]/g, ' ');
const E: Energie = { q: 'mesuree', soleil_w: 4820, maison_w: 1240, batterie_w: 3380, soc_pct: 94, soleil_jour_kwh: 10.6, soleil_prevu_kwh: 20, maison_jour_kwh: 11, charge_jour_kwh: 9, decharge_jour_kwh: 7, pleine_ts: H(14.5), bas: { soc_pct: 78, ts: H(33.75) }, niveau: 'abondante', niveau_detail: '', flux: { soleil_maison: 1240, soleil_batterie: 3380, batterie_maison: 0, pertes: 200 }, usages: [] };

test('phrase de l’en-tête, une par ligne du tableau', () => {
  const p = (x: Partial<Energie>, bridees: number | null = 0) => simple(phraseEnergie({ ...E, ...x }, bridees));
  expect(p({ soc_pct: null })).toBe('Une mesure manque : dernières valeurs connues.');
  expect(p({ maison_w: null })).toBe('Une mesure manque : dernières valeurs connues.');
  expect(p({ soleil_w: 0, batterie_w: -706 })).toBe('La maison vit sur la batterie : 710 W.');
  expect(p({ soleil_w: 620, maison_w: 1000, batterie_w: -400, flux: { soleil_maison: 620, soleil_batterie: 0, batterie_maison: 380, pertes: 0 } })).toBe('Le soleil couvre 62 % de la maison, la batterie fournit le reste.');
  expect(p({ batterie_w: 500 }, 2)).toBe('La batterie est pleine : une partie du soleil reste sans emploi.');
  expect(p({})).toBe('Le soleil couvre toute la maison et remplit la batterie.');
  expect(p({ batterie_w: 40 }, null)).toBe('Le soleil couvre toute la maison.');
  expect([autonomie(4300), autonomie(840), autonomie(null)].map((x) => x && simple(x))).toEqual(['environ 3 jours à ce rythme', 'environ 14 h à ce rythme', null]);
});

const ts = Array.from({ length: 192 }, (_, i) => H(13.25) + (i + 1) * 900000);
const plan = (soc: (t: number) => number, perdu: (t: number) => number = () => 0): Plan => ({
  emis_ts: H(13), ts, soleil_w: ts.map((t) => (new Date(t).getHours() > 7 && new Date(t).getHours() < 17 ? 2000 : 0)), maison_w: ts.map(() => 700), batterie_w: ts.map(() => 100), soc_pct: ts.map(soc), perdu_w: ts.map(perdu), chauffe_w: ts.map(() => 0),
  etat: ts.map((t) => (new Date(t).getHours() < 17 ? 'Au soleil' : 'Sur la batterie')), chauffe: [{ debut_ts: H(10), fin_ts: H(11) }, { debut_ts: H(36.5), fin_ts: H(38) }], lave_linge: [{ debut_ts: H(35), fin_ts: H(39), depart_ts: H(35.25), solaire_pct: 96, economise_wh: 680 }],
  prechauffage: [{ debut_ts: H(14.5), fin_ts: H(17), depart_ts: H(14.5), solaire_pct: 90, economise_wh: 0 }], resume: { soc_min_pct: 72, soc_min_ts: H(33), perdu_kwh: 1, chauffe_kwh: 3, cout_eur: 0, eur_kwh: 0.4, sous_reserve: false }, jours: [],
});

test('les prochaines 48 heures', () => {
  const l = prochaines(plan(() => 90, (t) => (t > H(15) && t <= H(16) ? 2900 : 0)), E, { kwh: 19.2, bas_kwh: 13, haut_kwh: 24 }, 20, H(13.3)).map((x) => simple(`${x.titre} | ${x.texte}`));
  expect(l).toEqual([
    'Batterie pleine vers 14:30 | puis environ 2,9 kWh de soleil sans emploi', 'Au plus bas : 78 % | demain vers 09:45, loin de la réserve de 20 %', 'Demain : 19 kWh de soleil | entre 13 et 24 kWh selon les nuages',
    'Eau chaude : demain 12:30 – 14:00 | créneau choisi par le plan', 'Lave-linge : départ conseillé demain à 11:15 | 96 % solaire, 0,7 kWh de soleil récupéré', 'Préchauffage : 14:30 – 17:00 | avec le soleil en trop',
  ]);
  const sans = { ...E, pleine_ts: null, bas: { soc_pct: 18, ts: H(20) } }, premier = (t: number) => prochaines(plan((x) => (x === H(15.75) ? 94 : x === H(38) ? 97 : 80)), sans, null, 20, t).map((x) => simple(`${x.titre} | ${x.texte}`));
  expect(premier(H(13.3)).slice(0, 2)).toEqual(['La batterie n’atteindra pas 100 % aujourd’hui | au plus haut 94 % vers 15:45', 'Au plus bas : 18 % | vers 20:00, sous la réserve de 20 %']);
  expect(premier(H(19))[0]).toBe('La batterie n’atteindra pas 100 % demain | au plus haut 97 % vers 14:00');
  expect(prochaines(undefined, sans, null, 20, H(19))).toHaveLength(1);
});

test('plan heure par heure', () => {
  const l = heuresDuPlan(plan((t) => (t === H(14) ? 91 : 80)), H(13.3));
  expect([l.length, l[0], l[4].etat]).toEqual([49, { debut: H(13), soleil: 2000, maison: 700, batterie: 100, soc: 91, etat: 'Au soleil' }, 'Sur la batterie']);
  expect(heuresDuPlan(plan(() => 80), H(20.5))[0].debut).toBe(H(20));
});

test('ce qui s’est passé', () => {
  const t = Array.from({ length: 96 }, (_, i) => H(0) + (i + 1) * 900000), v = (f: (h: number) => number | null) => t.map((x) => f((x - H(0)) / 3600000));
  const r: Ruban = { pas_s: 900, debut_ts: H(0), futur: { ts: [], soleil_w: [], soleil_bas_w: [], soleil_haut_w: [], maison_w: [], soc_pct: [] },
    passe: { ts: t, soleil_w: v((h) => (h > 8 && h <= 16 ? 1500 : 0)), soleil_prevu_w: v(() => null), maison_w: v((h) => (h === 19 ? 3100 : h === 3 ? null : 500)), soc_pct: v((h) => (h === 9 ? 72 : h >= 14 && h < 15 ? 99.2 : 85)) },
    blocs: [{ usage: 'eau', debut_ts: H(12), fin_ts: H(12) + 47 * 60000, prevu: false, noms: ['Eau chaude'] }, { usage: 'electro', debut_ts: H(10), fin_ts: H(10) + 80 * 60000, prevu: false, noms: ['Lave-linge'] }, { usage: 'eau', debut_ts: H(20), fin_ts: H(21), prevu: true, noms: ['Eau chaude'] }] };
  const l = (a: number) => faits(r, [H(0), H(24)], a, duree).map((x) => simple(`${(x.ts - H(0)) / 3600000} ${x.texte}`));
  expect(l(H(48))).toEqual(['8 Premier soleil', '9 Batterie au plus bas : 72 %', '10 Lave-linge, 1 h 20', '12 Eau chaude, 47 min', '14 Batterie pleine', '16 Dernier soleil', '18.75 Pointe de la maison : 3,10 kW']);
  expect(l(H(13)).some((x) => x.includes('Dernier'))).toBe(false);
});

test('jours et périodes', () => {
  expect([jourDe('2026-12-27'), jourDe('2026-02-30'), jourDe('hier'), jourDe(null)]).toEqual([H(0), null, null, null]);
  expect([jourLong(H(-20)), jourLong(new Date(2027, 0, 1).getTime())]).toEqual(['Samedi 26 décembre', 'Vendredi 1er janvier']);
  const s = periodeDe('semaine', null, H(13)), m = periodeDe('mois', '2026-10-05', H(13)), n = periodeDe('semaine', '2026-12-30', new Date(2027, 0, 2).getTime());
  expect([s.titre, s.jours[0], s.jours[6], s.precedente, s.suivante, s.avant.length]).toEqual(['21 – 27 décembre', '2026-12-21', '2026-12-27', '2026-12-14', null, 7]);
  expect([m.titre, m.jours.length, m.avant.length, m.precedente, m.suivante]).toEqual(['Octobre 2026', 31, 30, '2026-09-01', '2026-11-01']);
  expect(n.titre).toBe('28 décembre – 3 janvier');
  expect(periodeDe('semaine', '2030-01-01', H(13)).titre).toBe('21 – 27 décembre');
  expect(cleJour(H(23.9))).toBe('2026-12-27');
});

const jour = (n: number, v: Record<string, number | null>, complet = true): JourEnergie => ({ jour: `2026-12-${n}`, complet, valeurs: { maison_kwh: 20, pv_kwh: 20, clim_kwh: 10, eau_kwh: 3, autres_kwh: 5, ext_min_c: 5, ext_max_c: 13, ...v } });
test('comparer deux périodes', () => {
  const sem = (d: number, v: Record<string, number | null>, n = 7) => Array.from({ length: 7 }, (_, i) => (i < n ? jour(d + i, v) : undefined)), dire = (a: ReturnType<typeof sem>, b: ReturnType<typeof sem>) => comparer(a, b, 'semaine')?.map(simple);
  expect(dire(sem(21, { clim_kwh: 11.2, pv_kwh: 16.4, ext_min_c: 2, ext_max_c: 10 }), sem(14, {}))).toEqual(['La climatisation a pris 12 % de plus que la semaine précédente.', 'Le soleil a donné 18 % de moins.', 'Il a fait 3 °C de moins dehors.']);
  expect(dire(sem(21, { autres_kwh: 4 }), sem(14, {}))).toEqual(['Les autres usages ont pris 20 % de moins que la semaine précédente.']);
  expect(dire(sem(21, {}), sem(14, {}))).toEqual([]);
  expect(dire(sem(21, {}), sem(14, {}, 3))).toBeUndefined();
  // Le jour en cours, incomplet, ne compte pas : quatre jours contre quatre.
  expect(dire([...sem(21, { clim_kwh: 11 }, 4).slice(0, 4), jour(25, { clim_kwh: 0 }, false), undefined, undefined], sem(14, {}))).toEqual(['La climatisation a pris 10 % de plus que la semaine précédente.']);
});

test('une année : douze mois', () => {
  const a = periodeDe('annee', '2026-05-12', H(13)), v = periodeDe('annee', '2025-05-12', H(13));
  expect([a.titre, a.jours.length, a.jours[0], a.jours[11], a.avant[0], a.precedente, a.suivante, v.suivante]).toEqual(['2026', 12, '2026-01', '2026-12', '2025-01', '2025-01-01', null, '2026-01-01']);
  const mois = (n: number, an: number, pv: number, jours = 30): JourEnergie => ({ jour: `${an}-${String(n).padStart(2, '0')}`, complet: jours === 30, compte: [jours, 30], valeurs: { maison_kwh: 600, pv_kwh: pv, clim_kwh: 100, ext_min_c: an === 2027 ? 0 : 10, ext_max_c: 20 } });
  const avant = Array.from({ length: 12 }, (_, i) => mois(i + 1, 2026, 500)), ici = avant.map((_, i) => (i < 3 ? mois(i + 1, 2027, i === 2 ? 9999 : 600, i === 2 ? 12 : 30) : undefined));
  // Le mois de mars, incomplet, ne compte pas ; la température non plus.
  expect(comparer(ici, avant, 'annee')?.map(simple)).toEqual(['Le soleil a donné 20 % de plus.']);
  expect(comparer(ici, avant.map((m, i) => (i < 5 ? m : undefined)), 'annee')).toBeNull();
  expect(simple(couverture(['2026-11', '2026-12'], [undefined, { ...mois(12, 2026, 1, 9), compte: [9, 31] }])!)).toBe('9 jours sur 61');
  expect([couverture(['2026-12-01', '2026-12-02'], [jour(1, {}), jour(2, {})]), simple(couverture(['2026-12-01', '2026-12-02'], [undefined, jour(2, {})])!)]).toEqual([null, '1 jour sur 2']);
  expect([plusHaut([jour(24, { pv_kwh: 22 }), undefined, jour(26, { pv_kwh: 27.8 }), jour(27, { pv_kwh: null })], 'pv_kwh'), plusHaut([undefined], 'pv_kwh')]).toEqual([{ v: 27.8, jour: '2026-12-26' }, null]);
});

test('sommes, partage, cellules', () => {
  const l = ranger(['2026-12-20', '2026-12-21', '2026-12-22'], [jour(21, { soc_min_pct: 77 }), jour(22, { soc_min_pct: 61, eau_kwh: null })]);
  expect([l[0], somme(l, 'maison_kwh'), somme(l, 'eau_kwh'), somme(l, 'froid_kwh'), plusBas(l)]).toEqual([undefined, 40, 3, null, { pct: 61, jour: '2026-12-22' }]);
  const b = (a: number[]) => ({ packs: a.map((x, i) => ({ id: i + 1, court: `${i}`, capacite_ah: [360, 320, 620][i], courant_a: x })) }) as unknown as Batteries;
  expect(partages(b([-7.4, -3.4, -2.8])).map((p) => [Math.round(p.capacite), Math.round(p.courant!)])).toEqual([[28, 54], [25, 25], [48, 21]]);
  expect(partages(b([0.2, -0.1, 0.3])).every((p) => p.courant === null)).toBe(true);
  const [x, y] = echelleCellules([3.321, null, 3.322])!, [z, w] = echelleCellules([3.3, 3.34])!;
  expect([y - x, z, w].map((n) => Number(n.toFixed(4)))).toEqual([0.02, 3.295, 3.345]);
  expect(echelleCellules([null])).toBeNull();
});
