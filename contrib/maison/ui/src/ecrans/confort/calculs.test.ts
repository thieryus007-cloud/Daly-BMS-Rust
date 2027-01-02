import { expect, test } from 'vitest';
import type { Clim, Registre, Synthese, UniteClim } from '../../types';
import { auPlus, creneauEau, decisionBudget, humiditeEnMots, mesurees, phraseConfort, prevueEnMots } from './calculs';

const T = new Date(2026, 11, 27, 14).getTime(), H = 3600000;
const unite = (id: string, plus: Partial<UniteClim> = {}, regle: Partial<UniteClim['regle']> = {}): UniteClim => ({
  id: `toshiba:Shorai-${id}`, lieu: `z${id}`, en_ligne: true, q: 'mesuree', marche: false, mode: 'off', consigne_c: 20, unite_c: 15, piece_c: 14.8, piece_source: 'Climat', preset: 'eco', niveau_pct: 50, ventilation: 'auto', balayage: 'off', autonettoyage: false, ...plus,
  regle: { pilotage: 'auto', texte: null, jusqua: '00:00', suspendue: null, delestee: false, relance_sous_c: 16, arret_a_c: 18, priorite: 1, ...regle },
});
const clim = (unites: UniteClim[], budget: Partial<Clim['budget']> = {}): Clim => ({ exterieur_c: 9, unites, prevues: [], budget: { puissance_w: 480, moyenne_w: 519, budget_w: 900, depart_sous_w: 750, attente_s: 0, decision: null, saison: true, q: 'mesuree', ...budget } });
const chaud = { marche: true, mode: 'heat' } as const;

test('phrase de l’écran : une ligne du tableau par cas', () => {
  const sous = 'L’unité extérieure reste sous son budget.', f = (...x: Parameters<typeof clim>) => phraseConfort(clim(...x));
  expect(f([unite('31', chaud), unite('33')])).toBe(`Une pièce est chauffée. ${sous}`);
  expect(f([unite('31', chaud), unite('32', chaud)])).toBe(`Deux pièces sont chauffées. ${sous}`);
  expect(f([unite('31', { marche: true, mode: 'dry' })])).toBe(`Une pièce est rafraîchie. ${sous}`);
  expect(f([unite('31'), unite('32')])).toBe('Aucun climatiseur en marche.');
  expect(f([unite('31', chaud), unite('32', chaud, { suspendue: 'next_slot' })])).toBe('Deux pièces sont chauffées. Shorai-32 est en manuel jusqu’à 00:00.');
  expect(f([unite('31', {}, { suspendue: 'manual' })])).toBe('Aucun climatiseur en marche. Shorai-31 est en manuel, sans fin prévue.');
  expect(f([unite('31', chaud)], { moyenne_w: 1010 })).toBe('Une pièce est chauffée. L’unité extérieure dépasse son budget.');
  expect(f([unite('31', chaud)], { q: 'perimee' })).toBe('Une pièce est chauffée.');
  expect(f([unite('31', { marche: true, mode: 'fan_only' })])).toBe(`Un climatiseur est en marche. ${sous}`);
  expect(f([unite('31', { ...chaud, en_ligne: false })])).toBe('Aucun climatiseur en marche.');
});

test('pièce prévue : dans l’ordre du temps', () => {
  const p = { lieu: 'z31', points: [], min: { ts: T + 17 * H, c: 12.94 }, max: { ts: T + 2 * H, c: 15 }, erreur_c: 0.6 };
  expect(prevueEnMots(p, T)).toEqual([['15,0° au plus chaud, 16:00', '12,9° au plus froid, demain 07:00'], 'à 0,6° près']);
  expect(prevueEnMots({ ...p, erreur_c: null }, T)[1]).toBe(null);
});

test('créneau, budget, humidité, maximum', () => {
  expect([creneauEau(null, T), creneauEau({ debut_ts: T - H, fin_ts: T + H / 4 }, T), creneauEau({ debut_ts: T + H, fin_ts: T + 2 * H }, T)]).toEqual(['Aucun prévu', 'jusqu’à 14:15', '15:00 – 16:00']);
  expect([decisionBudget('budget respecté'), decisionBudget(null)]).toEqual(['Budget respecté', null]);
  expect([75, 70, 29, null].map((h) => humiditeEnMots(h)[1])).toEqual(['Humide', null, 'Air sec', null]);
  expect(humiditeEnMots(90, true)[1]).toBeNull();
  expect([auPlus([[1, 40], [2, 61], [3, null], [4, 61]]), auPlus([])]).toEqual([[2, 61], null]);
});
test('pièces mesurées : étage par étage, sonde signalée, dehors en dernier', () => {
  const objet = (id: string, lieu: string, hors_piece = false) => ({ id, nom: id, court: id === 'matter:20' ? 'Entrée' : id, lieu, genre: 'climat', points: [{ cle: 'temperature_c' }], protege: false, intermittent: false, masque: false, hors_piece, page: null });
  const r = { etages: [{ id: 'e2', nom: 'Étage 2', niveau: 2 }, { id: 'e3', nom: 'Étage 3', niveau: 3 }], zones: [['z9', 'Séjour', 'e2'], ['z31', 'Chambre 1', 'e3'], ['z33', 'Cuisine', 'e3'], ['zt', 'Terrasse', 'e3']].map(([id, nom, etage]) => ({ id, nom, court: nom, etage, exterieur: id === 'zt' })), objets: [objet('matter:9', 'z9'), objet('matter:34', 'zt'), objet('matter:31', 'z31'), objet('matter:20', 'z31', true)] } as unknown as Registre;
  const s = { dehors: { temperature_c: 14, humidite_pct: 70, q: 'mesuree' } } as Synthese, l = mesurees(r, s, clim([unite('31'), unite('33', { piece_c: 14, piece_source: null })]), (p) => ({ v: p.endsWith('humidity_pct') ? 75 : 15.2, q: 'mesuree', d: true }));
  expect(l.map((c) => [c.sur, c.nom, c.sonde])).toEqual([['Étage 3', 'Chambre 1', false], ['Étage 3', 'Cuisine', true], ['Étage 2', 'Séjour', false], ['Capteur mobile', 'Entrée', false], ['Dehors', 'Terrasse', false], ['Dehors', 'Terrain', false]]);
  expect(l.filter((c) => c.dehors).map((c) => humiditeEnMots(c.humidite, c.dehors)[1])).toEqual([null, null]);
  expect(l.map((c) => c.point)).toEqual(['matter:31/temperature_c', 'toshiba:Shorai-33/current_temp', 'matter:9/temperature_c', 'matter:20/temperature_c', 'matter:34/temperature_c', 'dehors/temperature_c']);
});
