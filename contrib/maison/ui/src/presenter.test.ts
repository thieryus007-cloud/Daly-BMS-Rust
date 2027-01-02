import { expect, test } from 'vitest';
import type { EtatCommande } from './commande';
import { couleurLampe, permis, presenter, type Pilotage } from './presenter';
import type { Genre, Objet, Qualite, Valeur } from './types';

const T = new Date(2026, 11, 27, 14, 0).getTime();
const objet = (genre: Genre, plus: Partial<Objet> = {}): Objet => ({ id: 'x:1', nom: 'Nom', court: 'Chambre 1', lieu: null, genre, points: [{ cle: 'on', nom: 'Marche', type: 'booleen', unite: null, libelles: null, actions: [], min: null, max: null, historique: null }], protege: false, intermittent: false, masque: false, hors_piece: false, page: null, ...plus });
function vu(o: Objet, valeurs: Record<string, Valeur['v']>, plus: Partial<Valeur> = {}) {
  const v: Record<string, Valeur> = Object.fromEntries(Object.entries(valeurs).map(([k, x]) => [k, { v: x, q: 'mesuree' as Qualite, ts: T - 42 * 60000, d: true, ...plus }]));
  const p = presenter(o, (c) => v[c], T);
  return [p.classes, p.icone, p.etat.replace(/[\u00a0\u202f]/g, ' '), p.marque ?? p.couleur ?? ''].join(' | ');
}

test('chaque genre dit son état en deux mots', () => {
  expect(vu(objet('lampe'), { on: true, brightness_pct: 82, color_temp_k: 2700, color_mode: 'ct' })).toBe('lampe marche | lightbulb | 82 % · 2 700 K | ');
  expect(vu(objet('lampe', { id: 'matter:26' }), { on: true, brightness_pct: 30, color_mode: 'hs', hue_deg: 220, saturation_pct: 90 })).toBe('lampe marche | moon | 30 % · bleu | ');
  expect(vu(objet('lampe'), { on: false, brightness_pct: 82 })).toBe(' | lightbulb | Éteinte | ');
  expect(vu(objet('prise', { id: 'matter:3' }), { on: true, power_w: 420 })).toBe('marche | washing-machine | En marche · 420 W | ');
  expect(vu(objet('prise', { id: 'matter:3' }), { on: true, power_w: 0.3 })).toBe('marche | washing-machine | Prêt | ');
  expect(vu(objet('prise', { id: 'matter:21' }), { on: true, power_w: 0 })).toBe('marche | coffee | Prête | ');
  expect(vu(objet('prise'), { relais: false, power_w: 0 })).toBe(' | plug | Coupée | ');
  expect(vu(objet('presence'), { occupied: false })).toBe(' | footprints | Personne depuis 13:18 | ');
  expect(vu(objet('presence'), { occupied: true })).toBe('marche | footprints | Quelqu’un | ');
  expect(vu(objet('mouvement'), { motion: false })).toBe(' | door-closed | Calme depuis 13:18 | ');
  expect(vu(objet('climat'), { temperature_c: 14.84, humidity_pct: 70 })).toBe(' | thermometer | 14,8 °C · 70 % | ');
  expect(vu(objet('fumee'), { smoke: false, co: false, testing: false })).toBe(' | flame | Rien à signaler | ');
  expect(vu(objet('fumee'), { smoke: true, co: false })).toMatch(/^echec \| flame \| Fumée détectée depuis /);
  expect(vu(objet('fumee'), { smoke: false, co: true })).toMatch(/Monoxyde de carbone détecté depuis /);
  expect(vu(objet('fumee'), { smoke: false, testing: true })).toBe(' | flame | Essai en cours | ');
  expect(vu(objet('fumee'), { smoke: false, device_fault: true })).toBe(' | flame | En panne | ');
  expect(vu(objet('fuite'), { leak: false })).toBe(' | droplets | Au sec | ');
  expect(vu(objet('fuite'), { leak: true })).toMatch(/^echec \| droplets \| Fuite depuis /);
  expect(vu(objet('air'), { co2_ppm: 1234, pm25_ugm3: 7.3 })).toBe(' | wind | 1 234 ppm de CO₂ | ');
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

const commandee = (genre: Genre, plus: Partial<Objet> = {}): Objet => ({ ...objet(genre, plus), points: ['on', ...(genre === 'lampe' ? ['brightness_pct'] : [])].map((cle) => ({ ...objet(genre).points[0], cle, actions: ['on', 'off'] })) });
const REPOS: EtatCommande = { etape: 'repos' }, demande = (voulu: unknown): EtatCommande => ({ etape: 'demande', voulu, id_client: 'a' }), echec = (message: string): EtatCommande => ({ etape: 'echec', voulu: true, message });
const pilotage = (x: Partial<Pilotage> = {}): Pilotage => ({ actives: 'oui', marche: REPOS, niveau: REPOS, ...x });
const lire = (o: Record<string, unknown>, plus: Partial<Valeur> = {}) => (c: string) => (c in o ? ({ v: o[c], q: 'mesuree', ts: T, d: true, ...plus } as Valeur) : undefined);

test('entre le geste et la réponse, la tuile dit l’action', () => {
  const dit = (o: Objet, v: Record<string, unknown>, c: Partial<Pilotage>) => { const p = presenter(o, lire(v), T, pilotage(c)); return `${p.classes} | ${p.etat.replace(/[\u00a0\u202f]/g, ' ')}`; };
  expect(dit(commandee('lampe'), { on: false }, { marche: demande(true) })).toBe('lampe marche demande | Allumage…');
  expect(dit(commandee('lampe'), { on: true }, { marche: demande(false) })).toBe('demande | Extinction…');
  expect(dit(commandee('lampe'), { on: false }, { niveau: demande(40) })).toBe('lampe marche demande | Réglage à 40 %…');
  expect(dit(commandee('prise'), { on: true, power_w: 5 }, { marche: demande(false) })).toBe('demande | Coupure…');
  expect(dit(commandee('lampe'), { on: false }, { marche: echec('Pas de réponse') })).toBe('echec | Pas de réponse');
  expect(dit(commandee('lampe'), { on: false }, { automatique: true })).toBe(' | Éteinte · automatique');
});

test('ce qui se commande, et la valeur montrée', () => {
  const l = commandee('lampe'), v = { on: true, brightness_pct: 82 };
  expect(permis(l, lire(v), pilotage())).toEqual({ marche: true, niveau: 82, desactive: false, reessayer: null });
  expect(permis(l, lire({ ...v, on: false }), pilotage())).toMatchObject({ marche: false, niveau: 0 });
  expect(permis(l, lire({ ...v, on: false }), pilotage({ niveau: demande(40) }))).toMatchObject({ marche: true, niveau: 40 });
  expect(permis(l, lire(v), pilotage({ marche: demande(false) }))).toMatchObject({ marche: false, niveau: 0 });
  expect(permis(l, lire(v), pilotage({ actives: 'coupe', marche: echec('x') }))).toMatchObject({ desactive: true, reessayer: 'on' });
  expect(permis(commandee('prise'), lire({ on: true }), pilotage())).toMatchObject({ marche: true, niveau: null });
  // Rien à commander : service pas encore ouvert, prise protégée, appareil injoignable, point sans action.
  expect([permis(l, lire(v), pilotage({ actives: 'non' })), permis({ ...commandee('prise'), protege: true }, lire(v), pilotage()), permis(l, lire(v, { d: false }), pilotage()), permis(objet('prise'), lire(v), pilotage())]).toEqual([null, null, null, null]);
});
