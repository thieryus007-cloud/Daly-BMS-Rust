import { expect, it } from 'vitest';
import { etatAvis, genreDe, octets } from './calculs';

it('reconnaît l’appareil', () => {
  expect(genreDe('Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)', 5)).toBe('iphone');
  expect(genreDe('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 5)).toBe('iphone');
  expect(genreDe('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)', 0)).toBe('ordinateur');
  expect(genreDe('Mozilla/5.0 (Linux; Android 15; Pixel 8)', 5)).toBe('android');
  expect(genreDe('Mozilla/5.0 (Windows NT 10.0; Win64; x64)', 10)).toBe('ordinateur');
});
it('dit une seule raison, la première à régler', () => {
  const tout = { sur: true, possible: true, genre: 'iphone' as const, installee: true, permission: 'granted', abonne: true };
  expect(etatAvis(tout)).toBe('oui');
  expect(etatAvis({ ...tout, sur: false, possible: false })).toBe('adresse');
  expect(etatAvis({ ...tout, possible: false, installee: false })).toBe('application');
  expect(etatAvis({ ...tout, possible: false })).toBe('absent');
  expect(etatAvis({ ...tout, possible: false, genre: 'android', installee: false })).toBe('absent');
  expect(etatAvis({ ...tout, permission: 'denied' })).toBe('refus');
  expect(etatAvis({ ...tout, permission: 'default' })).toBe('non');
  expect(etatAvis({ ...tout, abonne: false })).toBe('non');
});
it('lit une clé base64url', () => expect([...octets('-_8B')]).toEqual([251, 255, 1]));
