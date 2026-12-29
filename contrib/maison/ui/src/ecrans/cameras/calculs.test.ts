import { expect, test } from 'vitest';
import type { Camera } from '../../types';
import { adresseImage, cameraEntree, enDirect, etatImage, texteImage } from './calculs';

const T = new Date(2026, 11, 27, 13, 20).getTime(), simple = (t: string) => t.replace(/[\u00a0\u202f]/g, ' ');
const cam = (plus: Partial<Camera> = {}): Camera => ({ id: 'cam-1', nom: 'Caméra 1', lieu: 'jardin-4', en_ligne: true, image_ts: T, coupee: false, direct: 'mjpeg', ecrans: 0, portier: false, parole: false, gache: false, ...plus });

test('ce que dit une caméra', () => {
  expect([etatImage(cam(), T + 4200), etatImage(cam(), T - 900), etatImage(cam(), T + 180000)].map(simple)).toEqual(['il y a 4 s', 'il y a 0 s', 'il y a 3 min']);
  expect([etatImage(cam({ en_ligne: false }), T + 600000), etatImage(cam({ en_ligne: false, image_ts: null }), T)]).toEqual(['Pas d’image depuis 13:20', 'Pas encore d’image']);
  expect([adresseImage(cam()), adresseImage(cam({ image_ts: null }))]).toEqual([`/api/v1/maison/cameras/cam-1/image?t=${T}`, null]);
  expect([texteImage(cam(), T + 1000), texteImage(cam({ image_ts: null }), T)]).toEqual(['Caméra 1, image de 13:20', 'Caméra 1, pas d’image']);
  expect([enDirect(1), enDirect(3)]).toEqual(['En direct', 'En direct · 3 écrans']);
});
test('la caméra de l’entrée', () => {
  const a = cam({ id: 'a' }), p = cam({ id: 'p', portier: true });
  expect([cameraEntree([a, p])?.id, cameraEntree([a, { ...p, image_ts: null }])?.id, cameraEntree([])]).toEqual(['p', 'a', undefined]);
  expect(cameraEntree([{ ...p, coupee: true, image_ts: null }])).toBeUndefined();
});
