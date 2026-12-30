/**
 * L'enceinte donne sa position à la seconde près : chaque lecture resserre l'écart possible entre cette
 * position et l'horloge, jusqu'à une lecture qui le contredit (saut, autre titre).
 */
export interface Calage { bas: number; haut: number; lectures: number }
export function caler(c: Calage | null, position: number, envoi: number, recu: number): Calage {
  const bas = position - recu, haut = position + 1000 - envoi;
  return !c || bas > c.haut || haut < c.bas ? { bas, haut, lectures: 0 } : { bas: Math.max(bas, c.bas), haut: Math.min(haut, c.haut), lectures: c.lectures + 1 };
}
export const calee = (c: Calage, maintenant: number): number => Math.max(0, maintenant + (c.bas + c.haut) / 2);

/** Prochaine lecture : au moment où la seconde doit changer, ce qui partage l'écart en deux ; une fois calé, de loin en loin. */
export function attente(c: Calage, maintenant: number): number {
  if (c.haut - c.bas <= 250 || c.lectures >= 8) return 30000;
  const d = 1000 - (calee(c, maintenant) % 1000);
  return d < 150 ? d + 1000 : d;
}
/** Rang de la ligne à dire à cet instant ; -1 avant la première. */
export const ligneA = (lignes: { ms: number }[], p: number): number => { let n = -1; while (n + 1 < lignes.length && lignes[n + 1].ms <= p) n++; return n; };
