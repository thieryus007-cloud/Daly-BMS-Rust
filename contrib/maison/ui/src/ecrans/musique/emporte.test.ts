import { expect, test } from 'vitest';
import { emporte } from './emporte';

const f = (source: string, octets: number, fichier = true) => ({ source, octets, fichier });
test('ce que la suppression emporte', () => {
  expect(emporte({ titre: 'A', jours: 30, copies: [f('nvme', 12e6)] })).toBe('Son fichier part à la corbeille (nvme, 12\u00a0Mo). Vous pourrez le remettre pendant 30 jours.');
  expect(emporte({ titre: 'A', jours: 30, copies: [f('nvme', 12e6), f('data500', 30e6), f('nvme', 1e6), f('youtube', 0, false)] })).toMatch(/^Ses 3 fichiers partent à la corbeille \(nvme, data500, 43\u00a0Mo\)/);
  expect(emporte({ titre: 'A', jours: 30, copies: [f('youtube', 0, false)] })).toMatch(/^Il n’a pas de fichier.*pas votre compte YouTube Music/);
});
