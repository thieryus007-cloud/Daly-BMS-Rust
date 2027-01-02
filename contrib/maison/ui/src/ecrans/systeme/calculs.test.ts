import { expect, test } from 'vitest';
import type { AccesReseau } from '../../types';
import { apprentissage, direVie, effacees, etatReseau, niveau, perdants, place } from './calculs';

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
test('accès par appareil connu', () => {
  const t = new Date(2027, 0, 2, 14, 0).getTime(), un = (nom: string, connu: boolean, jours: number) => ({ id: nom, nom, nomme: true, connu, adresse: null, present: true, premier_ts: 0, dernier_ts: t - jours * 86400000, refuse_ts: null, services: [] });
  const r: AccesReseau = { marche: true, ferme: false, jusqua_ts: null, essai_expire: false, erreur: null, attend: false, appareils: [un('iPad', true, 0), un('Télé', false, 1), un('Ancien', false, 9)] };
  expect(etatReseau(r, t)).toMatch(/^Ouvert à tous/);
  expect(etatReseau({ ...r, essai_expire: true }, t)).toMatch(/^L’essai n’a pas été confirmé/);
  expect(etatReseau({ ...r, ferme: true, jusqua_ts: t + 600000 }, t)).toMatch(/jusqu’à 14:10/);
  expect(etatReseau({ ...r, ferme: true }, t)).toMatch(/^Réservé aux appareils connus/);
  expect(perdants(r, t)).toBe('Un appareil vu cette semaine perdrait l’accès : Télé.');
  expect(perdants({ ...r, appareils: [] }, t)).toMatch(/^Aucun appareil/);
});
test('apprentissage', () => {
  expect(apprentissage([{ jours: 8, faut: 10 }, { jours: 1, faut: 8 }])).toBe('2 appareils en apprentissage : encore 2 jours de mesures au moins.');
  expect(apprentissage([{ jours: 9, faut: 10 }])).toBe('1 appareil en apprentissage : encore 1 jour de mesures au moins.');
});
