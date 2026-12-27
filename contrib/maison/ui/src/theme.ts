/** Thème : choix gardé dans ce navigateur ; « auto » suit l'appareil. `?theme=` l'impose sans le garder (captures). */
export type Theme = 'auto' | 'clair' | 'sombre';
const CLE = 'maison.theme';
const appareil = () => window.matchMedia('(prefers-color-scheme: dark)');

export function themeChoisi(): Theme {
  try { const t = localStorage.getItem(CLE); return t === 'clair' || t === 'sombre' ? t : 'auto'; } catch { return 'auto'; }
}
function appliquer() {
  const impose = new URLSearchParams(location.search).get('theme'), t = impose === 'clair' || impose === 'sombre' ? impose : themeChoisi();
  document.documentElement.dataset.theme = t === 'auto' ? (appareil().matches ? 'sombre' : 'clair') : t;
}
export function choisirTheme(t: Theme) {
  try { if (t === 'auto') localStorage.removeItem(CLE); else localStorage.setItem(CLE, t); } catch { /* navigation privée : vaut pour cette page */ }
  appliquer();
}
export function demarrerTheme() { appliquer(); appareil().addEventListener('change', appliquer); }
