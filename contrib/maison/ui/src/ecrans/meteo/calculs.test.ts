import { expect, test } from 'vitest';
import type { MeteoJour } from '../../types';
import { direction, iconeCiel, place, uvEnMots } from './calculs';

const jour = (min_c: number | null, max_c: number | null) => ({ min_c, max_c }) as MeteoJour;

test('vent : le côté d’où il vient', () => {
  expect([0, 44, 90, 200, 337, 359, 720].map(direction)).toEqual(['nord', 'nord-est', 'est', 'sud', 'nord-ouest', 'nord', 'nord']);
  expect(direction(null)).toBeNull();
});
test('nuit et ciel clair : la lune', () => { expect([iconeCiel('clair'), iconeCiel('clair', true), iconeCiel('pluie', true)]).toEqual(['sun', 'moon', 'cloud-rain']); });
test('indice UV', () => { expect([0, 2.9, 3, 7.9, 8, 11].map(uvEnMots)).toEqual(['faible', 'faible', 'modéré', 'fort', 'très fort', 'extrême']); });
test('étendue d’un jour sur l’échelle de tous', () => {
  const l = [jour(0, 10), jour(5, 20), jour(20, 20), jour(null, 3)];
  expect(l.map((j) => place(j, l))).toEqual([{ gauche: 0, largeur: 50 }, { gauche: 25, largeur: 75 }, { gauche: 94, largeur: 6 }, null]);
  expect(place(jour(4, 4), [jour(4, 4)])).toBeNull();
});
