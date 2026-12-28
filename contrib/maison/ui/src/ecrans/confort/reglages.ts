/** Réglages d'un programme : ce qui va ensemble (docs/dashboards/ecrans/09-automatismes.md § 4). */
import { nombre } from '../../format';
import type { Reglage } from '../../types';

/** « 95 % », « 0,5 W », « 1 000 W » ; la priorité n'a pas d'unité. */
export function direValeur(r: Reglage, v: Reglage['valeur']): string {
  if (typeof v === 'boolean') return v ? 'Oui' : 'Non';
  const d = r.pas !== null && r.pas % 1 ? 1 : 0;
  return nombre(v, d) + (r.unite ? `\u00a0${r.unite}` : '');
}
/** Pourquoi cette valeur ne va pas avec les autres, et l'échange qui la permettrait ; `null` : elle convient. */
export function incoherence(l: Reglage[], r: Reglage, v: Reglage['valeur']): { phrase: string; avec?: Reglage } | null {
  const autre = (cle: Reglage['cle']) => { const x = l.find((y) => y.cle === cle); return x && typeof x.valeur === 'number' ? { r: x, v: x.valeur } : null; };
  if (typeof v !== 'number') return null;
  const [haut, bas, budget, depart] = (['turbo_haut', 'turbo_bas', 'budget', 'depart'] as const).map(autre);
  if (r.cle === 'turbo_haut' && bas && v <= bas.v) return { phrase: `Le turbo doit démarrer au-dessus de ${direValeur(bas.r, bas.v)}, la charge jusqu’à laquelle il est tenu.` };
  if (r.cle === 'turbo_bas' && haut && v >= haut.v) return { phrase: `Le turbo doit s’arrêter sous ${direValeur(haut.r, haut.v)}, la charge à laquelle il démarre.` };
  if (r.cle === 'budget' && depart && v < depart.v) return { phrase: `Le budget ne peut pas passer sous le seuil de démarrage, ${direValeur(depart.r, depart.v)}. Baissez d’abord ce seuil.` };
  if (r.cle === 'depart' && budget && v > budget.v) return { phrase: `Une unité ne peut pas démarrer au-dessus du budget, ${direValeur(budget.r, budget.v)}.` };
  const pris = r.cle === 'priorite' && l.find((x) => x.cle === 'priorite' && x.bloc !== r.bloc && x.valeur === v);
  return pris ? { phrase: `${pris.libelle.replace(/^Priorité de /, '')} a déjà cette priorité.`, avec: pris } : null;
}
/** Peu de valeurs entières : des boutons plutôt qu'un curseur. */
export const choix = (r: Reglage): number[] | null => (r.genre === 'curseur' && r.pas === 1 && r.min !== null && r.max !== null && r.max - r.min <= 4 ? Array.from({ length: r.max - r.min + 1 }, (_, i) => r.min! + i) : null);
