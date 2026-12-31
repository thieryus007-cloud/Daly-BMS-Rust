/*
 * Menu commun des pages de la maison (docs/PLAN-socle-supervision.md, phase 7).
 * Source unique : crates/socle/interface/barre.js, servie telle quelle par daly-bms-server
 * (:8080) et home-rules (:8092) sous /socle/barre.js. Une page l'inclut par
 *
 *   <link rel="stylesheet" href="/socle/design-tokens.css">
 *   <link rel="stylesheet" href="/socle/barre.css">
 *   <script src="/socle/theme.js"></script>
 *   <script src="/socle/barre.js" defer></script>
 *
 * Même menu que l'application de la maison (:8100) : ses écrans à gauche, ou en bas sur un
 * téléphone ; en haut, les pages du même groupe en onglets, et « Toutes les pages ». La place
 * prise est publiée en variables CSS, pour les éléments fixes ou collants de chaque interface :
 *   --socle-barre-h  haut, --socle-rail-w  gauche, --socle-bas-h  bas (0 si rien n'est affiché).
 * Dans un cadre (Énergie › Synoptique), rien n'est affiché : la page autour a déjà son menu.
 *
 * Niveaux ISA-101 (dans l'infobulle des onglets) : N1 vue d'ensemble, N2 fonction ou zone,
 * N3 appareil (fiches, atteintes depuis N2), N4 diagnostic. Les services sont sur le même hôte.
 *
 * L'entrée Alarmes porte une pastille : nombre d'alarmes à traiter (actives ou revenues
 * sans acquittement, hors sommeil), lu toutes les 30 s sur /api/v1/alerts/etat de
 * daly-bms-server ; rouge s'il y en a une critique.
 */
