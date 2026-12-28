/** Moments « vrai » d'un état, prêts à dessiner (04-composants.md § 6, `Bandes`). */
export type Moment = [de: number, a: number];
const SOUDE_MS = 120000;

/** D'après les changements d'un état : deux moments à moins de 2 min se rejoignent, le dernier va jusqu'à `maintenant`. */
export function moments(valeurs: readonly (readonly [number, unknown])[], debut: number, fin: number): Moment[] {
  const l: Moment[] = [];
  valeurs.forEach(([t, v], i) => {
    const a = Math.max(t, debut), b = Math.min(valeurs[i + 1]?.[0] ?? fin, fin);
    if (v !== true || b <= a) return;
    const der = l[l.length - 1];
    if (der && a - der[1] < SOUDE_MS) der[1] = b; else l.push([a, b]);
  });
  return l;
}
/** Durée vraie, sans les raccords du dessin. */
export const total = (valeurs: readonly (readonly [number, unknown])[], debut: number, fin: number): number =>
  valeurs.reduce((s, [t, v], i) => s + (v === true ? Math.max(0, Math.min(valeurs[i + 1]?.[0] ?? fin, fin) - Math.max(t, debut)) : 0), 0);
