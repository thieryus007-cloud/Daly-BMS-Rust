/*
 * Thème clair ou sombre, commun à toutes les pages de la maison (:8080, :8092, :8100).
 * Source unique : crates/socle/interface/theme.js, servie sous /socle/theme.js. À charger dans le
 * <head>, sans `defer` : le thème est posé avant le premier affichage.
 *
 * Le choix tient dans un cookie de l'hôte : les navigateurs ne séparent pas les cookies par port,
 * alors que `localStorage` est propre à chacun. « auto » suit l'appareil. Sans cookie, le choix que
 * la page gardait auparavant vaut encore.
 *
 * Une page toujours sombre (musique) porte `data-toujours-sombre` sur <html> : le choix, lui, ne change pas.
 *
 *   socleTheme.sombre()        vrai si la page est sombre
 *   socleTheme.basculer()      clair ↔ sombre, d'un appui
 *   window « socle-theme »     événement émis à chaque changement
 */
(function () {
  'use strict';
  if (window.socleTheme) return;
  var racine = document.documentElement;
  var appareil = window.matchMedia('(prefers-color-scheme: dark)');
  var ANCIENS = { dark: 'sombre', light: 'clair', sombre: 'sombre', clair: 'clair' };
  var dernier = null;

  // Dans un cadre (Énergie › Synoptique), la page n'affiche pas son menu : voir barre.css.
  if (window.top !== window.self) racine.setAttribute('data-cadre', '');

  function choix() {
    var m = /(?:^|;\s*)santuario_theme=(auto|clair|sombre)(?:;|$)/.exec(document.cookie);
    if (m) return m[1];
    try {
      return ANCIENS[localStorage.getItem('theme')] || ANCIENS[localStorage.getItem('home-rules.theme')] || 'auto';
    } catch (e) {
      return 'auto';
    }
  }
  function sombre() {
    if (racine.hasAttribute('data-toujours-sombre')) return true;
    var c = choix();
    return c === 'auto' ? appareil.matches : c === 'sombre';
  }
  function appliquer() {
    var s = sombre();
    if (s === dernier) return;
    dernier = s;
    racine.classList.toggle('dark', s);
    racine.setAttribute('data-theme', s ? 'sombre' : 'clair');
    window.dispatchEvent(new CustomEvent('socle-theme', { detail: { sombre: s } }));
  }
  function choisir(c) {
    document.cookie = 'santuario_theme=' + c + '; path=/; max-age=31536000; samesite=lax';
    appliquer();
  }
  /* Revenir à l'aspect de l'appareil, c'est lui rendre la main. */
  function basculer() {
    var s = !sombre();
    choisir(s === appareil.matches ? 'auto' : s ? 'sombre' : 'clair');
  }

  window.socleTheme = { choix: choix, choisir: choisir, sombre: sombre, basculer: basculer };
  appliquer();
  appareil.addEventListener('change', appliquer);
  // Choix fait sur une autre page : repris au retour sur celle-ci ; dans un cadre, sans attendre.
  window.addEventListener('focus', appliquer);
  document.addEventListener('visibilitychange', function () { if (!document.hidden) appliquer(); });
  if (window.top !== window.self) setInterval(appliquer, 2000);
})();
