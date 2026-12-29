/** « Tout éteindre », depuis Lumières, la recherche ou un écran mural : un seul geste en cours pour toute la page, et dix secondes pour revenir en arrière. */
import { useSyncExternalStore } from 'react';
import { commandes } from './crochets';
import { bilan, parPaquets } from './ecrans/lumieres/calculs';
import type { Objet } from './types';

const ANNULER_MS = 10000, ENSEMBLE = 4;
export interface Extinction { texte: string; eteintes: string[]; en_cours: boolean }
let etat: Extinction | null = null, minuterie = 0;
const ecouteurs = new Set<() => void>();
const poser = (x: Extinction | null, ms = 0) => { clearTimeout(minuterie); etat = x; ecouteurs.forEach((f) => f()); if (ms) minuterie = window.setTimeout(() => poser(null), ms); };
const demander = (l: string[], on: boolean) => parPaquets(l, ENSEMBLE, (id) => { void commandes.envoyer(id, 'on', on); return commandes.finie(id, 'on'); });

export async function eteindre(l: Objet[]) {
  if (!l.length || etat?.en_cours) return;
  poser({ texte: `Extinction de ${l.length} lampe${l.length > 1 ? 's' : ''}…`, eteintes: [], en_cours: true });
  const ok = await demander(l.map((o) => o.id), false), eteintes = l.filter((_, i) => ok[i]).map((o) => o.id);
  poser({ texte: bilan(eteintes.length, l.filter((_, i) => !ok[i]).map((o) => o.court)), eteintes, en_cours: false }, ANNULER_MS);
}
export function annulerExtinction() { const l = etat?.eteintes ?? []; poser(null); void demander(l, true); }
export const useExtinction = (): Extinction | null => useSyncExternalStore((f) => { ecouteurs.add(f); return () => { ecouteurs.delete(f); }; }, () => etat);
