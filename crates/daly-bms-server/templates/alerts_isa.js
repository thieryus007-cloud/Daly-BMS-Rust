// ── Indicateurs ISA-18.2 ────────────────────────────────────────────────────────
// API : GET /api/v1/alerts/indicateurs. Les alarmes en cours (vues, sommeil, maintenance) sont un
// écran de l'application de la maison (:8100/alarmes).
(function () {
  'use strict';
  if (!document.getElementById('panel-indicateurs')) return;

  const $ = (id) => document.getElementById(id);

  function h(v) {
    return String(v == null ? '' : v).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  }
  function quand(ms) {
    return ms ? new Date(ms).toLocaleString('fr-FR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' }) : '—';
  }
  function compte(n, libelle, classe) {
    return '<div class="isa-compte' + (classe ? ' ' + classe : '') + '"><b>' + n + '</b><span>' + libelle + '</span></div>';
  }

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

  document.addEventListener('al-tab', (ev) => { if (ev.detail === 'indicateurs') chargerIndicateurs(); });
  if (!$('panel-indicateurs').hidden) chargerIndicateurs();
})();
