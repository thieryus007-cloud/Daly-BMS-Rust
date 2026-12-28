import { expect, test } from 'vitest';
import type { Clim, Eau, Registre, Synthese, UniteClim } from '../../types';
import { auPlus, creneauEau, decisionBudget, humiditeEnMots, mesurees, phraseConfort, raisonEau } from './calculs';

const T = new Date(2026, 11, 27, 14).getTime(), H = 3600000, net = (t: string | null) => t?.replace(/[\u00a0\u202f]/g, ' ');
const unite = (id: string, plus: Partial<UniteClim> = {}, regle: Partial<UniteClim['regle']> = {}): UniteClim => ({
  id: `toshiba:Shorai-${id}`, lieu: `z${id}`, en_ligne: true, q: 'mesuree', marche: false, mode: 'off', consigne_c: 20, unite_c: 15, piece_c: 14.8, piece_source: 'Climat', preset: 'eco', niveau_pct: 50, ventilation: 'auto', balayage: 'off', autonettoyage: false, ...plus,
  regle: { pilotage: 'auto', texte: null, jusqua: '00:00', suspendue: null, delestee: false, relance_sous_c: 16, arret_a_c: 18, priorite: 1, ...regle },
});
const clim = (unites: UniteClim[], budget: Partial<Clim['budget']> = {}): Clim => ({ exterieur_c: 9, unites, budget: { puissance_w: 480, moyenne_w: 519, budget_w: 900, depart_sous_w: 750, attente_s: 0, decision: null, saison: true, q: 'mesuree', ...budget } });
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

const eau = (raison: string | null, plus: Partial<Eau> = {}): Eau => ({ q: 'mesuree', temperature_c: 37, cible_c: 45, mode: 'VACATION', puissance_w: 2, jour_kwh: 0.03, relais_ferme: true, lu_ts: T, raison, soc_min_pct: 95, irradiance_min_wm2: 200, plafond_c: 60, repli: false, prochain: null, ...plus });
test('raison de l’eau : chaque ligne du tableau, puis une raison inconnue', () => {
  const p = { debut_ts: T + 22 * H + H / 2, fin_ts: T + 24 * H }, f = (r: string | null, plus?: Partial<Eau>) => net(raisonEau(eau(r, plus), T));
  expect(f('SOC bas')).toBe('Attend que la batterie atteigne 95 %.');
  expect(f('SOC bas', { soc_min_pct: null })).toBe('Attend que la batterie se remplisse.');
  expect(f('irradiance faible')).toBe('Attend plus de soleil (200 W/m² au moins).');
  expect(f('cuve à température cible')).toBe('L’eau est à la température voulue.');
  expect(f('batterie en décharge')).toBe('Attend que le soleil couvre la maison.');
  expect(f('batterie pleine')).toBe('La batterie est pleine : le soleil en trop chauffe l’eau.');
  expect(f('conditions OK')).toBe('Le soleil suffit : l’eau chauffe.');
  expect(f('hors créneau du plan', { prochain: p })).toBe('Le plan a choisi un autre moment : demain 12:30 – 14:00.');
  expect(f('hors créneau du plan')).toBe('Le plan a choisi un autre moment.');
  expect(f('réseau connecté')).toBe('Réseau électrique connecté : la chauffe attend.');
  expect(f('données manquantes : mode conservé')).toBe('Une mesure manque : dernier mode gardé.');
  expect([f('nouvelle raison'), f(null)]).toEqual(['Nouvelle raison.', undefined]);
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
  const r = { etages: [{ id: 'e2', nom: 'Étage 2', niveau: 2 }, { id: 'e3', nom: 'Étage 3', niveau: 3 }], zones: [['z9', 'Séjour', 'e2'], ['z31', 'Chambre 1', 'e3'], ['z33', 'Cuisine', 'e3']].map(([id, nom, etage]) => ({ id, nom, court: nom, etage, exterieur: false })), objets: [objet('matter:9', 'z9'), objet('matter:31', 'z31'), objet('matter:20', 'z31', true)] } as unknown as Registre;
  const s = { dehors: { temperature_c: 14, humidite_pct: 70, q: 'mesuree' } } as Synthese, l = mesurees(r, s, clim([unite('31'), unite('33', { piece_c: 14, piece_source: null })]), (p) => ({ v: p.endsWith('humidity_pct') ? 75 : 15.2, q: 'mesuree', d: true }));
  expect(l.map((c) => [c.sur, c.nom, c.sonde])).toEqual([['Étage 3', 'Chambre 1', false], ['Étage 3', 'Cuisine', true], ['Étage 2', 'Séjour', false], ['Capteur mobile', 'Entrée', false], ['Dehors', 'Terrain', false]]);
  expect(l.map((c) => c.point)).toEqual(['matter:31/temperature_c', 'toshiba:Shorai-33/current_temp', 'matter:9/temperature_c', 'matter:20/temperature_c', 'dehors/temperature_c']);
});
