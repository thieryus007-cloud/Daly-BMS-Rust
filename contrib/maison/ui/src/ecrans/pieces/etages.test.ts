import { expect, test } from 'vitest';
import type { Piece, Registre } from '../../types';
import { adresse, etiqueter, niveauDe, type NomPose, type Sommaire } from './etages';

const registre = { etages: [], objets: [], zones: [{ id: 'etage-2-chambre', nom: 'Chambre', court: 'Chambre', etage: 'etage-2', exterieur: false }] } satisfies Registre;
const piece = (p: Partial<Piece>) => ({ temperature_c: null, humidite_pct: null, q: null, presence: null, dernier_passage: null, lumiere: null, clim: null, icone: null, texte: null, vide: false, ...p }) as Piece;
const nom = (piece: string): NomPose => ({ piece, nom: 'Nom de la maquette', niveau: 'etage-2', x: 0, y: 0, z: 0 });

test('une pièce connue porte son nom et ses valeurs, une autre celui de la maquette', () => {
  const vue = (p: Partial<Piece>) => etiqueter(nom('etage-2-chambre'), registre, { 'etage-2-chambre': piece(p) });
  expect(vue({ temperature_c: 14.82, q: 'mesuree', lumiere: 'chaude', presence: true })).toEqual({ cle: 'etage-2/etage-2-chambre', nom: 'Chambre', vers: '/pieces/etage-2-chambre', temperature: '14,8°', allumee: true, presence: true });
  expect(vue({ temperature_c: 14.82, q: 'perimee', lumiere: 'eteinte' })).toMatchObject({ temperature: '—', allumee: false, presence: false });
  expect(vue({})).toMatchObject({ temperature: null });
  expect(etiqueter(nom('penderie'), registre, {})).toMatchObject({ nom: 'Nom de la maquette', vers: null, temperature: null });
  expect(etiqueter(nom('etage-2-chambre'), registre, {})).toMatchObject({ nom: 'Chambre', temperature: null, presence: false });
});

test('adresses, niveau demandé', () => {
  const s = { niveaux: [{ id: 'etage-2', nom: 'Étage 2', plan: null, note: null }] } as unknown as Sommaire;
  expect([niveauDe(s, 'etage-2')?.nom, niveauDe(s, 'etage-9'), niveauDe(s, null)]).toEqual(['Étage 2', null, null]);
  expect([adresse('maquette'), adresse('maquette', ''), adresse('plans', 'etage-2')]).toEqual(['/pieces/maquette', '/pieces/maquette', '/pieces/plans?niveau=etage-2']);
});
