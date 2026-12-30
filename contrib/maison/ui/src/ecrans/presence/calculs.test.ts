import { describe, expect, it } from 'vitest';
import type { CibleRadar, PieceRadar, Radar } from '../../types';
import { adresseValide, bords, defautZone, depuisBords, detourner, direCible, etatRadar, force, mursDuFond, phraseRadar, phraseTous, porteeEntiere, projeter, rectangle, suivre, taille, tourner, tracer } from './calculs';

const piece: PieceRadar = { largeur_m: 4, longueur_m: 3, hauteur_m: 2.5, radar_h_m: 1.5, decalage_m: 1, mur: false };
const T = new Date(2026, 11, 30, 9, 30).getTime(), MIN = 60000;
const cible = (id: number, u: number, v: number, reste: Partial<CibleRadar> = {}): CibleRadar => ({ id, u, v, h: 1, vu: 0, vv: 0, dedans: true, ...reste });
const radar = (x: Partial<Radar> = {}): Radar => ({
  id: '6001a-01', nom: 'Séjour', modele: 'HLK-LD6001A', lieu: null, etat: 'direct', depuis: T - 90 * MIN, presence: true, personnes: 1, presence_ts: T - 18 * MIN, cibles: [], piece, radar: [2, 1.5, 2.5], quarts: 0,
  portee_m: 4, zones: [], genre_zone: 'surveillee', absence_s: 30, sante: { version: null, trames_s: 10, rssi_dbm: -60, allume_ts: null, recuperations: 0 }, ...x,
});

describe('phrases', () => {
  it('un silence n’est jamais une absence', () => {
    for (const etat of ['muet', 'fige'] as const) {
      const r = radar({ etat, depuis: T - 18 * MIN, presence: null, personnes: null, presence_ts: null });
      expect(phraseRadar(r, T)).toMatch(/depuis 09:12\. On ne sait pas s’il y a quelqu’un\./);
      expect(`${phraseRadar(r, T)} ${etatRadar(r, T)}`).not.toMatch(/[Pp]ersonne/);
    }
    expect(phraseTous([radar({ etat: 'muet', presence: null, personnes: null })])).toBe('Un radar ne répond pas.');
  });
  it('compte et date', () => {
    expect(phraseRadar(radar(), T)).toBe('Une personne depuis 09:12.');
    expect(phraseRadar(radar({ personnes: 3 }), T)).toBe('3 personnes depuis 09:12.');
    expect(phraseRadar(radar({ presence: false, personnes: 0 }), T)).toBe('Personne depuis 09:12.');
    expect(phraseTous([radar({ personnes: 2 }), radar({ etat: 'fige', presence: null, personnes: null })])).toBe('2 personnes en ce moment. Un radar ne répond pas.');
    expect(phraseTous([])).toBe('Aucun radar pour l’instant.');
  });
  it('deux radars dans une pièce ne comptent pas deux fois', () => {
    const a = radar({ lieu: 'chambre', personnes: 1 }), b = radar({ id: '6001b-01', lieu: 'chambre', personnes: 2 });
    expect(phraseTous([a, b])).toBe('2 personnes en ce moment.');
    expect(phraseTous([a, { ...b, lieu: 'salon' }])).toBe('3 personnes en ce moment.');
    expect(phraseTous([{ ...a, lieu: null }, { ...b, lieu: null }])).toBe('3 personnes en ce moment.');
  });
  it('dit où est une personne', () => {
    expect(direCible(cible(1, 2.1, 1.6), radar())).toBe('sous le radar, immobile');
    expect(direCible(cible(1, 0.5, 1.5, { vu: 0.4 }), radar())).toBe('à 1,5\u00a0m du radar, se déplace');
    expect(direCible(cible(1, -0.6, 1, { dedans: false }), radar())).toContain('non comptée');
  });
});

