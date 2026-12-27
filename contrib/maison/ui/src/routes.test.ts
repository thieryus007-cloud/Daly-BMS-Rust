import { expect, test } from 'vitest';
import { ecranDe, type Ecran } from './routes';

test('écran d’une adresse', () => {
  const l = ['/', '/energie', '/energie/jour', '/pieces'].map((chemin) => ({ chemin, titre: chemin, icone: 'house', page: () => null }) as Ecran);
  const vu = (c: string) => ecranDe(c, l)?.chemin;
  expect([vu('/'), vu('/energie'), vu('/energie/'), vu('/energie/jour'), vu('/energie/solaire'), vu('/pieces/etage-3-chambre-2')]).toEqual(['/', '/energie', '/energie', '/energie/jour', '/energie', '/pieces']);
  expect([vu('/energies'), vu('/inconnu')]).toEqual([undefined, undefined]);
  expect(ecranDe('/')?.chemin).toBeTruthy();
});
