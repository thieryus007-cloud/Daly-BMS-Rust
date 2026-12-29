import { expect, test } from 'vitest';
import type { ATraiter, Evenement, Registre } from '../../types';
import { bornesNuit, dans, demarrage, lignesEvenements, lignesMoments, montrerNuit, phraseNuit, phraseSecurite, presences } from './calculs';

const net = (t: string) => t.replace(/[\u00a0\u202f]/g, ' '), le = (j: number, h: number, m = 0) => new Date(2026, 11, j, h, m).getTime();
const T = le(27, 14);

test('capteurs de présence : du dernier étage à la cave, dans l’ordre des pièces', () => {
  const o = (id: string, lieu: string, genre = 'presence', masque = false) => ({ id, lieu, genre, masque, court: id });
  const r = { etages: [{ id: 'e1', nom: 'Étage 1', niveau: 1 }, { id: 'e3', nom: 'Étage 3', niveau: 3 }, { id: 'c', nom: 'Cave', niveau: 0 }], zones: [{ id: 'esc', court: 'Escalier 3', etage: 'e3' }, { id: 'cui', court: 'Cuisine 3', etage: 'e3' }, { id: 'sej', court: 'Séjour 1', etage: 'e1' }, { id: 'can', court: 'Cantina', etage: 'c' }],
    objets: [o('a', 'can'), o('b', 'cui'), o('x', 'cui', 'lampe'), o('y', 'cui', 'presence', true), o('c', 'sej'), o('d', 'esc')] } as unknown as Registre;
  expect(presences(r).map((p) => `${p.nom}, ${p.etage}`)).toEqual(['Escalier 3, Étage 3', 'Cuisine 3, Étage 3', 'Séjour 1, Étage 1', 'Cantina, Cave']);
});

test('phrase : points, puis présence, puis dernier passage', () => {
  const p = (titre: string) => ({ titre }) as ATraiter, d = { nom: 'Cuisine 3', ts: le(27, 13, 18) };
  expect(phraseSecurite([p('Frigo 3 ne répond plus')], ['Cuisine 3'], d, T)).toBe('Un point à regarder : Frigo 3 ne répond plus.');
  expect(phraseSecurite([p('Frigo 3 ne répond plus'), p('Présence Bain 3 ne répond plus')], [], d, T)).toBe('2 points à regarder : Frigo 3 ne répond plus ; présence Bain 3 ne répond plus.');
  expect(phraseSecurite([], ['Cuisine 3', 'Escalier 1'], d, T)).toBe('Rien à signaler. Quelqu’un en cuisine 3, dans l’escalier 1.');
  expect(phraseSecurite([], [], d, T)).toBe('Rien à signaler. Dernier passage à 13:18, cuisine 3.');
  expect(phraseSecurite([], [], { ...d, ts: le(26, 9) }, T)).toBe('Rien à signaler. Dernier passage hier 09:00, cuisine 3.');
  expect(phraseSecurite([], [], null, T)).toBe('Rien à signaler.');
  expect(['Bain 2', 'Séjour 1', 'Cantina', 'Chambre ét. 2', 'Couloir 3'].map(dans)).toEqual(['au bain 2', 'au séjour 1', 'à la cantina', 'dans la chambre ét. 2', 'dans le couloir 3']);
});

test('nuit : à cheval sur minuit, bornes au changement d’heure, heures d’affichage', () => {
  const nuit = le(27, 8), v = (...l: [number, boolean][]) => l;
  const a = { nom: 'Cuisine 3', valeurs: v([le(26, 22, 50), true], [le(26, 22, 55), false], [le(27, 2, 14), true], [le(27, 2, 16), false], [le(27, 7), true], [le(27, 7, 1), false]) };
  const b = { nom: 'Escalier 3', valeurs: v([le(26, 23, 58), true], [le(27, 0, 3), false], [le(27, 2, 20), true], [le(27, 2, 21), false]) };
  expect(net(phraseNuit([a, b], nuit))).toBe('3 passages cette nuit : cuisine 3 à 02:14, escalier 3 à 23:58 et 02:20.');
  expect(phraseNuit([{ nom: 'Cantina', valeurs: [] }], nuit)).toBe('Aucun passage cette nuit.');
  const beaucoup = { nom: 'Bain 2', valeurs: Array.from({ length: 5 }, (_, i): [number, boolean][] => [[le(27, i), true], [le(27, i, 1), false]]).flat() };
  expect(phraseNuit([beaucoup], nuit)).toBe('5 passages cette nuit : bain 2 (5 fois).');
  // Dernier dimanche de mars : l'heure d'été retire une heure ; d'octobre : elle la rend.
  const duree = (mois: number, jour: number) => { const [x, y] = bornesNuit(new Date(2026, mois, jour, 9).getTime()); return (y - x) / 3600000; };
  expect([duree(11, 27), duree(2, 29), duree(9, 25)]).toEqual([7.5, 6.5, 8.5]);
  expect([4, 5, 11, 12].map((h) => montrerNuit(le(27, h, 30)))).toEqual([false, true, true, false]);
});

test('démarrage d’un compresseur : dernière montée au-dessus de 20 W', () => {
  expect(demarrage([[1, 2], [2, 90], [3, 80], [4, 1], [5, 60], [6, 70]])).toBe(5);
  expect(demarrage([[1, 90], [2, 80]])).toBeNull();
  expect(demarrage([[1, 2], [2, null], [3, 60]])).toBeNull();
});

test('lignes du journal', () => {
  const m = (v: [number, boolean][], porte = false) => lignesMoments('matter:15', 'Cuisine 3', v, le(27, 0), T, T, porte).map((x) => x.texte);
  expect(m([[le(27, 13, 6), true], [le(27, 13, 20), false], [le(27, 13, 59), true]])).toEqual(['Quelqu’un en cuisine 3, de 13:06 à 13:20', 'Quelqu’un en cuisine 3, depuis 13:59']);
  expect(lignesMoments('ble:x', 'Porte séjour 1', [[le(27, 11, 42), true], [le(27, 11, 42) + 9000, false]], le(27, 0), T, T, true)[0].texte).toBe('Porte séjour 1 : mouvement à 11:42');
  const e = (type: string, plus: object = {}) => ({ id: type, ts: T, type, gravite: 'haute', objet: null, texte: 'Alarme terminée : X', par: null, duree_ms: null, ...plus }) as Evenement;
  const l = lignesEvenements([e('alarme_resolue', { duree_ms: 47 * 60000 }), e('alarme_declenchee'), e('changement', { par: 'page Toshiba' })]);
  expect(l.map((x) => [x.sorte, net(x.texte), x.couleur !== undefined])).toEqual([['alarmes', 'Alarme terminée : X, après 47 min', false], ['alarmes', 'Alarme terminée : X', true], ['changements', 'Alarme terminée : X', false]]);
  expect(l.every((x) => !/ouverte|fermée/.test(x.texte))).toBe(true);
});
