import { expect, test } from 'vitest';
import { ecranDe, ECRANS, type Ecran } from './routes';
import barre from '../../../../crates/socle/interface/barre.js?raw';

test('écran d’une adresse', () => {
  const l = ['/', '/energie', '/energie/jour', '/pieces'].map((chemin) => ({ chemin, titre: chemin, icone: 'house', page: () => null }) as Ecran);
  const vu = (c: string) => ecranDe(c, l)?.chemin;
  expect([vu('/'), vu('/energie'), vu('/energie/'), vu('/energie/jour'), vu('/energie/solaire'), vu('/pieces/etage-3-chambre-2')]).toEqual(['/', '/energie', '/energie', '/energie/jour', '/energie', '/pieces']);
  expect([vu('/energies'), vu('/inconnu')]).toEqual([undefined, undefined]);
  expect(ecranDe('/')?.chemin).toBeTruthy();
});

test('le menu des pages de :8080 et :8092 est celui de l’application', () => {
  const bloc = barre.slice(barre.indexOf('var ECRANS = ['), barre.indexOf('];', barre.indexOf('var ECRANS = [')));
  const commun = [...bloc.matchAll(/\['([^']+)', '([^']+)', '([^']+)', '(haut|bas)', (true|false)\]/g)].map((m) => m.slice(1).join('|'));
  expect(commun).toEqual(ECRANS.filter((e) => e.rail).map((e) => [e.chemin, e.titre, e.icone, e.rail, !!e.barre].join('|')));
});
