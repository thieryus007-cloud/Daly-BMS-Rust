import { expect, test } from 'vitest';
import { basculement, estSombre } from './theme';

test('un appui change toujours l’aspect, et revient à l’automatique quand il suffit', () => {
  for (const appareil of [true, false]) for (const sombre of [true, false]) expect(estSombre(basculement(sombre, appareil), appareil)).toBe(!sombre);
  expect([basculement(false, false), basculement(true, false), basculement(true, true), basculement(false, true)]).toEqual(['sombre', 'auto', 'clair', 'auto']);
});
