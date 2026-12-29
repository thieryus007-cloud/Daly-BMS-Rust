import { describe, expect, it } from 'vitest';
import { ajouter, deplacer, nommer, retirer } from './favoris';
import { plusRecentes } from './preferences';

describe('favoris', () => {
  it('monte, descend et reste en place au bout', () => {
    expect(deplacer(['a', 'b', 'c'], 'c', -1)).toEqual(['a', 'c', 'b']);
    expect(deplacer(['a', 'b', 'c'], 'a', 1)).toEqual(['b', 'a', 'c']);
    for (const [id, de] of [['a', -1], ['c', 1], ['x', 1]] as const) expect(deplacer(['a', 'b', 'c'], id, de)).toEqual(['a', 'b', 'c']);
  });
  it('huit au plus, sans doublon', () => {
    const l = [...'abcdefg'];
    expect(ajouter(l, 'a')).toBe(l); expect(ajouter(l, 'h')).toHaveLength(8); expect(ajouter([...l, 'h'], 'i')).toHaveLength(8);
    expect(retirer(l, 'c')).toEqual([...'abdefg']);
  });
  it('un nom vide rend le nom d’origine', () => {
    expect(nommer({ a: 'Lit' }, 'b', '  Bureau  ')).toEqual({ a: 'Lit', b: 'Bureau' });
    expect(nommer({ a: 'Lit', b: 'Bureau' }, 'a', ' ')).toEqual({ b: 'Bureau' });
    expect(nommer({}, 'a', 'Un nom beaucoup trop long').a.length).toBeLessThanOrEqual(14);
  });
  it('une lecture ancienne ne défait pas un changement', () => {
    expect(plusRecentes({ favoris: { version: 3 } }, { favoris: { version: 2 }, courts: { version: 1 } })).toEqual({ courts: { version: 1 } });
    expect(plusRecentes(null, { favoris: { version: 0 } })).toEqual({ favoris: { version: 0 } });
  });
});
