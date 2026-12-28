/** Noms des blancs et des couleurs d'une lampe (docs/dashboards/ecrans/05-lumieres.md § 2). */
export const nomBlanc = (k: number): string => (k < 3300 ? 'blanc chaud' : k <= 5000 ? 'blanc neutre' : 'blanc froid');
const COULEURS: [jusqua: number, nom: string][] = [[15, 'rouge'], [45, 'orange'], [70, 'jaune'], [160, 'vert'], [190, 'turquoise'], [255, 'bleu'], [290, 'violet'], [345, 'rose'], [360, 'rouge']];
/** `null` : trop pâle pour porter un nom de couleur. */
export function nomCouleur(teinte: number | null, saturation: number | null): string | null {
  if (teinte === null || (saturation ?? 100) < 20) return null;
  const h = ((teinte % 360) + 360) % 360;
  return COULEURS.find(([x]) => h < x)?.[1] ?? 'rouge';
}
/** Couleur CSS d'une pastille, à la même clarté que le halo de la lampe. */
export const pastille = (teinte: number): string => `hsl(${teinte} 80% 60%)`;
