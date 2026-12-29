/** Liste ordonnée des favoris : fonctions pures (docs/dashboards/ecrans/01-accueil.md § 5). */
export const FAVORIS_MAX = 8, PLEIN = '8 favoris au plus : retirez-en un d’abord.';

/** Déplace d'un rang ; au bout de la liste, rien ne change. */
export function deplacer(l: string[], id: string, de: -1 | 1): string[] {
  const i = l.indexOf(id), j = i + de;
  if (i < 0 || j < 0 || j >= l.length) return l;
  const x = [...l]; [x[i], x[j]] = [x[j], x[i]];
  return x;
}
export const ajouter = (l: string[], id: string): string[] => (l.includes(id) || l.length >= FAVORIS_MAX ? l : [...l, id]);
export const retirer = (l: string[], id: string): string[] => l.filter((x) => x !== id);
/** Nom court : vide, il rend son nom d'origine à l'appareil. */
export function nommer(l: Record<string, string>, id: string, nom: string): Record<string, string> {
  const { [id]: _, ...reste } = l, n = nom.trim().slice(0, 14).trim();
  return n ? { ...reste, [id]: n } : reste;
}
