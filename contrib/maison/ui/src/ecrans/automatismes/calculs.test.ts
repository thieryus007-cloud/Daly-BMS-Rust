import { expect, test } from 'vitest';
import type { Automatisme } from '../../types';
import { enPause, etatDit, groupes, phraseAutomatismes } from './calculs';

const a = (id: string, plus: Partial<Automatisme> = {}): Automatisme => ({ id, nom: id, phrase: '', description: '', theme: 'lumieres', genre: 'graphe', etat: 'actif', prioritaire: false, brouillon: false, suspendu: null, erreur: null, dernier: null, prochain: null, objets: [], reglages: false, sans_geste: false, pausable: false, pause: null, ...plus });
const ids = (l: Automatisme[], vue: 'service' | 'arret' | 'tous') => groupes(l, vue).map((g) => `${g.nom} : ${g.liste.map((x) => x.id).join(', ')}`);

test('une pause faite d’ici reste dans « En service » ; une version en réserve, non', () => {
  const l = [a('Molette 10'), a('Molette 2', { pausable: true, etat: 'inactif' }), a('ancien', { etat: 'inactif' }), a('essai', { theme: 'eau', etat: 'observation' })];
  expect(ids(l, 'service')).toEqual(['Lumières : Molette 2, Molette 10', 'Eau chaude : essai']);
  expect(ids(l, 'arret')).toEqual(['Lumières : ancien']);
  expect(ids(l, 'tous')).toEqual(['Lumières : ancien, Molette 2, Molette 10', 'Eau chaude : essai']);
  expect(l.map(enPause)).toEqual([false, true, false, false]);
  expect(l.map(etatDit)).toEqual(['En service', 'En pause', 'À l’arrêt', 'Observe, sans commander']);
});
test('phrase de l’écran', () => {
  expect(phraseAutomatismes('24 en service · prochain : préchauffage à 14:30', [])).toBe('24 en service. Prochain : préchauffage à 14:30.');
  expect(phraseAutomatismes('23 en service', [a('x', { pausable: true, etat: 'inactif' })])).toBe('23 en service. Un en pause.');
});
