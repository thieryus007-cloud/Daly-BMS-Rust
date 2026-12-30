import { expect, test } from 'vitest';
import { attente, calee, caler, ligneA, type Calage } from './calage';

test('des positions à la seconde près donnent une position au dixième', () => {
  const vraie = (t: number) => t - 1000 + 12340; // le titre a commencé à une date quelconque
  let c: Calage | null = null, t = 1000;
  for (let i = 0; i < 9; i++) { c = caler(c, Math.floor(vraie(t) / 1000) * 1000, t, t + 20); t += attente(c, t); }
  expect(Math.abs(calee(c!, t) - vraie(t))).toBeLessThan(130);
  expect(attente(c!, t)).toBe(30000);
});
test('un saut dans le titre recommence le calage', () => {
  const c = caler(caler(null, 5000, 0, 10), 6000, 1000, 1010);
  expect(c.lectures).toBe(1);
  expect(caler(c, 90000, 2000, 2010)).toEqual({ bas: 87990, haut: 89000, lectures: 0 });
});
test('ligne en cours', () => {
  const l = [{ ms: 1000 }, { ms: 2000 }, { ms: 2000 }, { ms: 5000 }];
  expect([0, 1000, 2500, 9000].map((p) => ligneA(l, p))).toEqual([-1, 0, 2, 3]);
});
