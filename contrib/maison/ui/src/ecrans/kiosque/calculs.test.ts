import { describe, expect, it } from 'vitest';
import type { Objet, Registre, Synthese } from '../../types';
import { avenir, caseDe, decalage, ligneNuit, penombre, profil, PROFILS, rechargement, reveil, type Contexte } from './calculs';

const t = (j: number, h: number, m = 0) => new Date(2026, 11, j, h, m).getTime(), plat = (x: string | null | undefined) => x?.replace(/[\u00a0\u202f]/g, ' ');
describe('profils', () => {
  it('ce qui manque ou n’est pas connu reprend sa valeur d’origine', () => {
    expect(profil(null, 'salon')).toEqual(PROFILS.salon);
    expect(profil({ salon: { pied: ['musique', 'inconnu' as never, 'dehors'], penombre: { de: '25:00', a: '06:00' } } }, 'salon')).toMatchObject({ pied: ['musique', 'dehors'], penombre: { de: '22:30', a: '06:30' }, commandes: true });
    expect(profil({ chambre: { lieu: 'etage-3-chambre-2', commandes: false } }, 'chambre')).toMatchObject({ lieu: 'etage-3-chambre-2', commandes: false });
  });
});
describe('pénombre', () => {
  it('passe minuit, et ne vient jamais si les heures sont égales', () => {
    const n = { de: '22:30', a: '06:30' };
    expect([t(28, 22, 29), t(28, 22, 30), t(29, 3), t(29, 6, 29), t(29, 6, 30)].map((x) => penombre(x, n))).toEqual([false, true, true, true, false]);
    expect([t(28, 12), t(28, 15)].map((x) => penombre(x, { de: '13:00', a: '16:00' }))).toEqual([false, true]);
    expect(penombre(t(28, 23), { de: '23:00', a: '23:00' })).toBe(false);
  });
  it('une seule ligne, et rien dans la chambre', () => {
    const s = { dehors: { temperature_c: 9.2 }, energie: { soc_pct: 94 } } as Synthese;
    expect([plat(ligneNuit('salon', s)), ligneNuit('chambre', s), ligneNuit('salon', undefined)]).toEqual(['9,2 °C dehors · batterie 94 %', '', '']);
  });
});
describe('marquage et rechargement', () => {
  it('douze positions, jamais plus de 6 px entre deux', () => {
    const l = Array.from({ length: 12 }, (_, i) => decalage(t(28, 12) + i * 300000));
    expect(new Set(l.map(String)).size).toBe(12); expect(decalage(t(28, 13))).toEqual(l[0]);
    for (const [x, y] of l) for (const [a, b] of l) expect(Math.hypot(x - a, y - b)).toBeLessThanOrEqual(6.1);
  });
  it('quatre heures du matin', () => { expect(rechargement(t(28, 3, 59))).toBe(t(28, 4)); expect(rechargement(t(28, 4))).toBe(t(29, 4)); });
});
describe('phrases', () => {
  it('réveil', () => {
    expect([reveil(t(29, 7), t(29, 1)), reveil(t(29, 7), t(28, 20)), reveil(t(28, 7), t(25, 20)), reveil(null, 0)]).toEqual(['Réveil à 07:00', 'Réveil demain 07:00', 'Réveil lundi 07:00', null]);
  });
  it('ce que devient la batterie', () => {
    const e = (x: object) => ({ soc_pct: 60, pleine_ts: null, bas: null, ...x }) as Synthese['energie'];
    expect([avenir(e({ pleine_ts: t(28, 14, 30) }), t(28, 10)), avenir(e({ bas: { soc_pct: 72, ts: t(29, 9, 30) } }), t(28, 20)), avenir(e({ soc_pct: 100 }), t(28, 14)), avenir(e({}), t(28, 14))].map(plat)).toEqual(['pleine vers 14:30', 'au plus bas 72 % demain vers 09:30', 'pleine', '']);
  });
});
describe('cases', () => {
  const lampe = { id: 'matter:2', nom: 'L', court: 'Chambre 1', lieu: 'c1', genre: 'lampe', points: [{ cle: 'on', actions: ['on'] }], protege: false, intermittent: false, masque: false } as unknown as Objet, lave = { ...lampe, id: 'matter:3', court: 'Lave-linge', genre: 'prise', lieu: 'c2' } as Objet;
  const r = { etages: [], zones: [{ id: 'c1', court: 'Chambre 1' }, { id: 'c2', court: 'Cuisine' }], objets: [lampe, lave] } as unknown as Registre;
  const s = { dehors: { temperature_c: 9, humidite_pct: null }, energie: { soleil_w: 4820, maison_w: 1240, soc_pct: 94, pleine_ts: null, bas: null }, conseils: [{ genre: 'lave_linge', fin_ts: t(28, 14, 10) }], pieces: { c1: { presence: false, dernier_passage: t(28, 11) }, c2: { presence: false, dernier_passage: t(28, 13) } } } as unknown as Synthese;
  const c: Contexte = { s, r, acces: undefined, allumees: 0, lieu: 'c1', maintenant: t(28, 13, 20), lire: (id) => (id.endsWith('/on') ? { v: true, q: 'mesuree', ts: 1, d: true } : id === 'matter:3/power_w' ? { v: 1, q: 'mesuree', ts: 1, d: true } : undefined) };
  it('chaque case dit une chose vraie', () => {
    expect(plat(caseDe('soleil', c)!.valeur)).toBe('4,82 kW'); expect(caseDe('lave_linge', c)!.valeur).toBe('Avant 14:10');
    expect(caseDe('passage', c)).toMatchObject({ nom: 'Dernier passage', valeur: 'Cuisine', sous: '13:00' });
    expect(caseDe('passage', { ...c, s: { ...s, pieces: { c1: { presence: true } } } as unknown as Synthese })).toMatchObject({ nom: 'Quelqu’un', valeur: 'Chambre 1', sous: 'en ce moment' });
    expect(caseDe('lampe', c)).toMatchObject({ geste: 'interrupteur', marche: true }); expect(caseDe('clim', c)).toBeNull(); expect(caseDe('lampe', { ...c, lieu: 'c2' })).toBeNull();
    expect([caseDe('lumieres', c)!.geste, caseDe('lumieres', { ...c, allumees: 2 })!.geste]).toEqual([undefined, 'eteindre']);
  });
  it('le garage ne dit jamais ouvert ni fermé', () => {
    for (const etat of ['pret', 'injoignable', 'inconnu'] as const) { const x = caseDe('garage', { ...c, acces: { porte: { etat, dernier: null } } as Contexte['acces'] })!; expect(`${x.valeur} ${x.sous}`).not.toMatch(/ouvert|ferm/i); expect(x.geste).toBeUndefined(); }
  });
});
