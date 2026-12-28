import { expect, test } from 'vitest';
import type { Genre, Objet, Piece, Registre, UniteClim, Zone } from '../../types';
import { composer, nomIci, phraseClim, phraseMaison, phrasePiece } from './calculs';

const zone = (id: string, court = id): Zone => ({ id, nom: court, court, etage: 'e3', exterieur: false }) as Zone;
const objet = (id: string, genre: Genre, plus: Partial<Objet> = {}): Objet => ({ id, nom: id, court: id, lieu: 'z', genre, points: [{ cle: 'temperature_c' }], protege: false, intermittent: false, masque: false, hors_piece: false, page: null, ...plus }) as Objet;
const registre = (...objets: Objet[]): Registre => ({ etages: [{ id: 'e3', nom: 'Étage 3' }], zones: [zone('z', 'Chambre 1'), zone('y', 'Cuisine 3')], objets }) as Registre;
const clim = (plus: object = {}, regle: object = {}) => ({ en_ligne: true, marche: true, mode: 'heat', consigne_c: 20, ...plus, regle: { pilotage: 'auto', suspendue: null, jusqua: '00:00', relance_sous_c: 16, arret_a_c: 18, ...regle } }) as UniteClim;
const T = new Date(2026, 11, 28, 14).getTime(), lisible = (t: string | null) => t?.replace(/[\u00a0\u202f]/g, ' ');

test('cartes d’une chambre : un genre absent n’en laisse aucune', () => {
  const l = composer('z', registre(objet('matter:2', 'lampe'), objet('toshiba:x', 'clim'), objet('matter:31', 'climat'), objet('matter:20', 'climat', { hors_piece: true }), objet('matter:5', 'bouton'), objet('matter:9', 'prise', { masque: true }), objet('a', 'lampe', { lieu: 'y' })));
  expect(l.map((c) => c.genre)).toEqual(['clim', 'temperature', 'lumiere', 'capteurs']); expect(l[1].objets.map((o) => o.id)).toEqual(['matter:31']); expect(composer('vide', registre())).toEqual([]);
  expect([...l].sort((a, b) => a.ordre - b.ordre)[0].genre).toBe('lumiere');
});
test('la pièce technique résume, un compteur isolé reste une tuile', () => {
  expect(composer('z', registre(objet('energie:bilan', 'energie'), objet('et112:7', 'solaire'), objet('bms:1', 'batterie'), objet('tasmota:3', 'prise'))).map((c) => c.genre)).toEqual(['batteries', 'energie', 'prises']);
  expect(composer('z', registre(objet('capteur:irradiance', 'solaire'), objet('toshiba:budget', 'energie'))).map((c) => c.genre)).toEqual(['soleil', 'exterieure']);
});
test('noms dans la pièce', () => { expect(nomIci(objet('m', 'lampe', { court: 'Chambre 1' }), zone('z', 'Chambre 1'))).toBe('Lampe'); expect(nomIci(objet('m', 'lampe', { court: 'Nanoleaf' }), zone('z', 'Chambre 1'))).toBe('Nanoleaf'); });
test('phrases d’un climatiseur', () => {
  expect(lisible(phraseClim(clim()))).toBe('Chauffage en marche. La règle relance sous 16 °C et s’arrête à 18 °C.'); expect(phraseClim(clim({}, { suspendue: 'next_slot' }))).toBe('Chauffage en marche. Réglage manuel jusqu’à 00:00.');
  expect(phraseClim(clim({ marche: false }))).toBe('Chauffage arrêté jusqu’à 00:00.'); expect(phraseClim(clim({ en_ligne: false }))).toBeNull(); expect(lisible(phraseClim(clim({ mode: 'cool' })))).toBe('Climatisation en marche, consigne 20 °C.');
});
test('phrase d’une pièce : deux choses au plus', () => {
  expect(phrasePiece({ presence: true, dernier_passage: null, vide: false }, [], 1, T)).toBe('Quelqu’un est là. La lampe est allumée.'); expect(phrasePiece({ presence: false, dernier_passage: T - 3600000, vide: false }, [], 0, T)).toBe('Personne depuis 13:00.');
  expect(phrasePiece({ presence: null, dernier_passage: null, vide: true }, [], 0, T)).toBe('Aucun appareil dans cette pièce.');
});
test('phrase de la maison', () => {
  const p = (x: Partial<Piece>) => ({ presence: false, dernier_passage: null, ...x }) as Piece;
  expect(phraseMaison(registre(), { z: p({ presence: true }), y: p({ presence: true }) }, T)).toBe('Quelqu’un : chambre 1 et cuisine 3.'); expect(phraseMaison(registre(), { z: p({ dernier_passage: T - 7200000 }), y: p({ dernier_passage: T - 3600000 }) }, T)).toBe('Personne en ce moment. Dernier passage à 13:00, cuisine 3.');
});
