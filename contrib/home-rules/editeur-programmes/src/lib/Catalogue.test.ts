import { describe, expect, it } from 'vitest';
import { actionsPour, composants, roleLibre } from './Catalogue';

describe('catalogue des objets', () => {
  it('composants : valeurs simples, sous-objets en chemin pointé, ni tableaux ni identité', () => {
    const c = composants({
      id: 'toshiba:Shorai-32', nom: 'Shorai-32', genre: 'climat', lieu: null, etage: null,
      age_s: 5, power: false, current_temp: 10,
      reglage: { mode: 'manual', slots: [{ at: '00:00' }], seuils: { bas: 15 } },
      switches: [{ ep: 1 }],
    });
    expect(c.map((x) => x.cle)).toEqual(['age_s', 'current_temp', 'power', 'reglage.mode', 'reglage.seuils.bas']);
    expect(c.find((x) => x.cle === 'reglage.seuils.bas')?.valeur).toBe(15);
  });

  it('rôle libre : nom de l’objet en identifiant, sans doublon', () => {
    expect(roleLibre('Shorai-32', [])).toBe('shorai_32');
    expect(roleLibre('Lumière Thiery', [])).toBe('lumiere_thiery');
    expect(roleLibre('Bouilloire', ['bouilloire'])).toBe('bouilloire_2');
    expect(roleLibre('573 Lave Linge', [])).toBe('o_573_lave_linge');
    expect(roleLibre('—', [])).toBe('objet');
    for (const r of ['shorai_32', 'lumiere_thiery', 'o_573_lave_linge']) expect(r).toMatch(/^[a-z_][a-z0-9_]*$/);
  });

  it('actions : celles des garde-fous du service', () => {
    expect(actionsPour({ id: 'matter:21', nom: 'B', genre: 'prise', source: 'matter', etat: {} })).toEqual(['on', 'off', 'toggle']);
    expect(actionsPour({ id: 'matter:2', nom: 'L', genre: 'lampe', source: 'matter', etat: {} })).toContain('brightness');
    expect(actionsPour({ id: 'toshiba:x', nom: 'T', genre: 'climat', source: 'mqtt', etat: {} })).toEqual([]);
    expect(actionsPour({ id: 'musique:enceinte', nom: 'E', genre: 'enceinte', source: 'musique', etat: {} })).toContain('jouer');
    expect(actionsPour({ id: 'x:y', nom: 'P', genre: 'prise', source: 'mqtt', etat: {} })).toEqual([]);
  });
});