(function () {
  'use strict';
  if (window.__socleBarre) return;
  window.__socleBarre = true;

  var base = location.protocol + '//' + location.hostname;
  var DALY = base + ':8080';
  var HR = base + ':8092';
  var MAISON = base + ':8100';
  var CADRE = window.top !== window.self;

  /* Écrans de l'application de la maison : [chemin, titre, icône, place, en bas d'un téléphone].
     Mêmes entrées, même ordre que contrib/maison/ui/src/routes.ts (vérifié par routes.test.ts). */
  var ECRANS = [
    ['/', 'Accueil', 'house', 'haut', true],
    ['/energie', 'Énergie', 'zap', 'haut', true],
    ['/pieces', 'Pièces', 'layers', 'haut', true],
    ['/confort', 'Confort', 'thermometer', 'haut', false],
    ['/meteo', 'Météo', 'cloud-sun', 'haut', false],
    ['/lumieres', 'Lumières', 'lightbulb', 'haut', false],
    ['/securite', 'Sécurité', 'shield', 'haut', true],
    ['/presence', 'Présence', 'radar', 'haut', false],
    ['/musique', 'Musique', 'music-2', 'haut', false],
    ['/appareils', 'Appareils', 'plug', 'bas', false],
    ['/alarmes', 'Alarmes', 'bell', 'bas', false],
    ['/plus', 'Plus', 'ellipsis', 'bas', true]
  ];

  /* Pages : [libellé, adresse, icône, écran de la maison dont elles relèvent, onglet court].
     `aussi` : pages d'un autre groupe, montrées en plus dans les onglets ([groupe, libellé]). */
  var MENU = [
    { titre: 'Énergie', niveau: 2, pages: [
      ['Synoptique', DALY + '/dashboard/visualization', 'network', '/energie'],
      ['Énergie : prévision et plan', HR + '/#/energie', 'trending-up', '/energie', 'Prévision et plan'],
      ['Batteries BMS', DALY + '/dashboard', 'battery-charging', '/energie', 'Batteries'],
      ['Compteurs ET112', DALY + '/dashboard/et112', 'gauge', '/energie', 'Compteurs'],
      ['Prises Tasmota', DALY + '/dashboard/tasmota', 'plug', '/energie', 'Prises'],
      ['ATS CHINT', DALY + '/dashboard/ats', 'git-compare-arrows', '/energie', 'Commutateur']
    ] },
    { titre: 'Maison', niveau: 2, pages: [
      ['Appareils et lieux', HR + '/#/appareils', 'tag', '/appareils'],
      ['Climatiseurs Toshiba', DALY + '/dashboard/toshiba', 'snowflake', '/confort', 'Climatiseurs'],
      ['Musique', HR + '/musique/', 'music-2', '/musique', 'Bibliothèque musicale'],
      ['Relais BLE', DALY + '/dashboard/ble', 'radio', '/appareils'],
      ['Matter', DALY + '/dashboard/matter', 'house', '/appareils']
    ] },
    { titre: 'Automatismes', niveau: 2, aussi: [['Maison', 'Appareils et lieux'], ['Énergie', 'Énergie : prévision et plan']], pages: [
      ['Automatismes', HR + '/#/automatismes', 'workflow', '/plus'],
      ['Journal des évaluations', HR + '/#/journal', 'clipboard-list', '/plus'],
      ['Changements', HR + '/#/changements', 'refresh-cw', '/plus']
    ] },
    { titre: 'Alarmes', niveau: 2, pages: [
      ['Alarmes en cours', DALY + '/dashboard/alerts#encours', 'bell', '/alarmes', 'En cours'],
      ['Indicateurs', DALY + '/dashboard/alerts#indicateurs', 'chart-column', '/alarmes'],
      ["Règles d'alerte", DALY + '/dashboard/alerts', 'pencil-ruler', '/alarmes'],
      ['Journal des alarmes', DALY + '/dashboard/alerts#journal', 'notebook-text', '/alarmes', 'Journal']
    ] },
    { titre: 'Diagnostic', niveau: 4, pages: [
      ['Monitoring', DALY + '/dashboard/monitor', 'activity', '/plus'],
      ['Console', DALY + '/dashboard/console', 'terminal', '/plus'],
      ['Paramétrages BMS', DALY + '/dashboard/settings', 'settings', '/plus'],
      ['Journaux', DALY + '/dashboard/logs', 'file-text', '/plus'],
      ['État du serveur (JSON)', DALY + '/api/v1/system/status', 'server', '/plus', 'État (JSON)']
    ] }
  ];

  /* Pages de niveau 3 (fiche d'un appareil), rattachées à la page qui les liste. */
  var FICHES = [
    { motif: /^\/dashboard\/bms\/[^/]+$/, groupe: 'Énergie', de: 'Batteries BMS', nom: "Fiche d'un BMS", port: '8080' },
    { motif: /^\/dashboard\/et112\/[^/]+$/, groupe: 'Énergie', de: 'Compteurs ET112', nom: "Fiche d'un compteur ET112", port: '8080' },
    { motif: /^\/dashboard\/tasmota\/[^/]+$/, groupe: 'Énergie', de: 'Prises Tasmota', nom: "Fiche d'une prise Tasmota", port: '8080' },
    { motif: /^\/visualization\/?$/, groupe: 'Énergie', de: 'Synoptique', nom: 'Synoptique', port: '8080' },
    { motif: /^\/programmes\/?$/, groupe: 'Automatismes', de: 'Automatismes', nom: 'Éditeur de programme', port: '8092' }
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

  /* Page affichée : { groupe, nom, niveau, page (entrée du menu dont elle relève) }. */
  function pageCourante() {
    // Fragment propre à une page de daly-bms-server (onglet de Matter, BMS choisi) : sans lui.
    return pageDe(fragment()) || (location.port === '8080' && location.hash ? pageDe('') : null);
  }
  function pageDe(f0) {
    var port = location.port;
    var ici = cle(port, location.pathname, f0);
    var g, p, n;
    for (g = 0; g < MENU.length; g++) {
      for (p = 0; p < MENU[g].pages.length; p++) {
        if (cleUrl(MENU[g].pages[p][1]) === ici) {
          n = /visualization|#\/energie/.test(MENU[g].pages[p][1]) ? 1 : MENU[g].niveau;
          // Fiche d'un appareil dans la page Appareils de home-rules.
          if (port === '8092' && /^#\/(appareils|objets)/.test(location.hash) && /[?&]appareil=/.test(location.hash)) {
            return { groupe: MENU[g].titre, nom: "Fiche d'un appareil", niveau: 3, page: MENU[g].pages[p] };
          }
          return { groupe: MENU[g].titre, nom: MENU[g].pages[p][0], niveau: n, page: MENU[g].pages[p] };
        }
      }
    }
    for (var f = 0; f < FICHES.length; f++) {
      if (FICHES[f].port === port && FICHES[f].motif.test(location.pathname)) {
        return { groupe: FICHES[f].groupe, nom: FICHES[f].nom, niveau: 3, page: entree(FICHES[f].groupe, FICHES[f].de) };
      }
    }
    // L'éditeur d'un automatisme (#/automatisme/<id>) relève du groupe Automatismes.
    if (port === '8092' && /^#\/automatisme\//.test(location.hash)) {
      return { groupe: 'Automatismes', nom: "Éditeur d'un automatisme", niveau: 3, page: entree('Automatismes', 'Automatismes') };
    }
    return null;
  }

  function entree(groupe, nom) {
    for (var g = 0; g < MENU.length; g++) {
      if (MENU[g].titre !== groupe) continue;
      for (var p = 0; p < MENU[g].pages.length; p++) if (MENU[g].pages[p][0] === nom) return MENU[g].pages[p];
    }
    return null;
  }

  function element(nom, attributs, texte) {
    var e = document.createElement(nom);
    for (var k in attributs) e.setAttribute(k, attributs[k]);
    if (texte != null) e.textContent = texte;
    return e;
  }
  function icone(nom) {
    var ns = 'http://www.w3.org/2000/svg';
    var s = document.createElementNS(ns, 'svg');
    s.setAttribute('aria-hidden', 'true');
    var u = document.createElementNS(ns, 'use');
    u.setAttribute('href', '/socle/icones.svg#' + nom);
    s.appendChild(u);
    return s;
  }
  function marque() {
    var a = element('a', { class: 'sb-marque', href: MAISON + '/', title: "Accueil de la maison", 'aria-label': 'Accueil de la maison' });
    a.innerHTML = '<svg viewBox="0 0 40 40" aria-hidden="true"><rect x="2" y="2" width="36" height="36" rx="11" fill="var(--s-marche-fond)"/>' +
      '<path d="M9 28h22M11 23h18M13 18h14" stroke="var(--s-marche-encre)" stroke-width="2.4" stroke-linecap="round"/><circle cx="20" cy="11.5" r="3.2" fill="var(--s-solaire)"/></svg>';
    return a;
  }
  function lienEcran(e, classe) {
    var a = element('a', { class: 'sb-e' + (classe || ''), href: MAISON + e[0], 'data-ecran': e[0] });
    a.appendChild(icone(e[2]));
    a.appendChild(element('span', {}, e[1]));
    return a;
  }

  /* Clair ou sombre, d'un appui : le même choix pour toutes les pages de la maison. */
  function boutonTheme(classe) {
    // Page toujours sombre : pas de bouton, sa place reste.
    if (document.documentElement.hasAttribute('data-toujours-sombre')) return element('span', { class: classe === 'sb-theme' ? '' : 'sb-fin' });
    var b = element('button', { class: classe, type: 'button' });
    function dessiner() {
      var s = window.socleTheme.sombre();
      b.textContent = '';
      b.appendChild(icone(s ? 'sun' : 'moon'));
      b.appendChild(element('span', {}, classe === 'sb-theme' ? (s ? 'Thème clair' : 'Thème sombre') : s ? 'Clair' : 'Sombre'));
      b.title = s ? 'Passer en clair' : 'Passer en sombre';
      b.setAttribute('aria-label', s ? 'Passer en thème clair' : 'Passer en thème sombre');
    }
    b.addEventListener('click', function () { window.socleTheme.basculer(); });
    window.addEventListener('socle-theme', dessiner);
    dessiner();
    return b;
  }

  function ouvrir(oui) {
    var panneau = document.getElementById('socle-pages');
    var bouton = document.querySelector('#socle-barre .sb-toutes');
    if (!panneau || panneau.hidden === !oui) return;
    panneau.hidden = !oui;
    bouton.setAttribute('aria-expanded', oui ? 'true' : 'false');
  }

  function construire() {
    if (CADRE) return;

    var rail = element('nav', { id: 'socle-rail', 'aria-label': 'Navigation principale' });
    rail.appendChild(marque());
    ECRANS.forEach(function (e) { if (e[3] === 'haut') rail.appendChild(lienEcran(e)); });
    if (window.socleTheme) rail.appendChild(boutonTheme('sb-e sb-fin'));
    ECRANS.forEach(function (e) { if (e[3] === 'bas') rail.appendChild(lienEcran(e)); });

    var bas = element('nav', { id: 'socle-bas', 'aria-label': 'Navigation' });
    ECRANS.forEach(function (e) { if (e[4]) bas.appendChild(lienEcran(e)); });

    var barre = element('nav', { id: 'socle-barre', 'aria-label': 'Pages du groupe' });
    barre.appendChild(element('div', { class: 'sb-onglets', id: 'socle-onglets' }));
    var bouton = element('button', { class: 'sb-toutes', type: 'button', 'aria-expanded': 'false', 'aria-controls': 'socle-pages', title: 'Toutes les pages' });
    bouton.appendChild(icone('layout-grid'));
    bouton.appendChild(element('span', {}, 'Toutes les pages'));
    bouton.addEventListener('click', function (ev) {
      ev.stopPropagation();
      var panneau = document.getElementById('socle-pages');
      ouvrir(panneau.hidden);
      if (!panneau.hidden && ev.detail === 0) panneau.querySelector('a').focus();
    });
    barre.appendChild(bouton);

    var panneau = element('div', { id: 'socle-pages', hidden: '', role: 'group', 'aria-label': 'Toutes les pages' });
    MENU.forEach(function (g) {
      var bloc = element('div', {});
      bloc.appendChild(element('p', { class: 'sb-titre' }, g.titre));
      g.pages.forEach(function (p) {
        var a = element('a', { href: p[1] });
        a.appendChild(icone(p[2]));
        a.appendChild(document.createTextNode(p[0]));
        bloc.appendChild(a);
      });
      panneau.appendChild(bloc);
    });
    // Sur un téléphone, le menu de gauche n'est pas affiché : le thème se choisit ici.
    if (window.socleTheme) panneau.appendChild(boutonTheme('sb-theme'));
    panneau.addEventListener('click', function (ev) { if (!ev.target.closest('a')) ev.stopPropagation(); });

    [panneau, bas, barre, rail].forEach(function (e) { document.body.insertBefore(e, document.body.firstChild); });

    document.addEventListener('click', function () { ouvrir(false); });
    document.addEventListener('keydown', function (ev) {
      if (ev.key !== 'Escape' || document.getElementById('socle-pages').hidden) return;
      ouvrir(false);
      bouton.focus();
    });
    window.addEventListener('hashchange', marquer);
    marquer();
    pastille();
  }

  /* Pastille des alarmes à traiter (actives ou revenues non acquittées) ; sur un téléphone,
   * l'écran Alarmes est rangé dans Plus : la pastille aussi. */
  function pastille() {
    var porteurs = document.querySelectorAll('#socle-rail [data-ecran="/alarmes"], #socle-bas [data-ecran="/plus"]');
    if (!porteurs.length || !window.fetch) return;
    var badges = [];
    for (var i = 0; i < porteurs.length; i++) {
      var b = element('b', { class: 'sb-pastille', hidden: '' });
      porteurs[i].appendChild(b);
      badges.push(b);
    }
    function montrer(r) {
      badges.forEach(function (p) {
        p.hidden = !r || !r.a_traiter;
        if (p.hidden) return;
        p.textContent = String(r.a_traiter);
        p.className = 'sb-pastille' + (r.critiques_a_traiter ? ' critique' : '');
        p.title = r.a_traiter + ' alarme(s) à traiter : ' + r.active_non_acquittee + ' active(s) non acquittée(s), ' +
          r.revenue_non_acquittee + ' revenue(s) non acquittée(s)' + (r.en_sommeil ? ' ; ' + r.en_sommeil + ' en sommeil' : '');
      });
    }
    function lire() {
      if (document.hidden) return;
      fetch(DALY + '/api/v1/alerts/etat?resume=true', { cache: 'no-store' })
        .then(function (r) { return r.ok ? r.json() : null; })
        .then(function (e) { montrer(e && e.resume); })
        .catch(function () { montrer(null); });
    }
    lire();
    setInterval(lire, 30000);
    document.addEventListener('visibilitychange', function () { if (!document.hidden) lire(); });
  }

  /* Écran, groupe et onglet de la page affichée. */
  function marquer() {
    var ici = pageCourante();
    var liens = document.querySelectorAll('#socle-rail .sb-e[data-ecran], #socle-bas .sb-e[data-ecran]');
    var ecran = ici && ici.page ? ici.page[3] : null;
    var i, a, bas;
    for (i = 0; i < liens.length; i++) {
      bas = liens[i].parentNode.id === 'socle-bas';
      // Un écran absent du bas d'un téléphone y est rangé dans Plus.
      a = liens[i].getAttribute('data-ecran');
      if (ecran && (a === ecran || (bas && a === '/plus' && !document.querySelector('#socle-bas [data-ecran="' + ecran + '"]')))) liens[i].setAttribute('aria-current', 'true');
      else liens[i].removeAttribute('aria-current');
    }
    var adresse = ici && ici.page ? ici.page[1] : '';
    var pages = document.querySelectorAll('#socle-pages a');
    for (i = 0; i < pages.length; i++) {
      if (pages[i].getAttribute('href') === adresse) pages[i].setAttribute('aria-current', 'page');
      else pages[i].removeAttribute('aria-current');
    }
    var zone = document.getElementById('socle-onglets');
    zone.textContent = '';
    zone.hidden = !ici;
    MENU.forEach(function (g) {
      if (!ici || g.titre !== ici.groupe) return;
      g.pages.concat((g.aussi || []).map(function (a) { return entree(a[0], a[1]); })).forEach(function (p) {
        var l = element('a', { href: p[1], title: p[0] }, p[4] || p[0]);
        if (p === ici.page) {
          l.setAttribute('aria-current', 'page');
          l.title = ici.nom + ' (niveau ISA-101 : N' + ici.niveau + ')';
        }
        zone.appendChild(l);
      });
    });
    var actif = zone.querySelector('[aria-current]');
    if (actif) zone.scrollLeft = actif.offsetLeft - (zone.clientWidth - actif.offsetWidth) / 2;
  }

  window.socleBarre = { menu: MENU, ecrans: ECRANS, pageCourante: pageCourante, marquer: function () { if (document.getElementById('socle-barre')) marquer(); } };

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', construire);
  else construire();
})();
