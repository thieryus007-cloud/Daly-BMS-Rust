import { expect, test } from 'vitest';
import { direVie, effacees, niveau, place } from './calculs';

test('seuils du Pi5', () => {
  expect([69, 70, 80, 81, null].map((v) => niveau('cpu_c', v))).toEqual(['', 'attention', 'attention', 'fort', '']);
  for (const cle of ['disque_pct', 'nvme_pct'] as const) expect([79, 80, 90, 91].map((v) => niveau(cle, v))).toEqual(['', 'attention', 'attention', 'fort']);
  expect([niveau('cpu_pct', 100), niveau('memoire_pct', 99)]).toEqual(['', '']);
});
test('signe de vie', () => {
  const t = new Date(2026, 11, 27, 19, 0).getTime();
  expect(direVie('repond', t - 2000, '', t)).toBe('Répond, vu il y a 2 s');
  expect(direVie('repond', t - 2000, 'signal bon', t)).toBe('Signal bon, vu il y a 2 s');
  expect(direVie('muet', new Date(2026, 11, 27, 18, 42).getTime(), '', t)).toBe('Muet depuis 18:42');
  expect([direVie('muet', null, '', t), direVie('inconnu', t, '', t)]).toEqual(['Ne répond pas', 'Inconnu pour le moment']);
});
test('place et rotation des sauvegardes', () => {
  const x = (garder: number, ...o: number[]) => ({ garder, copies: o.map((octets, ts) => ({ ts, octets })) });
  expect(place([x(3, 30, 20), x(7), x(2, 5, 9, 4)])).toEqual({ prise: 68, pleine: 108 });
  expect([x(3, 1, 1, 1), x(2, 1, 1, 1), x(1, 1, 1, 1), x(7)].map(effacees)).toEqual([0, 2, 3, 0]);
});
