/** La recherche s'ouvre de partout : Ctrl+K, Cmd+K, « / » hors d'un champ, ou la loupe de l'en-tête. */
import { useSyncExternalStore } from 'react';

let ouverte = false;
const ecouteurs = new Set<() => void>();
const poser = (v: boolean) => { if (v !== ouverte) { ouverte = v; ecouteurs.forEach((f) => f()); } };
export const ouvrirRecherche = () => poser(true);
export const fermerRecherche = () => poser(false);
export const useRechercheOuverte = (): boolean => useSyncExternalStore((f) => { ecouteurs.add(f); return () => { ecouteurs.delete(f); }; }, () => ouverte);

const saisie = (e: EventTarget | null) => e instanceof HTMLElement && (e.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(e.tagName));
/** Une fois, dans `main.tsx`. Un écran mural n'a pas de recherche ; une feuille ouverte garde la main. */
export function demarrerRaccourcis() {
  window.addEventListener('keydown', (e) => {
    const k = (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'k', barre = e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !saisie(e.target);
    if ((!k && !barre) || location.pathname.startsWith('/kiosque/')) return;
    e.preventDefault();
    if (k && ouverte) fermerRecherche(); else if (ouverte || !document.querySelector('[role="dialog"], [role="alertdialog"]')) ouvrirRecherche();
  });
}