describe('plan', () => {
  it('tourne par quarts, et revient', () => {
    expect(taille(piece, 1)).toEqual([3, 4]);
    // Le coin en haut à gauche passe en haut à droite, puis en bas à droite, puis en bas à gauche.
    expect([0, 1, 2, 3].map((q) => tourner(0, 0, piece, q))).toEqual([[0, 0], [3, 0], [4, 3], [0, 4]]);
    for (const q of [0, 1, 2, 3, 5]) { const [x, y] = tourner(0.7, 2.2, piece, q), [u, v] = detourner(x, y, piece, q); expect(u).toBeCloseTo(0.7); expect(v).toBeCloseTo(2.2); }
  });
  it('coupe une zone aux murs', () => {
    expect(rectangle({ u1: -1, v1: -1, u2: 5, v2: 5 }, piece, 0)).toEqual({ x: 0, y: 0, w: 4, h: 3 });
    expect(rectangle({ u1: 0, v1: 0, u2: 1, v2: 2 }, piece, 1)).toEqual({ x: 1, y: 0, w: 2, h: 1 });
    expect(rectangle({ u1: 5, v1: 0, u2: 6, v2: 1 }, piece, 0)).toBeNull();
  });
  it('garde la trace d’une personne, pas celle d’une autre', () => {
    let t = suivre(new Map(), [cible(1, 1, 1)]);
    t = suivre(t, [cible(1, 1.2, 1)]); t = suivre(t, [cible(1, 1.2, 1)]);
    expect(t.get(1)).toEqual([[1, 1], [1.2, 1]]);
    expect(suivre(t, [cible(1, 3.5, 2.5)]).get(1)).toEqual([[3.5, 2.5]]);
    expect(suivre(t, []).size).toBe(0);
  });
  it('dit si la portée couvre la pièce', () => { expect(porteeEntiere(radar())).toBe(true); expect(porteeEntiere(radar({ portee_m: 2.4 }))).toBe(false); expect(porteeEntiere(radar({ portee_m: null }))).toBe(false); });
  it('projette la pièce, deux murs au fond', () => {
    const pr = projeter(piece, 30);
    expect(pr(2, 1.5, 0)).toEqual([0, 0]);
    expect(pr(2, 1.5, 2.5)[1]).toBeLessThan(-2);
    expect(pr(2, 1.5, -0.2)).toEqual([0, 0]);
    for (const angle of [30, 120, 215, 300]) expect(mursDuFond(piece, angle)).toHaveLength(2);
  });
  it('donne aux passages brefs de quoi se voir', () => { expect(force(100, 100)).toBe(1); expect(force(4, 100)).toBeCloseTo(0.2); expect(force(0, 0)).toBe(0); });
});

describe('zones et adresse', () => {
  it('trace de n’importe quel coin, au dixième, dans la pièce', () => {
    expect(tracer([3.04, 2.96], [1.02, -0.4], piece)).toEqual({ u1: 1, v1: 0, u2: 3, v2: 3 });
  });
  it('se lit et s’écrit sur le plan tourné', () => {
    const z = { u1: 0.5, v1: 1, u2: 2, v2: 2.8 };
    expect(bords(z, piece, 1)).toEqual([0.2, 0.5, 2, 2]);
    for (const q of [0, 1, 2, 3]) expect(depuisBords(bords(z, piece, q), piece, q)).toEqual(z);
  });
  it('refuse ce que la carte refuserait', () => {
    const z = { active: true, u1: 1, v1: 0.5, u2: 3, v2: 2.5 };
    expect(defautZone(z, 'surveillee', [2, 1.5, 2.5])).toBeNull();
    expect(defautZone({ ...z, u1: 1.9 }, 'surveillee', [2, 1.5, 2.5])).toMatch(/entourer le radar/);
    expect(defautZone({ ...z, u1: 2.5 }, 'ignoree', [2, 1.5, 2.5])).toBeNull();
    expect(defautZone({ ...z, u2: 1.1 }, 'ignoree', null)).toMatch(/20 cm/);
    expect(defautZone({ ...z, active: false, u2: 1 }, 'ignoree', null)).toBeNull();
  });
  it('reconnaît une adresse', () => {
    expect(['192.0.2.50', ' 192.0.2.7 '].every(adresseValide)).toBe(true);
    expect(['', '192.0.2', '192.0.2.300', 'radar.local'].some(adresseValide)).toBe(false);
  });
});
