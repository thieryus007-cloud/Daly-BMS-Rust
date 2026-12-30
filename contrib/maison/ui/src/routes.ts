/** Écrans et adresses. Des chemins, jamais « # » : le navigateur l'enlève du `Referer`, et le journal des commandes
 *  ne dirait plus de quelle page elles viennent. Seuls les écrans livrés figurent ici, donc dans la navigation. */
import { createElement, lazy, useEffect, useSyncExternalStore, type AnchorHTMLAttributes, type ComponentType, type LazyExoticComponent, type MouseEvent } from 'react';
import type { NomIcone } from './composants/Icone';

/** `rail` : menu de gauche ; `barre` : bas d'un téléphone ; `plus` : seulement dans Plus ; `sombre` : quel que soit le thème. */
export interface Ecran { chemin: string; titre: string; icone: NomIcone; rail?: 'haut' | 'bas'; barre?: boolean; plus?: boolean; sombre?: boolean; page: ComponentType | LazyExoticComponent<ComponentType> }
export const ECRANS: Ecran[] = [
  { chemin: '/', titre: 'Accueil', icone: 'house', rail: 'haut', barre: true, page: lazy(() => import('./ecrans/Accueil')) },
  { chemin: '/energie', titre: 'Énergie', icone: 'zap', rail: 'haut', barre: true, page: lazy(() => import('./ecrans/Energie')) },
  { chemin: '/pieces', titre: 'Pièces', icone: 'layers', rail: 'haut', barre: true, page: lazy(() => import('./ecrans/Pieces')) },
  { chemin: '/confort', titre: 'Confort', icone: 'thermometer', rail: 'haut', page: lazy(() => import('./ecrans/Confort')) },
  { chemin: '/meteo', titre: 'Météo', icone: 'cloud-sun', rail: 'haut', page: lazy(() => import('./ecrans/Meteo')) },
  { chemin: '/lumieres', titre: 'Lumières', icone: 'lightbulb', rail: 'haut', page: lazy(() => import('./ecrans/Lumieres')) },
  { chemin: '/securite', titre: 'Sécurité', icone: 'shield', rail: 'haut', barre: true, page: lazy(() => import('./ecrans/Securite')) },
  { chemin: '/presence', titre: 'Présence', icone: 'radar', rail: 'haut', page: lazy(() => import('./ecrans/Presence')) },
  { chemin: '/musique', titre: 'Musique', icone: 'music-2', rail: 'haut', sombre: true, page: lazy(() => import('./ecrans/Musique')) },
  { chemin: '/automatismes', titre: 'Automatismes', icone: 'workflow', plus: true, page: lazy(() => import('./ecrans/Automatismes')) },
  { chemin: '/systeme', titre: 'Système', icone: 'gauge', plus: true, page: lazy(() => import('./ecrans/Systeme')) },
  { chemin: '/kiosque', titre: 'Écrans muraux', icone: 'monitor', plus: true, page: lazy(() => import('./ecrans/Kiosques')) },
  { chemin: '/telephone', titre: 'Téléphone', icone: 'smartphone', plus: true, page: lazy(() => import('./ecrans/Telephone')) },
  { chemin: '/appareils', titre: 'Appareils', icone: 'plug', rail: 'bas', page: lazy(() => import('./ecrans/Appareils')) },
  { chemin: '/alarmes', titre: 'Alarmes', icone: 'bell', rail: 'bas', page: lazy(() => import('./ecrans/Alarmes')) },
  { chemin: '/plus', titre: 'Plus', icone: 'ellipsis', rail: 'bas', barre: true, page: lazy(() => import('./ecrans/Plus')) },
  { chemin: '/composants', titre: 'Composants', icone: 'gauge', page: lazy(() => import('./ecrans/Composants')) },
];

/** Écran d'une adresse : le plus long chemin qui la commence, sur un nom entier. */
export function ecranDe(chemin: string, ecrans: Ecran[] = ECRANS): Ecran | undefined {
  const c = chemin.replace(/(.)\/+$/, '$1');
  return ecrans.filter((e) => c === e.chemin || (e.chemin !== '/' && c.startsWith(`${e.chemin}/`))).sort((a, b) => b.chemin.length - a.chemin.length)[0];
}

/** Un lien ne mène qu'à un écran livré, à cette adresse précise ou à une page d'un écran qui en a. */
export const livre = (vers: string) => vers.startsWith('/') && ecranDe(new URL(vers, 'http://x').pathname) !== undefined;

const ecouteurs = new Set<() => void>();
const abonner = (f: () => void) => { ecouteurs.add(f); return () => { ecouteurs.delete(f); }; };
const prevenir = () => ecouteurs.forEach((f) => f());
const adresse = () => location.pathname + location.search;

/** Une fois, dans `main.tsx`. La position de la page est gardée avec chaque entrée de l'historique. */
export function demarrerRoutes() {
  history.scrollRestoration = 'manual';
  window.addEventListener('popstate', (e) => {
    prevenir();
    const y = (e.state as { y?: number } | null)?.y ?? 0;
    // L'écran peut encore se charger : on réessaie tant que la page est trop courte.
    let n = 0; const placer = () => { window.scrollTo(0, y); if (Math.abs(window.scrollY - y) > 2 && n++ < 30) requestAnimationFrame(placer); };
    requestAnimationFrame(placer);
  });
}
export function aller(vers: string) {
  if (vers === adresse()) { window.scrollTo(0, 0); return; }
  const autre = new URL(vers, location.origin).pathname !== location.pathname;
  history.replaceState({ y: window.scrollY }, '');
  history.pushState({ y: 0 }, '', vers);
  prevenir();
  if (autre) window.scrollTo(0, 0);
}
/** Change l'adresse sans rien ajouter à l'historique : fermer une feuille. */
export function remplacer(vers: string) { history.replaceState(history.state, '', vers); prevenir(); }
/** Feuilles ouvertes par l'adresse, sur n'importe quel écran ; une seule à la fois. */
export const FEUILLES = ['appareil', 'reglages', 'automatisme', 'favoris', 'camera'] as const;
export type NomFeuille = (typeof FEUILLES)[number];
export function sansFeuille(): string { const u = new URL(location.href); FEUILLES.forEach((x) => u.searchParams.delete(x)); return u.pathname + u.search; }
export const fermerFeuille = () => remplacer(sansFeuille());
export function useRoute(): { chemin: string; parametres: URLSearchParams } {
  const a = useSyncExternalStore(abonner, adresse), u = new URL(a, location.origin);
  return { chemin: u.pathname, parametres: u.searchParams };
}
export function useTitre(titre: string) { useEffect(() => { document.title = titre ? `${titre} · Maison` : 'Maison'; }, [titre]); }

/** Page actuelle d'un autre service (« :8092/… ») : même hôte que cette page. */
export const pageExistante = (p: string) => (p.startsWith(':') ? `http://${location.hostname}${p}` : p);

/** Lien interne : le clic du milieu, Ctrl et « ouvrir dans un onglet » restent ceux du navigateur. */
export function Lien({ vers, onClick, ...reste }: { vers: string } & Omit<AnchorHTMLAttributes<HTMLAnchorElement>, 'href'>) {
  const clic = (e: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(e);
    if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    e.preventDefault(); aller(vers);
  };
  return createElement('a', { ...reste, href: vers, onClick: clic });
}
