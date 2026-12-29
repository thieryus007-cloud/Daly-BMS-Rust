/** Un écran mural qu'on quitte y revient seul : une minute sans geste, et la feuille se ferme ou l'écran reprend (ecrans/12-kiosque.md § 2). */
import { useEffect } from 'react';
import { aller, fermerFeuille } from './routes';

export const REPOS_MS = 60000;
const CLE = 'maison.kiosque';
let geste = Date.now();
export const dernierGeste = () => geste;
/** Une fois, dans `main.tsx`. Une adresse tapée ou un lien suivi d'ailleurs : ce n'est plus l'écran mural. */
export function demarrerVeille() {
  for (const e of ['pointerdown', 'pointermove', 'keydown', 'wheel', 'touchmove']) window.addEventListener(e, () => { geste = Date.now(); }, { passive: true, capture: true });
  const n = performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined;
  if (n?.type === 'navigate') oublier();
}
const oublier = () => { try { sessionStorage.removeItem(CLE); } catch { /* navigation privée */ } };
const origine = () => { try { return sessionStorage.getItem(CLE); } catch { return null; } };

/** `mural` : un écran mural est affiché, avec ou sans feuille par-dessus. */
export function useRetour(chemin: string, mural: boolean, feuille: boolean) {
  useEffect(() => {
    if (mural) { try { sessionStorage.setItem(CLE, chemin); } catch { /* navigation privée */ } } else if (chemin === '/kiosque') oublier();
    const vers = mural ? null : origine();
    if (mural ? !feuille : !vers) return;
    geste = Date.now();
    const id = window.setInterval(() => { if (Date.now() - geste < REPOS_MS) return; if (vers) aller(vers); else fermerFeuille(); }, 1000);
    return () => window.clearInterval(id);
  }, [chemin, mural, feuille]);
}
