import { expect, test } from 'vitest';
import * as f from './format';

const T = new Date(2026, 11, 27, 13, 20).getTime(), h = 3600000;
const lisible = (s: string) => s.replace(/\u00a0/g, ' ').replace(/\u202f/g, "'");

test('grandeurs', () => {
  const cas: [string, string][] = [
    [f.puissance(47.4), '47 W'], [f.puissance(437), '440 W'], [f.puissance(1238), '1,24 kW'], [f.puissance(-440), '−440 W'], [f.puissance(996), '1,00 kW'], [f.puissance(0), '0 W'], [f.puissance(-0.3), '0 W'],
    [f.puissanceSignee(3380), '+3,38 kW'], [f.puissanceSignee(-440), '−440 W'], [f.energie(12.94), '12,9 kWh'], [f.energie(240.2), '240 kWh'],
    [f.temperature(14.83), '14,8 °C'], [f.consigne(20), '20 °C'], [f.pourcent(84.6), '85 %'], [f.tensionPack(53.14), '53,1 V'], [f.tensionCellule(3.3221), '3,322 V'], [f.ecart(12.4), '12 mV'],
    [f.courant(-13.34), '−13,3 A'], [f.irradiance(540.2), '540 W/m²'], [f.argent(3.2), '3,20 €'], [f.argent(48.3), '48 €'], [f.nombre(12345), "12'345"],
  ];
  for (const [vu, attendu] of cas) expect(lisible(vu)).toBe(attendu);
});
test('une valeur inconnue n’est jamais zéro', () => {
  for (const g of [f.puissance, f.energie, f.temperature, f.pourcent, f.argent, f.puissanceSignee, f.duree]) expect(g(null)).toBe('—');
  expect([f.nombre(undefined), f.nombre(NaN), f.heure(null, T), f.age(null, T)]).toEqual(['—', '—', '—', '—']);
});
test('heures, durées, âges', () => {
  expect([T - h, T - 19 * h, T - 30 * h - 24 * h, T - 24 * h * 160, T + 20 * h, T + 44 * h].map((t) => f.heure(t, T))).toEqual(['12:20', 'hier 18:20', 'ven. 07:20', '20/07', 'demain 09:20', 'mar. 09:20']);
  expect([47 * 60000, 200 * 60000, 2 * h, 55 * h].map(f.duree).map(lisible)).toEqual(['47 min', '3 h 20', '2 h', '2 j']);
  expect([T - 4000, T - 34 * 60000, T - 26 * h].map((t) => lisible(f.age(t, T)))).toEqual(['il y a 4 s', 'il y a 34 min', 'hier 11:20']);
});
