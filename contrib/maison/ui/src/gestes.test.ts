import { expect, test } from 'vitest';
import { borner } from './composants/Glisse';
import { nomBlanc, nomCouleur } from './couleurs';
import { ecrire, nommer } from './ecrans/appareil/valeurs';
import { geste, issue } from './gestes';
import type { PointDef } from './types';

const net = (t: string) => t.replace(/[\u00a0\u202f]/g, ' ');

test('un geste en mots', () => {
  expect([geste('lampe', 'on', true), geste('lampe', 'on', false), geste('prise', 'on', false), geste('lampe', 'brightness_pct', 40), geste('lampe', 'color_temp_k', 2700), geste('lampe', 'couleur', { hue: 240, saturation: 80 }), geste('energie', 'etat', 'inactif')].map(net))
    .toEqual(['Allumée', 'Éteinte', 'Coupée', 'Luminosité 40 %', 'Teinte 2 700 K', 'Couleur bleu', 'Mis en pause']);
});
test('l’issue d’une commande', () => {
  expect([issue({ etat: 'confirmee', message: null, delai_ms: 640 }), issue({ etat: 'refusee', message: 'Appareil injoignable', delai_ms: 90 }), issue({ etat: 'sans_confirmation', message: 'Pas de réponse', delai_ms: 8000 }), issue({ etat: 'sans_confirmation', message: 'remplacée', delai_ms: 500 }), issue({ etat: 'envoyee', message: null, delai_ms: null })].map(net))
    .toEqual(['confirmée en 0,6 s', 'refusée : appareil injoignable', 'sans réponse', 'remplacée par la suivante', 'en cours']);
});
test('noms des blancs et des couleurs', () => {
  expect([2700, 3300, 5000, 5001].map(nomBlanc)).toEqual(['blanc chaud', 'blanc neutre', 'blanc neutre', 'blanc froid']);
  expect([0, 15, 45, 70, 160, 190, 255, 290, 345, 360].map((h) => nomCouleur(h, 80))).toEqual(['rouge', 'orange', 'jaune', 'vert', 'turquoise', 'bleu', 'violet', 'rose', 'rouge', 'rouge']);
  expect([nomCouleur(220, 10), nomCouleur(null, 90)]).toEqual([null, null]);
});
test('un curseur reste dans ses bornes, au pas près', () => {
  expect([borner(0, 1, 100, 1), borner(63.4, 1, 100, 1), borner(140, 1, 100, 1), borner(2716, 2200, 6500, 50), borner(6530, 2200, 6500, 50)]).toEqual([1, 63, 100, 2700, 6500]);
});
test('un point quelconque en mots', () => {
  const p = (cle: string, unite: string | null, libelles: Record<string, string> | null = null): PointDef => ({ cle, nom: 'puissance active', type: 'nombre', unite, libelles, actions: [], min: null, max: null, historique: null });
  expect([ecrire(p('power_w', 'W'), 4.8), ecrire(p('current_a', 'A'), 0.043), ecrire(p('voltage_v', 'V'), 231.27), ecrire(p('on', null), true), ecrire(p('relais', null), false), ecrire(p('source', null, { '1': 'réseau' }), 1), ecrire(p('x', null), null), ecrire(p('x', null), undefined)].map(net))
    .toEqual(['5 W', '0,04 A', '231,3 V', 'En marche', 'Ouvert', 'Réseau', '—', '—']);
  expect([nommer(p('power_w', 'W')), nommer(p('inconnue', 'W'))]).toEqual(['Puissance', 'Puissance active']);
});
