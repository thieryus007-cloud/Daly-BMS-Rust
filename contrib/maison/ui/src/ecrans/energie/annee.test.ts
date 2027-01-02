import { describe, expect, it } from 'vitest';
import { phraseEssai, type Annee, type Bilan } from './annee';

const b = (jours_manque: number, manque_kwh: number): Bilan => ({ pv_kwh: 0, conso_kwh: 0, manque_kwh, perdu_kwh: 0, jours_manque, jours_pleins: 0, soc_min_pct: 20 });
const a = (base: Bilan, essai: Bilan) => ({ base, essai }) as Annee;
const lisse = (t: string) => t.replace(/[\u00a0\u202f]/g, ' ');

describe('phrase de l’essai', () => {
  it('dit ce qui change', () => {
    expect(lisse(phraseEssai(a(b(20, 112.7), b(0, 0)), false))).toBe('Aujourd’hui, 20 jours de l’année manquent d’énergie (113 kWh). Avec cet essai : plus aucun.');
    expect(lisse(phraseEssai(a(b(20, 112.7), b(16, 88)), false))).toContain('il en reste 16 jours, et 24,7 kWh de moins à trouver');
    expect(lisse(phraseEssai(a(b(20, 112.7), b(84, 951.8)), false))).toContain('84 jours, et 839 kWh de plus à trouver');
    expect(phraseEssai(a(b(20, 112.7), b(20, 110)), false)).toContain('presque rien ne change');
    expect(phraseEssai(a(b(0, 0), b(0, 0)), true)).toBe('Aujourd’hui, aucun jour de l’année ne manque d’énergie. Changez un réglage pour comparer.');
  });
});
