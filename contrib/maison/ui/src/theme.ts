/** Thème, le même pour toutes les pages de la maison (:8080, :8092, :8100) ; choix gardé dans ce navigateur, dans un cookie :
 *  il vaut pour tous les ports de l'hôte (crates/socle/interface/theme.js lit et écrit le même). « auto » suit l'appareil.
 *  `?theme=` l'impose sans le garder (captures). Musique et écrans muraux restent sombres. */
import { useSyncExternalStore } from 'react';

export type Theme = 'auto' | 'clair' | 'sombre';
const CLE = 'maison.theme', ecouteurs = new Set<() => void>();
const appareil = () => window.matchMedia('(prefers-color-scheme: dark)');
let choisi: Theme = 'auto', force = false;

function lire(): Theme {
  const c = /(?:^|;\s*)santuario_theme=(auto|clair|sombre)(?:;|$)/.exec(document.cookie);
  if (c) return c[1] as Theme;
  try { const t = localStorage.getItem(CLE); return t === 'clair' || t === 'sombre' ? t : 'auto'; } catch { return choisi; }
}
/** Ce que devient le choix quand on bascule : revenir à l'aspect de l'appareil, c'est lui rendre la main. */
export const basculement = (sombre: boolean, appareilSombre: boolean): Theme => (!sombre === appareilSombre ? 'auto' : sombre ? 'clair' : 'sombre');
export const estSombre = (choix: Theme, appareilSombre: boolean): boolean => (choix === 'auto' ? appareilSombre : choix === 'sombre');

function appliquer() {
  const impose = new URLSearchParams(location.search).get('theme');
  choisi = impose === 'clair' || impose === 'sombre' ? impose : lire();
  document.documentElement.dataset.theme = force || estSombre(choisi, appareil().matches) ? 'sombre' : 'clair';
  ecouteurs.forEach((f) => f());
}
export function choisirTheme(t: Theme) {
  choisi = t;
  document.cookie = `santuario_theme=${t}; path=/; max-age=31536000; samesite=lax`;
  try { if (t === 'auto') localStorage.removeItem(CLE); else localStorage.setItem(CLE, t); } catch { /* navigation privée : vaut pour cette page */ }
  appliquer();
}
/** Musique : sombre quel que soit le choix, qui reste gardé pour les autres écrans. */
export function forcerSombre(oui: boolean) { if (force !== oui) { force = oui; appliquer(); } }
/** Un appui, sur n'importe quelle page. */
export const basculerTheme = () => choisirTheme(basculement(document.documentElement.dataset.theme === 'sombre', appareil().matches));

export function demarrerTheme() {
  appliquer();
  appareil().addEventListener('change', appliquer);
  // Les autres onglets de ce navigateur changent en même temps.
  window.addEventListener('storage', (e) => { if (e.key === CLE || e.key === null) appliquer(); });
  // Choix fait sur une page d'un autre port : repris au retour sur celle-ci.
  window.addEventListener('focus', appliquer);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) appliquer(); });
}
const abonner = (f: () => void) => { ecouteurs.add(f); return () => { ecouteurs.delete(f); }; };
export const useTheme = (): Theme => useSyncExternalStore(abonner, () => choisi);
export const useForce = (): boolean => useSyncExternalStore(abonner, () => force);
export const useSombre = (): boolean => useSyncExternalStore(abonner, () => document.documentElement.dataset.theme === 'sombre');
