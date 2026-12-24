// ── Cycle de vie ISA-18.2 : alarmes en cours et indicateurs ─────────────────────
// API : GET /api/v1/alerts/etat, POST /api/v1/alerts/etat/acquitter,
// POST /api/v1/alerts/etat/sommeil, POST /api/v1/alerts/silences (maintenance),
// POST /api/v1/alerts/silences/<id>/expire (réveil), GET /api/v1/alerts/indicateurs.
(function () {
  'use strict';
  if (!document.getElementById('panel-encours')) return;

  const ETATS = {
    active_non_acquittee: 'Active non acquittée',
    active_acquittee: 'Active acquittée',
    revenue_non_acquittee: 'Revenue non acquittée',
    en_sommeil: 'En sommeil',
  };
  const DUREES = [
    [1800, '30 min'], [3600, '1 h'], [14400, '4 h'], [28800, '8 h'],
    [86400, '24 h'], [259200, '3 jours'], [604800, '7 jours'],
  ];
  const $ = (id) => document.getElementById(id);
  let alarmes = [];
  let ouverte = null;   // alarme dont le formulaire de mise en sommeil est ouvert (règle|instance)
  let minuterie = null;

  function h(v) {
    return String(v == null ? '' : v).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  }
  function quand(ms) {
    return ms ? new Date(ms).toLocaleString('fr-FR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }) : '—';
  }
  function duree(ms) {
    const m = Math.max(0, Math.round(ms / 60000));
    if (m < 60) return m + ' min';
    const hres = Math.floor(m / 60);
    if (hres < 48) return hres + ' h ' + String(m % 60).padStart(2, '0');
    return Math.floor(hres / 24) + ' j ' + (hres % 24) + ' h';
  }
  function options(defaut) {
    return DUREES.map(([s, t]) => '<option value="' + s + '"' + (s === defaut ? ' selected' : '') + '>' + t + '</option>').join('');
  }
  function message(texte, erreur) {
    const m = $('isa-msg');
    m.textContent = texte || '';
    m.style.color = erreur ? 'var(--red)' : '';
  }
  async function envoyer(url, corps) {
    const r = await fetch(url, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: corps === undefined ? undefined : JSON.stringify(corps),
    });
    const texte = await r.text();
    let j = null;
    try { j = JSON.parse(texte); } catch (_) { /* réponse texte */ }
    if (!r.ok) throw new Error((j && j.errors && j.errors.join(' ; ')) || texte || ('HTTP ' + r.status));
    return j || {};
  }
  const cle = (a) => a.regle + '|' + a.instance;

  // ── En cours ──────────────────────────────────────────────────────────────────
  function compte(n, libelle, classe) {
    return '<div class="isa-compte' + (classe ? ' ' + classe : '') + '"><b>' + n + '</b><span>' + libelle + '</span></div>';
  }

  function afficherResume(r) {
    $('isa-resume').innerHTML =
      compte(r.a_traiter, 'à traiter', r.critiques_a_traiter ? 'critique' : (r.a_traiter ? 'a-traiter' : '')) +
      compte(r.critiques_a_traiter, 'critiques à traiter', r.critiques_a_traiter ? 'critique' : '') +
      compte(r.active_non_acquittee, 'actives non acquittées') +
      compte(r.revenue_non_acquittee, 'revenues non acquittées') +
      compte(r.active_acquittee, 'actives acquittées') +
      compte(r.en_sommeil, 'en sommeil') +
      compte(r.masquees, 'masquées (cause racine)') +
      compte(r.silences_actifs, 'silences actifs');
    const n = $('isa-onglet-n');
    n.hidden = !r.a_traiter;
    n.textContent = r.a_traiter;
    n.className = 'al-chip ' + (r.critiques_a_traiter ? 'chip-crit' : 'chip-warn');
    $('isa-ack-revenues').hidden = !r.revenue_non_acquittee;
  }

  function ligne(a, i) {
    const etat = '<span class="isa-etat ' + a.etat + '">' + h(ETATS[a.etat] || a.etat) + '</span>' +
      (a.sommeil ? '<span class="isa-sous">jusqu’au ' + h(quand(a.sommeil.jusqu_ms)) + ' — ' + h(a.sommeil.motif) + '</span>' : '');
    const quoi = '<b>' + h(a.description || a.regle) + '</b><span class="isa-sous">' + h(a.regle) +
      (a.etiquettes ? ' · ' + h(a.etiquettes) : '') + (a.origine === 'promql' ? ' · PromQL' : ' · BMS') + '</span>' +
      (a.masquee_par ? '<span class="isa-sous">Masquée par ' + h(a.masquee_par) + '</span>' : '');
    const depuis = h(quand(a.depuis_ms)) + '<span class="isa-sous">' + (a.active ? 'active depuis ' + h(duree(Date.now() - a.depuis_ms)) : 'revenue') + '</span>';
    const valeur = Number.isFinite(a.valeur) ? a.valeur.toFixed(2) : '—';
    const b = [];
    if (!a.acquittee || a.non_acquittes > 0) {
      b.push('<button type="button" class="al-btn" data-action="acquitter" data-i="' + i + '">Acquitter' + (a.non_acquittes > 1 ? ' (' + a.non_acquittes + ')' : '') + '</button>');
    }
    if (a.sommeil) {
      b.push('<button type="button" class="al-btn" data-action="reveiller" data-i="' + i + '">Réveiller</button>');
    } else {
      b.push('<button type="button" class="al-btn" data-action="sommeil" data-i="' + i + '" aria-expanded="' + (ouverte === cle(a)) + '">Mettre en sommeil…</button>');
    }
    let html = '<tr><td class="isa-prio ' + h(a.severite) + '" title="' + (a.severite === 'critical' ? 'Critique' : 'Avertissement') + '"></td>' +
      '<td>' + etat + '</td><td>' + quoi + '</td><td>' + depuis + '</td><td>' + valeur + '</td>' +
      '<td><div class="isa-boutons">' + b.join('') + '</div></td></tr>';
    if (ouverte === cle(a) && !a.sommeil) {
      html += '<tr><td class="isa-prio"></td><td colspan="5"><div class="isa-form" style="padding:0.25rem 0;margin:0;">' +
        '<div class="al-field"><label for="isa-s-duree">Durée</label><select id="isa-s-duree" class="al-input">' + options(3600) + '</select></div>' +
        '<div class="al-field" style="flex:1 1 260px;"><label for="isa-s-motif">Motif (obligatoire)</label>' +
        '<input id="isa-s-motif" class="al-input" maxlength="200" placeholder="Intervention en cours, capteur en panne…"></div>' +
        '<button type="button" class="al-btn" data-action="sommeil-ok" data-i="' + i + '">Mettre en sommeil</button>' +
        '<button type="button" class="al-btn" data-action="sommeil-annuler">Annuler</button></div></td></tr>';
    }
    return html;
  }

  function afficherListe() {
    const l = $('isa-liste');
    if (!alarmes.length) {
      l.innerHTML = '<div class="isa-vide">Aucune alarme active ni revenue sans acquittement.</div>';
      return;
    }
    l.innerHTML = '<table class="isa-table"><thead><tr><th class="isa-prio"></th><th>État</th><th>Alarme</th><th>Depuis</th><th>Valeur</th><th>Actions</th></tr></thead><tbody>' +
      alarmes.map(ligne).join('') + '</tbody></table>';
    const motif = $('isa-s-motif');
    if (motif && document.activeElement === document.body) motif.focus();
  }

  async function chargerEtat() {
    try {
      const r = await fetch('/api/v1/alerts/etat', { cache: 'no-store' });
      if (!r.ok) throw new Error(await r.text() || ('HTTP ' + r.status));
      const e = await r.json();
      alarmes = e.alarmes;
      if (ouverte && !alarmes.some((a) => cle(a) === ouverte)) ouverte = null;
      afficherResume(e.resume);
      // Ne pas effacer un motif en cours de saisie.
      if (!(ouverte && $('isa-s-motif') && $('isa-s-motif').value)) afficherListe();
    } catch (err) {
      message('État des alarmes indisponible : ' + err.message, true);
    }
  }

  $('isa-liste').addEventListener('click', async (ev) => {
    const btn = ev.target.closest('button[data-action]');
    if (!btn) return;
    const a = alarmes[Number(btn.dataset.i)];
    const action = btn.dataset.action;
    try {
      if (action === 'acquitter') {
        const r = await envoyer('/api/v1/alerts/etat/acquitter', { regle: a.regle, instance: a.instance });
        message(r.acquittes + ' déclenchement(s) acquitté(s) : ' + (a.description || a.regle));
      } else if (action === 'sommeil') {
        ouverte = ouverte === cle(a) ? null : cle(a);
        afficherListe();
        if ($('isa-s-motif')) $('isa-s-motif').focus();
        return;
      } else if (action === 'sommeil-annuler') {
        ouverte = null;
        afficherListe();
        return;
      } else if (action === 'sommeil-ok') {
        const motif = $('isa-s-motif').value.trim();
        if (!motif) {
          $('isa-s-motif').setAttribute('aria-invalid', 'true');
          $('isa-s-motif').focus();
          message('Le motif est obligatoire.', true);
          return;
        }
        const duree_s = Number($('isa-s-duree').value);
        await envoyer('/api/v1/alerts/etat/sommeil', { regle: a.regle, instance: a.instance, duree_s, motif });
        ouverte = null;
        message('En sommeil : ' + (a.description || a.regle));
      } else if (action === 'reveiller') {
        await envoyer('/api/v1/alerts/silences/' + a.sommeil.silence + '/expire');
        message('Réveillée : ' + (a.description || a.regle) + (a.sommeil.motif ? ' (silence « ' + a.sommeil.motif + ' » levé)' : ''));
      }
    } catch (err) {
      message(err.message, true);
    }
    chargerEtat();
  });

  $('isa-ack-revenues').addEventListener('click', async () => {
    try {
      const r = await envoyer('/api/v1/alerts/etat/acquitter', { revenues: true });
      message(r.acquittes + ' déclenchement(s) d’alarmes revenues acquitté(s).');
    } catch (err) {
      message(err.message, true);
    }
    chargerEtat();
  });

  $('isa-maint-duree').innerHTML = options(14400);
  $('isa-maint-ouvrir').addEventListener('click', () => {
    const f = $('isa-maint');
    f.hidden = !f.hidden;
    $('isa-maint-ouvrir').setAttribute('aria-expanded', String(!f.hidden));
    if (!f.hidden) $('isa-maint-filtres').focus();
  });
  $('isa-maint').addEventListener('submit', async (ev) => {
    ev.preventDefault();
    const matchers = $('isa-maint-filtres').value.split('\n').map((l) => l.trim()).filter(Boolean);
    const comment = $('isa-maint-motif').value.trim();
    if (!comment) {
      message('Le motif de la maintenance est obligatoire.', true);
      $('isa-maint-motif').focus();
      return;
    }
    try {
      const r = await envoyer('/api/v1/alerts/silences', { matchers, duration_secs: Number($('isa-maint-duree').value), comment });
      message('Maintenance enregistrée (silence n° ' + r.silence.id + ', jusqu’au ' + quand(r.silence.ends_ms) + ').');
      $('isa-maint').hidden = true;
      $('isa-maint-ouvrir').setAttribute('aria-expanded', 'false');
      $('isa-maint-motif').value = '';
    } catch (err) {
      message(err.message, true);
    }
    chargerEtat();
  });

  // ── Indicateurs ───────────────────────────────────────────────────────────────
  function tableau(entetes, lignes, vide) {
    if (!lignes.length) return '<div class="isa-vide" style="padding:0.75rem;">' + vide + '</div>';
    return '<table class="isa-table"><thead><tr>' + entetes.map((e) => '<th>' + e + '</th>').join('') + '</tr></thead><tbody>' +
      lignes.map((l) => '<tr>' + l.map((c) => '<td>' + c + '</td>').join('') + '</tr>').join('') + '</tbody></table>';
  }
  const nom = (x) => '<b>' + h(x.description || x.regle) + '</b><span class="isa-sous">' + h(x.regle) + (x.etiquettes ? ' · ' + h(x.etiquettes) : '') + '</span>';

  async function chargerIndicateurs() {
    const jours = $('isa-jours').value;
    $('isa-ind-msg').textContent = 'Chargement…';
    try {
      const r = await fetch('/api/v1/alerts/indicateurs?jours=' + encodeURIComponent(jours), { cache: 'no-store' });
      if (!r.ok) throw new Error(await r.text() || ('HTTP ' + r.status));
      const x = await r.json();
      const s = x.seuils;
      const acq = x.acquittement;
      const pctAcq = x.total ? Math.round((acq.acquittes * 100) / x.total) : 0;
      $('isa-kpi').innerHTML =
        compte(x.total, 'déclenchements en ' + x.jours + ' j (' + x.critiques + ' critiques)') +
        compte(x.moyenne_par_jour, 'par jour en moyenne (cible ≤ ' + s.cible_par_jour + ')', x.moyenne_par_jour > s.cible_par_jour ? 'hors-cible' : '') +
        compte(x.pointe_10min ? x.pointe_10min.nombre : 0, 'pointe en 10 min' + (x.pointe_10min ? ' (' + quand(x.pointe_10min.debut_ms) + ')' : ''),
          x.pointe_10min && x.pointe_10min.nombre > s.avalanche ? 'hors-cible' : '') +
        compte(x.periodes_avalanche, 'avalanches (> ' + s.avalanche + ' en 10 min)', x.periodes_avalanche ? 'hors-cible' : '') +
        compte(x.permanentes.length, 'permanentes (> ' + s.permanente_h + ' h)', x.permanentes.length ? 'hors-cible' : '') +
        compte(x.battantes.length, 'battantes (≥ ' + s.battante_rafale + ' en ' + s.battante_fenetre_s + ' s)', x.battantes.length ? 'hors-cible' : '') +
        compte(pctAcq + ' %', 'acquittés' + (acq.delai_median_min != null ? ', délai médian ' + acq.delai_median_min + ' min' : ''));

      const max = Math.max(1, ...x.par_jour.map((j) => j.total));
      $('isa-barres').innerHTML = x.par_jour.map((j) =>
        '<div class="isa-barre" title="' + h(j.jour) + ' : ' + j.total + ' (' + j.critiques + ' critiques, ' + j.avertissements + ' avertissements)">' +
        '<i class="w" style="height:' + (j.avertissements * 100 / max) + '%"></i><i class="c" style="height:' + (j.critiques * 100 / max) + '%"></i></div>').join('');
      const premier = x.par_jour[0];
      const dernier = x.par_jour[x.par_jour.length - 1];
      $('isa-axe').innerHTML = premier ? '<span>' + h(premier.jour) + '</span><span>max ' + max + ' par jour</span><span>' + h(dernier.jour) + '</span>' : '';

      $('isa-top').innerHTML = tableau(['Alarme', 'Nombre', 'Part'],
        x.top10.map((t) => [nom(t), String(t.nombre), t.part_pct + ' %']), 'Aucun déclenchement sur la période.');
      $('isa-battantes').innerHTML = tableau(['Alarme', 'Rafales', 'Déclenchements'],
        x.battantes.map((b) => [nom(b), String(b.rafales), String(b.declenchements)]), 'Aucune alarme battante.');
      $('isa-permanentes').innerHTML = tableau(['Alarme', 'Active depuis'],
        x.permanentes.map((p) => [nom(p), h(quand(p.depuis_ms)) + '<span class="isa-sous">' + p.heures + ' h</span>']), 'Aucune alarme permanente.');
      $('isa-ind-msg').textContent = '';
    } catch (err) {
      $('isa-ind-msg').textContent = 'Indicateurs indisponibles : ' + err.message;
    }
  }
  $('isa-jours').addEventListener('change', chargerIndicateurs);

  // ── Onglets ───────────────────────────────────────────────────────────────────
  document.addEventListener('al-tab', (ev) => {
    if (minuterie) {
      clearInterval(minuterie);
      minuterie = null;
    }
    if (ev.detail === 'encours') {
      chargerEtat();
      minuterie = setInterval(chargerEtat, 15000);
    } else if (ev.detail === 'indicateurs') {
      chargerIndicateurs();
    }
  });
  // Compteur de l'onglet dès l'ouverture de la page.
  if ($('panel-encours').hidden) chargerEtat();
  else if (!minuterie) {
    chargerEtat();
    minuterie = setInterval(chargerEtat, 15000);
  }
  if (!$('panel-indicateurs').hidden) chargerIndicateurs();
})();
