import { describe, expect, it } from 'vitest';
import type { Automatisme, Objet, Registre } from '../../types';
import { bilan, etatLampe, parPaquets, phraseLumieres, pilotee, sections } from './calculs';

const l = (etat: 'allumee' | 'eteinte' | 'muette' | 'inconnue', intermittent = false) => ({ etat, intermittent });
const lampe = (id: string, lieu: string | null, masque = false) => ({ id, nom: id, court: id, lieu, genre: 'lampe', points: [], masque }) as unknown as Objet;

describe('écran Lumières', () => {
  it('compte les lampes en lettres', () => {
    expect(phraseLumieres([l('allumee'), l('allumee'), l('eteinte')])).toBe('Deux lampes allumées.');
    expect(phraseLumieres([l('allumee'), l('eteinte')])).toBe('Une lampe allumée.');
    expect(phraseLumieres([l('eteinte')])).toBe('Toutes les lampes sont éteintes.');
  });
  it('signale une lampe muette, jamais une lampe coupée au mur', () => {
    expect(phraseLumieres([l('eteinte'), l('muette')])).toBe('Toutes les lampes sont éteintes. Une lampe ne répond pas.');
    expect(phraseLumieres([l('allumee'), l('muette'), l('muette')])).toBe('Une lampe allumée. Deux lampes ne répondent pas.');
    expect(phraseLumieres([l('eteinte'), l('muette', true), l('inconnue')])).toBe('Toutes les lampes sont éteintes.');
    expect(phraseLumieres([l('muette'), l('inconnue')])).toBe('Aucune lampe ne répond pour l’instant.');
  });
  it('dit ce qui s’est éteint et qui n’a pas répondu', () => {
    expect(bilan(3, [])).toBe('3 lampes éteintes.');
    expect(bilan(1, [])).toBe('1 lampe éteinte.');
    expect(bilan(2, ['Chambre 1'])).toBe('2 lampes éteintes, Chambre 1 ne répond pas.');
    expect(bilan(0, ['Chambre 1', 'Nanoleaf'])).toBe('Aucune lampe éteinte, Chambre 1 et Nanoleaf ne répondent pas.');
  });
  it('range par étage, du plus haut au plus bas', () => {
    const r = { etages: [{ id: 'e0', nom: 'Rez-de-chaussée', niveau: 0 }, { id: 'e3', nom: 'Étage 3', niveau: 3 }], zones: [{ id: 'b', etage: 'e3', exterieur: false }, { id: 'a', etage: 'e3', exterieur: false }, { id: 'c', etage: null, exterieur: true }],
      objets: [lampe('x1', 'a'), lampe('x2', 'b'), lampe('x3', 'c'), lampe('x4', null), lampe('x5', 'a', true)] } as unknown as Registre;
    expect(sections(r).map((s) => [s.nom, s.lampes.map((o) => o.id)])).toEqual([['Étage 3', ['x2', 'x1']], ['Extérieur', ['x3']], ['Sans pièce', ['x4']]]);
  });
  it('reconnaît une lampe pilotée', () => {
    const a = (x: Partial<Automatisme>) => ({ etat: 'actif', sans_geste: true, objets: ['matter:18'], ...x }) as Automatisme;
    expect([pilotee('matter:18', [a({})]), pilotee('matter:18', [a({ etat: 'inactif' })]), pilotee('matter:18', [a({ sans_geste: false })]), pilotee('matter:2', [a({})]), pilotee('matter:2', undefined)]).toEqual([true, false, false, false, false]);
  });
  it('lit l’état d’une lampe', () => {
    const v = (x: object) => () => ({ v: true, ts: 0, q: 'mesuree', d: true, ...x }) as never;
    expect([etatLampe(v({})), etatLampe(v({ v: false })), etatLampe(v({ d: false })), etatLampe(v({ v: null })), etatLampe(() => undefined)]).toEqual(['allumee', 'eteinte', 'muette', 'inconnue', 'inconnue']);
  });
  it('n’en lance jamais plus de n à la fois', async () => {
    let en = 0, max = 0;
    const r = await parPaquets([1, 2, 3, 4, 5, 6, 7], 4, async (x) => { max = Math.max(max, ++en); await new Promise((f) => setTimeout(f, 5)); en--; return x * 2; });
    expect([r, max]).toEqual([[2, 4, 6, 8, 10, 12, 14], 4]);
  });
});
