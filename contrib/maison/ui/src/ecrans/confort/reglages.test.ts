import { expect, test } from 'vitest';
import type { Reglage } from '../../types';
import { choix, direValeur, incoherence } from './reglages';

const net = (t?: string) => t?.replace(/[\u00a0\u202f]/g, ' ');
const r = (bloc: string, cle: Reglage['cle'], valeur: Reglage['valeur'], plus: Partial<Reglage> = {}): Reglage => ({ bloc, libelle: bloc, cle, genre: typeof valeur === 'boolean' ? 'case' : 'curseur', valeur, min: 0, max: 100, pas: 1, unite: '%', ...plus });
const p = (n: string, v: number) => r(n, 'priorite', v, { libelle: `Priorité de Shorai-${n}, chambre`, min: 1, max: 3, unite: null });

test('valeurs écrites', () => {
  expect([direValeur(r('a', null, 95), 95), direValeur(r('a', null, 0.5, { pas: 0.5, unite: 'W' }), 0.5), direValeur(r('a', null, 900, { unite: 'W' }), 1500), direValeur(p('31', 1), 1), direValeur(r('a', null, true), false)].map(net)).toEqual(['95 %', '0,5 W', '1 500 W', '1', 'Non']);
  expect([choix(p('31', 1)), choix(r('a', null, 5)), choix(r('a', null, true))]).toEqual([[1, 2, 3], null, null]);
});
test('réglages qui vont ensemble', () => {
  const haut = r('haut', 'turbo_haut', 98), bas = r('bas', 'turbo_bas', 96), eau = [haut, bas];
  expect([incoherence(eau, haut, 97), incoherence(eau, bas, 97), incoherence(eau, r('x', null, 1), 50)]).toEqual([null, null, null]);
  expect(net(incoherence(eau, haut, 96)?.phrase)).toBe('Le turbo doit démarrer au-dessus de 96 %, la charge jusqu’à laquelle il est tenu.');
  expect(net(incoherence(eau, bas, 98)?.phrase)).toBe('Le turbo doit s’arrêter sous 98 %, la charge à laquelle il démarre.');
  const budget = r('b', 'budget', 900, { unite: 'W' }), depart = r('d', 'depart', 750, { unite: 'W' }), l = [budget, depart, p('31', 2), p('32', 1)];
  expect([incoherence(l, budget, 750), incoherence(l, depart, 900)]).toEqual([null, null]);
  expect(net(incoherence(l, budget, 700)?.phrase)).toContain('750 W');
  expect(net(incoherence(l, depart, 950)?.phrase)).toContain('900 W');
  expect(incoherence(l, l[2], 3)).toBeNull();
  expect(incoherence(l, l[2], 1)).toEqual({ phrase: 'Shorai-32, chambre a déjà cette priorité.', avec: l[3] });
});
