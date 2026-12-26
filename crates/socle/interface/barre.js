/*
 * Barre de navigation commune du socle Santuario (docs/PLAN-socle-supervision.md, phase 7).
 * Source unique : crates/socle/interface/barre.js, servie telle quelle par daly-bms-server
 * (:8080) et home-rules (:8092) sous /socle/barre.js. Une page l'inclut par
 *
 *   <script src="/socle/barre.js" defer></script>
 *
 * La barre est fixée en haut de la fenêtre. Sa hauteur est publiée dans la variable CSS
 * --socle-barre-h (0 tant qu'elle n'est pas affichée) : les éléments fixes ou collants de
 * chaque interface s'en servent pour ne pas passer dessous.
 *
 * Navigation par niveaux ISA-101 :
 *   N1 vue d'ensemble, N2 fonction ou zone, N3 appareil (fiches, atteintes depuis N2),
 *   N4 diagnostic.
 * Les deux services sont sur le même hôte : daly-bms-server sur le port 8080, home-rules
 * sur le port 8092.
 *
 * Le groupe Alarmes porte une pastille : nombre d'alarmes à traiter (actives ou revenues
 * sans acquittement, hors sommeil), lu toutes les 30 s sur /api/v1/alerts/etat de
 * daly-bms-server ; rouge s'il y en a une critique.
 */
