// Thème commun aux pages de la maison : choisi et gardé par /socle/theme.js.

const lire = () => typeof document !== 'undefined' && document.documentElement.classList.contains('dark');

export const theme = $state({ sombre: lire() });

if (typeof window !== 'undefined') {
  window.addEventListener('socle-theme', () => (theme.sombre = lire()));
}
