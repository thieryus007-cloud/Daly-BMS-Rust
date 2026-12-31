import { expect, test } from 'vitest';
import type { Alarme, ATraiter, Evenement } from '../../types';
import { critiques, idAlarme, phraseAlarmes, ranger, terminees } from './calculs';

const T = new Date(2026, 11, 27, 14).getTime();
const a = (regle: string, plus: Partial<Alarme> = {}): Alarme => ({ regle, instance: '{}', description: regle, gravite: 'haute', origine: 'Mesures', active: true, acquittee: false, depuis: T, mesure: null, valeur: null, fois: 0, sujet: '', objet: null, sommeil: null, masquee_par: null, ...plus });
const e = (texte: string, ts: number, type = 'alarme_resolue', duree_ms: number | null = 60000) => ({ id: `${texte}${ts}`, ts, type, gravite: 'info', objet: null, texte, par: null, duree_ms }) as Evenement;

test('chaque alarme a une place et une seule', () => {
  const sommeil = { silence: 3, jusqu_ms: T, motif: '' }, l = [a('neuve', { gravite: 'critique' }), a('vue', { acquittee: true }), a('dort', { sommeil, gravite: 'critique' }), a('couverte', { masquee_par: 'neuve' }), a('revenue', { active: false })];
  const r = ranger(l);
  expect([r.vues, r.sommeil, r.masquees].map((x) => x.map((y) => y.regle))).toEqual([['vue'], ['dort'], ['couverte']]);
  expect(critiques(l).map((x) => x.regle)).toEqual(['neuve']);
  expect(idAlarme(a('x', { instance: '{"é":"a:b/c"}' }))).toBe('alarme:x:{"é":"a:b/c"}');
});

test('terminées : une ligne par nom, jamais celle qui dure', () => {
  const l = terminees([e('Alarme terminée : Écart', T - 1), e('Alarme : Écart', T - 2, 'alarme_declenchee'), e('Alarme terminée\u00a0: Écart', T - 3), e('Alarme terminée : Froid', T - 4)], [a('froid', { description: 'Froid' })]);
  expect(l.map((x) => [x.nom, x.fois, x.duree_ms])).toEqual([['Écart', 2, 60000]]);
});

test('phrase', () => {
  const finies = terminees([e('Alarme terminée : Écart', new Date(2026, 11, 26, 18, 20).getTime())], []), f = (n: number, l: Alarme[] = [], x = finies) => phraseAlarmes(Array.from({ length: n }, () => ({}) as ATraiter), l, x, T);
  expect([f(1), f(2), f(12)]).toEqual(['Un point à traiter.', 'Deux points à traiter.', '12 points à traiter.']);
  expect(f(0)).toBe('Aucune alarme. La dernière s’est terminée hier 18:20.');
  expect(phraseAlarmes([], [], null, T)).toBe('Aucune alarme.');
  expect(f(0, [a('vue', { acquittee: true })])).toBe('Rien de nouveau. Une alarme déjà vue dure encore.');
});
