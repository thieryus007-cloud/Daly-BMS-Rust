import { expect, test } from 'vitest';
import type { Genre, Objet, Registre, Valeur } from '../../types';
import { filtrer, groupes, joignable, phrase, plat, rangees, trouve } from './calculs';

const objet = (id: string, genre: Genre, lieu: string | null, cles: string[], plus: Partial<Objet> = {}): Objet => ({ id, nom: id, court: id, lieu, genre, points: cles.map((cle) => ({ cle })), protege: false, intermittent: false, masque: false, hors_piece: false, page: null, ...plus }) as Objet;
const r = { etages: [{ id: 'e3', nom: 'Étage 3' }], zones: [{ id: 'bain', nom: 'Salle de bain', court: 'Bain 3', etage: 'e3' }, { id: 'jardin', nom: 'Jardin 4', court: 'Jardin 4', etage: null }], objets: [
  objet('musique:enceinte', 'enceinte', null, ['lecture']), objet('matter:18', 'lampe', 'bain', ['on'], { nom: 'Lumière SDB3' }), objet('matter:16', 'presence', 'bain', ['occupied', 'battery_pct']), objet('matter:14', 'bouton', 'jardin', ['battery_pct']), objet('matter:29', 'bouton', 'jardin', []), objet('matter:9', 'prise', 'jardin', ['on'], { masque: true }),
] } as unknown as Registre;
const v = (x: Valeur['v'], d = true): Valeur => ({ v: x, ts: 1, q: 'mesuree', d }) as Valeur;
const vals: Record<string, Valeur> = { 'musique:enceinte/lecture': v(false), 'matter:18/on': v(false, false), 'matter:16/occupied': v(true), 'matter:16/battery_pct': v(86), 'matter:14/battery_pct': v(12), 'matter:9/on': v(true) }, lire = (i: string) => vals[i];
const tout = { q: '', vue: 'tous' as const, genre: '', etage: '' }, ids = (x: ReturnType<typeof filtrer>) => x.map((l) => l.o.id);

test('recherche sans accents ni abréviations', () => {
  expect(plat('Salle de Bain')).toBe('sdb'); expect(plat('Lumière SDB3')).toBe('lumiere sdb 3'); expect(trouve(plat('Présence Étage 2'), 'presence 2')).toBe(true); expect(trouve('matter:12', '2')).toBe(false);
  expect(ids(filtrer(rangees(r, lire), { ...tout, q: 'sdb' }))).toEqual(ids(filtrer(rangees(r, lire), { ...tout, q: 'Salle de bain' }))); expect(ids(filtrer(rangees(r, lire), { ...tout, q: 'lampe' }))).toEqual(['matter:18']);
});
test('ordre du registre, étages, sans lieu en dernier', () => {
  const l = filtrer(rangees(r, lire), tout); expect(groupes(l, 'tous').map(([t, x]) => [t, x.length])).toEqual([['Étage 3', 2], ['Dehors', 2], ['Sans lieu', 1]]); expect(phrase(rangees(r, lire))).toBe('5 appareils, 2 ne répondent pas.');
});
test('vues : injoignables, piles, masqués', () => {
  expect(ids(filtrer(rangees(r, lire), { ...tout, vue: 'injoignables' })).sort()).toEqual(['matter:18', 'matter:29']); expect(ids(filtrer(rangees(r, lire), { ...tout, vue: 'piles' }))).toEqual(['matter:14', 'matter:16']);
  expect(ids(filtrer(rangees(r, lire), { ...tout, vue: 'masques' }))).toEqual(['matter:9']); expect(joignable(r.objets[1], () => undefined)).toBe(true);
});