(function () {
  'use strict';
  if (window.__socleBarre) return;
  window.__socleBarre = true;

  var HAUTEUR = 34;
  var base = location.protocol + '//' + location.hostname;
  var DALY = base + ':8080';
  var HR = base + ':8092';

  /* Pages : [libellé, adresse, icône] (icônes reprises de l'ancienne barre latérale de
     daly-bms-server, que cette barre remplace). */
  var MENU = [
    { titre: "Vue d'ensemble", niveau: 1, pages: [
      ['Synoptique', DALY + '/dashboard/visualization', '⚡'],
      ['Énergie : prévision et plan', HR + '/#/energie', '📈']
    ] },
    { titre: 'Énergie', niveau: 2, pages: [
      ['Batteries BMS', DALY + '/dashboard', '🔋'],
      ['Compteurs ET112', DALY + '/dashboard/et112', '⚡'],
      ['Prises Tasmota', DALY + '/dashboard/tasmota', '🔌'],
      ['ATS CHINT', DALY + '/dashboard/ats', '🔀']
    ] },
    { titre: 'Maison', niveau: 2, pages: [
      ['Appareils et lieux', HR + '/#/appareils', '🏷️'],
      ['Musique', HR + '/musique/', '🎵'],
      ['Climatiseurs Toshiba', DALY + '/dashboard/toshiba', '❄️'],
      ['Relais BLE', DALY + '/dashboard/ble', '📡'],
      ['Matter', DALY + '/dashboard/matter', '🏠']
    ] },
    { titre: 'Automatismes', niveau: 2, pages: [
      ['Automatismes', HR + '/#/automatismes', '🧩'],
      ['Journal des évaluations', HR + '/#/journal', '📜']
    ] },
    { titre: 'Alarmes', niveau: 2, pages: [
      ['Alarmes en cours', DALY + '/dashboard/alerts#encours', '🔔'],
      ['Indicateurs', DALY + '/dashboard/alerts#indicateurs', '📊'],
      ["Règles d'alerte", DALY + '/dashboard/alerts', '📐'],
      ['Journal des alarmes', DALY + '/dashboard/alerts#journal', '🗒️']
    ] },
    { titre: 'Changements', niveau: 2, pages: [['Changements', HR + '/#/changements', '🔄']] },
    { titre: 'Diagnostic', niveau: 4, pages: [
      ['Monitoring', DALY + '/dashboard/monitor', '🖥'],
      ['Console', DALY + '/dashboard/console', '🔬'],
      ['Paramétrages BMS', DALY + '/dashboard/settings', '⚙'],
      ['Journaux', DALY + '/dashboard/logs', '📋'],
      ['État du serveur (JSON)', DALY + '/api/v1/system/status', '🔗']
    ] }
  ];

  /* Pages de niveau 3 (fiche d'un appareil), rattachées à leur groupe. */
  var FICHES = [
    { motif: /^\/dashboard\/bms\/[^/]+$/, groupe: 'Énergie', nom: "Fiche d'un BMS", port: '8080' },
    { motif: /^\/dashboard\/et112\/[^/]+$/, groupe: 'Énergie', nom: "Fiche d'un compteur ET112", port: '8080' },
    { motif: /^\/dashboard\/tasmota\/[^/]+$/, groupe: 'Énergie', nom: "Fiche d'une prise Tasmota", port: '8080' },
    { motif: /^\/programmes\/?$/, groupe: 'Automatismes', nom: 'Éditeur de programme', port: '8092' }
  ];

  /* Clé de comparaison d'une adresse : port, chemin sans « / » final, première partie du
   * fragment (#/appareils?appareil=… → #/appareils). */
  function cle(port, chemin, fragment) {
    var c = (chemin || '/').replace(/\/+$/, '') || '/';
    var f = (fragment || '').split('?')[0].split('/').slice(0, 2).join('/');
    return port + ' ' + c + ' ' + f;
  }
  function cleUrl(url) {
    var u = new URL(url);
    return cle(u.port, u.pathname, u.hash);
  }

  /* Fragment de la page : home-rules sans fragment affiche la liste des automatismes. */
  function fragment() {
    if (!location.hash && location.port === '8092' && location.pathname === '/') return '#/automatismes';
    return location.hash;
  }

  function pageCourante() {
    var port = location.port;
    var ici = cle(port, location.pathname, fragment());
    for (var g = 0; g < MENU.length; g++) {
      for (var p = 0; p < MENU[g].pages.length; p++) {
        if (cleUrl(MENU[g].pages[p][1]) === ici) {
          var n = MENU[g].niveau;
          // Fiche d'un appareil dans la page Appareils de home-rules.
          if (port === '8092' && /^#\/(appareils|objets)/.test(location.hash) && /[?&]appareil=/.test(location.hash)) {
            return { groupe: MENU[g].titre, nom: "Fiche d'un appareil", niveau: 3 };
          }
          return { groupe: MENU[g].titre, nom: MENU[g].pages[p][0], niveau: n };
        }
      }
    }
    for (var f = 0; f < FICHES.length; f++) {
      if (FICHES[f].port === port && FICHES[f].motif.test(location.pathname)) {
        return { groupe: FICHES[f].groupe, nom: FICHES[f].nom, niveau: 3 };
      }
    }
    // L'éditeur d'un automatisme (#/automatisme/<id>) relève du groupe Automatismes.
    if (port === '8092' && /^#\/automatisme\//.test(location.hash)) {
      return { groupe: 'Automatismes', nom: "Éditeur d'un automatisme", niveau: 3 };
    }
    return null;
  }

  var STYLE = [
    ':root{--socle-barre-h:' + HAUTEUR + 'px}',
    'body{padding-top:var(--socle-barre-h)!important}',
    '#socle-barre{position:fixed;top:0;left:0;right:0;height:' + HAUTEUR + 'px;z-index:2147483000;display:flex;align-items:center;gap:2px;',
    'padding:0 10px;background:var(--s-barre-fond,#1d2430);color:var(--s-barre-texte,#d7dde6);',
    'font:500 13px/1 var(--s-police,system-ui,sans-serif);letter-spacing:.01em;box-shadow:0 1px 0 rgba(0,0,0,.35);box-sizing:border-box}',
    '#socle-barre *{box-sizing:border-box}',
    '#socle-barre .sb-marque{font-weight:700;letter-spacing:.02em;margin-right:10px;white-space:nowrap;color:inherit;text-decoration:none}',
    '#socle-barre .sb-groupe{position:relative}',
    '#socle-barre .sb-bouton{all:unset;cursor:pointer;display:flex;align-items:center;gap:6px;height:' + HAUTEUR + 'px;padding:0 10px;color:inherit;white-space:nowrap}',
    '#socle-barre .sb-bouton:hover,#socle-barre .sb-bouton:focus-visible,#socle-barre .sb-groupe.ouvert>.sb-bouton{background:var(--s-barre-survol,#2b3442)}',
    '#socle-barre .sb-groupe.courant>.sb-bouton{background:var(--s-barre-actif,#3a4658);box-shadow:inset 0 -2px 0 var(--s-accent,#7fb0ff)}',
    '#socle-barre .sb-n{font-size:10px;padding:2px 4px;border-radius:3px;background:rgba(255,255,255,.1);color:var(--s-barre-attenue,#8f9aab)}',
    '#socle-barre .sb-menu{display:none;position:absolute;top:' + HAUTEUR + 'px;left:0;min-width:230px;padding:4px 0;margin:0;list-style:none;',
    'background:var(--s-barre-fond,#1d2430);border:1px solid rgba(255,255,255,.08);border-top:none;border-radius:0 0 6px 6px;box-shadow:0 8px 24px rgba(0,0,0,.35)}',
    '#socle-barre .sb-groupe.ouvert>.sb-menu{display:block}',
    '#socle-barre .sb-menu a{display:flex;align-items:center;gap:9px;padding:8px 14px;color:inherit;text-decoration:none;white-space:nowrap}',
    '#socle-barre .sb-ico{width:18px;flex:none;text-align:center;font-size:14px;line-height:1}',
    '#socle-barre .sb-menu a:hover,#socle-barre .sb-menu a:focus-visible{background:var(--s-barre-survol,#2b3442);outline:none}',
    '#socle-barre .sb-menu a[aria-current=page]{box-shadow:inset 3px 0 0 var(--s-accent,#7fb0ff);font-weight:600}',
    '#socle-barre .sb-ici{margin-left:auto;display:flex;align-items:center;gap:8px;color:var(--s-barre-attenue,#8f9aab);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}',
    '#socle-barre .sb-ici b{color:var(--s-barre-texte,#d7dde6);font-weight:500}',
    '#socle-barre .sb-pastille{display:inline-flex;align-items:center;justify-content:center;min-width:18px;height:18px;padding:0 5px;border-radius:9px;',
    'background:var(--s-alarme-haute,#ef6c00);color:var(--s-alarme-texte-sur,#fff);font-size:11px;font-weight:700}',
    '#socle-barre .sb-pastille.critique{background:var(--s-alarme-critique,#d32f2f)}',
    '#socle-barre .sb-pastille[hidden]{display:none}',
    '@media (max-width:900px){#socle-barre .sb-ici{display:none}#socle-barre .sb-n{display:none}}',
    '@media (max-width:640px){#socle-barre .sb-bouton{padding:0 6px}#socle-barre .sb-marque{display:none}}',
    '@media print{#socle-barre{display:none}body{padding-top:0!important}}'
  ].join('');

  function element(nom, attributs, texte) {
    var e = document.createElement(nom);
    for (var k in attributs) e.setAttribute(k, attributs[k]);
    if (texte != null) e.textContent = texte;
    return e;
  }

  function fermer(sauf) {
    var ouverts = document.querySelectorAll('#socle-barre .sb-groupe.ouvert');
    for (var i = 0; i < ouverts.length; i++) {
      if (ouverts[i] !== sauf) {
        ouverts[i].classList.remove('ouvert');
        ouverts[i].querySelector('.sb-bouton').setAttribute('aria-expanded', 'false');
      }
    }
  }

  function construire() {
    var style = element('style', { id: 'socle-barre-style' });
    style.textContent = STYLE;
    document.head.appendChild(style);

    var barre = element('nav', { id: 'socle-barre', 'aria-label': 'Navigation Santuario' });
    barre.appendChild(element('a', { class: 'sb-marque', href: DALY + '/dashboard/visualization', title: "Vue d'ensemble" }, 'Santuario'));

    MENU.forEach(function (g, i) {
      var groupe = element('div', { class: 'sb-groupe', 'data-groupe': g.titre });
      var bouton = element('button', { class: 'sb-bouton', type: 'button', 'aria-haspopup': 'true', 'aria-expanded': 'false', 'aria-controls': 'sb-menu-' + i });
      bouton.appendChild(element('span', {}, g.titre));
      bouton.appendChild(element('span', { class: 'sb-n', title: 'Niveau ISA-101' }, 'N' + g.niveau));
      var menu = element('ul', { class: 'sb-menu', id: 'sb-menu-' + i });
      g.pages.forEach(function (p) {
        var li = element('li', {});
        var a = element('a', { href: p[1] });
        a.appendChild(element('span', { class: 'sb-ico', 'aria-hidden': 'true' }, p[2] || ''));
        a.appendChild(document.createTextNode(p[0]));
        li.appendChild(a);
        menu.appendChild(li);
      });
      bouton.addEventListener('click', function (ev) {
        ev.stopPropagation();
        var ouvrir = !groupe.classList.contains('ouvert');
        fermer(groupe);
        groupe.classList.toggle('ouvert', ouvrir);
        bouton.setAttribute('aria-expanded', ouvrir ? 'true' : 'false');
        if (ouvrir) {
          var premier = menu.querySelector('a');
          if (premier && ev.detail === 0) premier.focus();
        }
      });
      groupe.appendChild(bouton);
      groupe.appendChild(menu);
      barre.appendChild(groupe);
    });

    barre.appendChild(element('div', { class: 'sb-ici', id: 'socle-barre-ici', 'aria-live': 'polite' }));
    document.body.insertBefore(barre, document.body.firstChild);

    document.addEventListener('click', function () { fermer(null); });
    document.addEventListener('keydown', function (ev) {
      if (ev.key === 'Escape') fermer(null);
    });
    window.addEventListener('hashchange', marquer);
    marquer();
    pastille();
  }

  /* Pastille du groupe Alarmes : alarmes à traiter (actives ou revenues non acquittées). */
  function pastille() {
    var bouton = document.querySelector('#socle-barre .sb-groupe[data-groupe="Alarmes"] .sb-bouton');
    if (!bouton || !window.fetch) return;
    var p = element('span', { class: 'sb-pastille', hidden: '' });
    bouton.appendChild(p);
    function lire() {
      if (document.hidden) return;
      fetch(DALY + '/api/v1/alerts/etat?resume=true', { cache: 'no-store' })
        .then(function (r) { return r.ok ? r.json() : null; })
        .then(function (e) {
          var r = e && e.resume;
          if (!r || !r.a_traiter) { p.hidden = true; return; }
          p.hidden = false;
          p.textContent = String(r.a_traiter);
          p.className = 'sb-pastille' + (r.critiques_a_traiter ? ' critique' : '');
          p.title = r.a_traiter + ' alarme(s) à traiter : ' + r.active_non_acquittee + ' active(s) non acquittée(s), ' +
            r.revenue_non_acquittee + ' revenue(s) non acquittée(s)' + (r.en_sommeil ? ' ; ' + r.en_sommeil + ' en sommeil' : '');
        })
        .catch(function () { p.hidden = true; });
    }
    lire();
    setInterval(lire, 30000);
    document.addEventListener('visibilitychange', function () { if (!document.hidden) lire(); });
  }

  /* Groupe, page et niveau de la page affichée. */
  function marquer() {
    var ici = pageCourante();
    var groupes = document.querySelectorAll('#socle-barre .sb-groupe');
    for (var i = 0; i < groupes.length; i++) {
      groupes[i].classList.toggle('courant', !!ici && groupes[i].getAttribute('data-groupe') === ici.groupe);
    }
    var liens = document.querySelectorAll('#socle-barre .sb-menu a');
    var cleIci = cle(location.port, location.pathname, fragment());
    for (var j = 0; j < liens.length; j++) {
      if (cleUrl(liens[j].href) === cleIci) liens[j].setAttribute('aria-current', 'page');
      else liens[j].removeAttribute('aria-current');
    }
    var zone = document.getElementById('socle-barre-ici');
    zone.textContent = '';
    if (ici) {
      zone.appendChild(element('span', { class: 'sb-n', title: 'Niveau ISA-101' }, 'N' + ici.niveau));
      zone.appendChild(document.createTextNode(ici.groupe + ' › '));
      zone.appendChild(element('b', {}, ici.nom));
    }
  }

  window.socleBarre = { menu: MENU, pageCourante: pageCourante, marquer: function () { if (document.getElementById('socle-barre')) marquer(); } };

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', construire);
  else construire();
})();
