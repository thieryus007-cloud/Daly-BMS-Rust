import { expect, test } from 'vitest';
import type { PiecePrevue, Registre, Ruban } from '../../types';
import { energieA, instantEnMots, paquets, piecesA, points, QUART_MS, sources, valeurA } from './temps';

const MIDI = new Date(2026, 11, 27, 12).getTime(), H = 3600000;
const objet = (id: string, genre: string, cles: string[], plus = {}) => ({ id, genre, lieu: 'chambre', hors_piece: false, points: cles.map((cle) => ({ cle, historique: 'evenements' })), ...plus });
const registre = {
  etages: [], zones: [{ id: 'chambre', nom: 'Chambre', court: 'Chambre', etage: null, exterieur: false }],
  objets: [objet('matter:1', 'climat', ['temperature_c'], { hors_piece: true }), objet('matter:2', 'climat', ['temperature_c']), objet('toshiba:A', 'clim', ['current_temp']), objet('matter:3', 'lampe', ['on']), objet('matter:4', 'lampe', ['on']), objet('matter:5', 'presence', ['occupied'])],
} as unknown as Registre;
const s = sources(registre, ['chambre', 'penderie']), prevues = [{ lieu: 'chambre', points: [[MIDI + H, 14], [MIDI + 2 * H, 15]] }] as unknown as PiecePrevue[];

test('points lus : le capteur de la pièce, ses lampes et ses présences', () => {
  expect(s).toEqual({ chambre: { temperature: 'matter:2/temperature_c', presences: ['matter:5/occupied'], lampes: ['matter:3/on', 'matter:4/on'] } });
  expect(points(s)).toHaveLength(4);
  expect(paquets(['a', 'b', 'c', 'd', 'e', 'f', 'g'])).toEqual([['a', 'b', 'c', 'd', 'e', 'f'], ['g']]);
});
test('une pièce hier, demain, et sans mesure', () => {
  const series = { 'matter:2/temperature_c': [[MIDI - 3 * H, 13], [MIDI - 2 * H, 13.5]], 'matter:3/on': [[MIDI - 5 * H, false]], 'matter:4/on': [[MIDI - 5 * H, true], [MIDI - 2 * H, false]], 'matter:5/occupied': [[MIDI - 5 * H, true]] } as const;
  const a = (h: number) => piecesA(s, series, prevues, MIDI + h * H, MIDI).chambre;
  expect(a(-2.5)).toMatchObject({ temperature_c: 13, lumiere: 'chaude', presence: true, q: 'mesuree' });
  expect(a(-1)).toMatchObject({ temperature_c: 13.5, lumiere: 'eteinte' });
  expect(a(-6)).toMatchObject({ temperature_c: null, lumiere: 'eteinte', presence: false });
  expect(a(1.5)).toMatchObject({ temperature_c: 14.5, lumiere: null, presence: null, q: 'estimee' });
  expect(a(5).temperature_c).toBeNull();
  expect(valeurA(undefined, MIDI)).toBeNull();
});
test('énergie du quart d’heure, passée ou prévue', () => {
  const r = { passe: { ts: [MIDI - QUART_MS, MIDI], soleil_w: [900, 1000], maison_w: [400, 500], soc_pct: [70, 71] }, futur: { ts: [MIDI + QUART_MS], soleil_w: [1100], maison_w: [600], soc_pct: [72] } } as unknown as Ruban;
  expect(energieA(r, MIDI - 60000)).toEqual({ soleil_w: 1000, maison_w: 500, soc_pct: 71 });
  expect(energieA(r, MIDI + 60000)?.soc_pct).toBe(72);
  expect([energieA(r, MIDI + H), energieA(undefined, MIDI)]).toEqual([null, null]);
});
test('l’instant en mots', () => {
  expect([-13, -2, 3, 13].map((h) => instantEnMots(MIDI + h * H, MIDI))).toEqual(['Hier à 23:00', 'Aujourd’hui à 10:00', 'Aujourd’hui à 15:00, prévu', 'Demain à 01:00, prévu']);
});
