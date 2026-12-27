import { expect, test } from 'vitest';
import { couleurLampe, presenter } from './presenter';
import type { Genre, Objet, Qualite, Valeur } from './types';

const T = new Date(2026, 11, 27, 14, 0).getTime();
const objet = (genre: Genre, plus: Partial<Objet> = {}): Objet => ({ id: 'x:1', nom: 'Nom', court: 'Chambre 1', lieu: null, genre, points: [{ cle: 'on', nom: 'Marche', type: 'booleen', unite: null, libelles: null, actions: [], min: null, max: null, historique: null }], protege: false, intermittent: false, masque: false, page: null, ...plus });
function vu(o: Objet, valeurs: Record<string, Valeur['v']>, plus: Partial<Valeur> = {}) {
  const v: Record<string, Valeur> = Object.fromEntries(Object.entries(valeurs).map(([k, x]) => [k, { v: x, q: 'mesuree' as Qualite, ts: T - 42 * 60000, d: true, ...plus }]));
  const p = presenter(o, (c) => v[c], T);
  return [p.classes, p.icone, p.etat.replace(/[\u00a0\u202f]/g, ' '), p.marque ?? p.couleur ?? ''].join(' | ');
}

test('chaque genre dit son état en deux mots', () => {
  expect(vu(objet('lampe'), { on: true, brightness_pct: 82, color_temp_k: 2700, color_mode: 'ct' })).toBe('lampe marche | lightbulb | 82 % · 2 700 K | ');
  expect(vu(objet('lampe', { id: 'matter:26' }), { on: true, brightness_pct: 30, color_mode: 'hs', hue_deg: 220 })).toBe('lampe marche | moon | 30 % · couleur | ');
  expect(vu(objet('lampe'), { on: false, brightness_pct: 82 })).toBe(' | lightbulb | Éteinte | ');
  expect(vu(objet('prise', { id: 'matter:3' }), { on: true, power_w: 420 })).toBe('marche | washing-machine | En marche · 420 W | ');
  expect(vu(objet('prise', { id: 'matter:3' }), { on: true, power_w: 0.3 })).toBe('marche | washing-machine | Prêt | ');
  expect(vu(objet('prise', { id: 'matter:21' }), { on: true, power_w: 0 })).toBe('marche | coffee | Prête | ');
  expect(vu(objet('prise'), { relais: false, power_w: 0 })).toBe(' | plug | Coupée | ');
  expect(vu(objet('presence'), { occupied: false })).toBe(' | footprints | Personne depuis 13:18 | ');
  expect(vu(objet('presence'), { occupied: true })).toBe('marche | footprints | Quelqu’un | ');
  expect(vu(objet('mouvement'), { motion: false })).toBe(' | door-closed | Calme depuis 13:18 | ');
  expect(vu(objet('climat'), { temperature_c: 14.84, humidity_pct: 70 })).toBe(' | thermometer | 14,8 °C · 70 % | ');
  expect(vu(objet('clim'), { power: true, mode: 'heat', target_temp: 20 })).toBe('marche | flame | Chauffe · 20 °C | --m-chaud');
  expect(vu(objet('clim'), { power: true, mode: 'fan_only', target_temp: 20 })).toBe('marche | fan | Ventile | --s-proc-marche');
  expect(vu(objet('clim'), { power: false, mode: 'off' })).toBe(' | power | Arrêtée | ');
  expect(vu(objet('eau'), { temp_c: 52, power_w: 480 })).toBe('marche | droplets | Chauffe · 52 °C | --m-eau');
  expect(vu(objet('eau'), { temp_c: 32, power_w: 2 })).toBe(' | droplets | 32 °C | ');
  expect(vu(objet('enceinte'), { lecture: false, titre: 'Un titre', etat: 'pause' })).toBe(' | music-2 | En pause | ');
  expect(vu(objet('enceinte'), { lecture: true, titre: 'Un titre', etat: 'lecture' })).toBe('marche | music-2 | Un titre | ');
  expect(vu(objet('batterie'), { soc_pct: 96.8 })).toBe('marche | battery-charging | 97 % | --m-batterie');
  expect(vu(objet('solaire'), { pv_w: 4820 })).toBe('marche | sun | 4,82 kW | --m-solaire');
  expect(vu(objet('energie'), { power_w: 620 })).toBe(' | zap | 620 W | ');
});

test('états d’une donnée', () => {
  const lampe = { on: false };
  expect(vu(objet('lampe'), lampe, { q: 'perimee', ts: T - 34 * 60000 })).toBe('perime | lightbulb | Éteinte, vue il y a 34 min | clock-3');
  expect(vu(objet('climat'), { temperature_c: 15 }, { q: 'perimee' })).toBe('perime | thermometer | 15,0 °C · il y a 42 min | clock-3');
  expect(vu(objet('lampe'), lampe, { q: 'perimee', d: false })).toBe('absent | lightbulb | Injoignable depuis 13:18 | cloud-off');
  expect(vu(objet('lampe', { intermittent: true }), lampe, { q: 'perimee', d: false })).toBe('absent | lightbulb | Coupée à l’interrupteur | ');
  expect(vu(objet('lampe'), { on: null }, { q: 'absente' })).toBe('absent | lightbulb | — | ');
  expect(vu(objet('lampe', { points: [] }), {})).toBe('absent | lightbulb | Jamais vue | ');
  expect(vu(objet('prise', { id: 'matter:8', protege: true }), { on: true, power_w: 47 })).toBe('marche | refrigerator | 47 W · toujours alimenté | lock');
});

test('couleur d’une lampe', () => {
  const c = (o: Record<string, unknown>) => couleurLampe((k) => (k in o ? ({ v: o[k], q: 'mesuree', ts: 0, d: true } as Valeur) : undefined));
  expect([c({ color_temp_k: 2000 }), c({ color_temp_k: 2700 }), c({ color_temp_k: 3100 }), c({ color_temp_k: 7000 }), c({})]).toEqual(['255 168 74', '255 188 92', '255 201 121', '150 184 255', undefined]);
  expect(c({ color_mode: 'hs', hue_deg: 0, saturation_pct: 100 })).toBe('255 82 82');
});
