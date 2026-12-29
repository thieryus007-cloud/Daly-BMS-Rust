import { expect, test } from 'vitest';
import { direVie, niveau } from './calculs';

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
