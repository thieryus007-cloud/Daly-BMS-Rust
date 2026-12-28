import { expect, test } from 'vitest';
import type { UniteClim } from '../../types';
import { ecartAComble } from '../../dessins/RegleThermique';
import { appliquer, choisirMode, direReglage, etatUnite, mention, situation } from './reglages';
import { position } from './Enceinte';

const REGLE: UniteClim['regle'] = { pilotage: 'auto', texte: null, suspendue: null, jusqua: '00:00', relance_sous_c: 16, arret_a_c: 18, delestee: false, priorite: 2 };
const unite = (plus: Partial<UniteClim> = {}, regle: Partial<UniteClim['regle']> = {}): UniteClim => ({ id: 'toshiba:Shorai-31', court: 'Shorai-31', lieu: null, en_ligne: true, marche: true, mode: 'heat', consigne_c: 20, preset: 'eco', niveau_pct: 50, ventilation: 'auto', balayage: 'off', piece_c: 14.8, piece_source: 'Climat', unite_c: 14, autonettoyage: false, q: 'mesuree', ...plus, regle: { ...REGLE, ...regle } }) as UniteClim;
const lisible = (t: string | undefined) => t?.replace(/[\u00a0\u202f]/g, ' ');

test('état et puce d’une unité', () => {
  expect(lisible(etatUnite(unite()))).toBe('Chauffe · Éco 50 %'); expect(etatUnite(unite({ marche: false }))).toBe('Arrêtée jusqu’à 00:00'); expect(etatUnite(unite({ marche: null }))).toBe('—');
  expect(situation(unite())).toBeNull(); expect(situation(unite({}, { suspendue: 'next_slot' }))?.texte).toBe('Manuel jusqu’à 00:00'); expect(situation(unite({}, { delestee: true }))?.texte).toBe('En attente : budget');
  expect(situation(unite({ piece_source: null }))?.texte).toBe('Sonde de l’unité'); expect(situation(unite({ en_ligne: false }, { suspendue: 'next_slot' }))?.texte).toBe('Injoignable');
});
test('ce que devient un réglage', () => {
  expect(mention(unite())).toBe('Ce réglage tient jusqu’à 00:00 (prochain créneau). L’automatique reprend ensuite.'); expect(mention(unite({}, { suspendue: 'next_slot' }))).toBe('En manuel jusqu’à 00:00.');
  expect(mention(unite({}, { delestee: true }))).toMatch(/passe outre/); expect(mention(unite({}, { pilotage: 'manuel' }))).toBe('Cette unité n’est pas pilotée : le réglage reste.'); expect(mention(unite(), false)).toBe('Cette unité n’est pas pilotée : le réglage reste.');
});
test('le geste se voit avant la réponse', () => {
  const u = appliquer(unite(), { etape: 'demande', voulu: { target_temp: 21, fan: 'low' }, id_client: '' }); expect([u.consigne_c, u.ventilation, u.preset]).toEqual([21, 'low', 'eco']);
  const arret = appliquer(unite(), { etape: 'demande', voulu: { power: false }, id_client: 'a' }); expect([arret.marche, arret.mode]).toEqual([false, 'off']); expect(appliquer(unite(), { etape: 'repos' })).toEqual(unite());
});
test('un mode allume avec la consigne affichée', () => {
  expect(choisirMode('heat', 20)).toEqual({ power: true, mode: 'heat', target_temp: 20 }); expect(choisirMode('fan_only', 20)).toEqual({ power: true, mode: 'fan_only' }); expect(choisirMode('off', 20)).toEqual({ power: false });
  expect(lisible(direReglage({ power: true, mode: 'heat', target_temp: 20, preset: 'eco' }))).toBe('Chaud, 20 °C, Éco'); expect(direReglage({ power: false })).toBe('Arrêt'); expect(lisible(direReglage({ fan: 'medium', pwr_level: 75 }))).toBe('75 %, ventilation 3');
});
test('écart à combler, dans le sens où l’unité travaille', () => {
  expect([ecartAComble(14, 20, true, 'heat'), ecartAComble(22, 20, true, 'heat'), ecartAComble(26, 22, true, 'cool'), ecartAComble(14, 20, false, 'heat'), ecartAComble(null, 20, true, 'heat'), ecartAComble(26, 22, true, 'heat_cool')]).toEqual(['chaud', null, 'frais', null, null, 'frais']);
});
test('position dans le titre : avance en lecture, s’arrête à la fin', () => {
  const l = { position_ms: 60000, position_ts: 1000, duree_ms: 90000 }; expect(position(l, 11000)).toBe(70000); expect(position(l, 99000)).toBe(90000); expect(position({ ...l, position_ts: null }, 99000)).toBe(60000);
});
