// Éditeur graphique des règles d'alerte : onglet « Graphe » de /dashboard/alerts.
// React 18 + ReactFlow 11, embarqués dans le binaire (/static/vendor), sans JSX.
// Inclus par Askama : ne jamais écrire deux accolades ouvrantes de suite, ni une
// accolade ouvrante suivie de « % » ou de « # ».
(function () {
  'use strict';
  const root = document.getElementById('al-editor');
  if (!root) return;
  if (!window.React || !window.ReactDOM || !window.ReactFlow) {
    root.textContent = 'Bibliothèques React / ReactFlow non chargées : éditeur indisponible.';
    return;
  }
  const h = React.createElement;
  const { useState, useEffect, useMemo, useRef, useCallback } = React;
  const { ReactFlow, Background, Controls, Handle, Position, MarkerType } = window.ReactFlow;

  const TYPE_COLOR = { data: 'var(--accent)', op: 'var(--purple)', seuil: 'var(--orange)', sortie: 'var(--green)' };
  const STATE = {
    ok:   ['Inactive', 'chip-ok', 'var(--green)'],
    pend: ['En attente', 'chip-pend', 'var(--orange)'],
    fire: ['Déclenchée', 'chip-fire', 'var(--red)'],
    err:  ['Erreur', 'chip-err', 'var(--red)'],
    neu:  ['Non évaluée', 'chip-bms', 'var(--muted)'],
  };
  const NODE_LABEL = { data: 'Métrique', op: 'Opération', seuil: 'Seuil', alerte: 'Alerte', sortie: 'Sorties' };
  const ID_RE = /^[a-z][a-z0-9_]{0,63}$/;
  const MAX_FOR_SECS = 7 * 24 * 3600;

  // ── Utilitaires ─────────────────────────────────────────────────────────────
  function fmtNum(v) {
    if (v == null || !Number.isFinite(v)) return '—';
    const a = Math.abs(v);
    const d = Number.isInteger(v) ? 0 : a < 10 ? 3 : a < 100 ? 2 : 1;
    return v.toLocaleString('fr-FR', { maximumFractionDigits: d });
  }
  function withUnit(v, unit) { return fmtNum(v) + (unit ? ' ' + unit : ''); }
  function fmtMs(ms) { return ms ? new Date(ms).toLocaleString('fr-FR') : '—'; }
  function fmtSecs(s) {
    if (s >= 3600 && s % 3600 === 0) return (s / 3600) + ' h';
    if (s >= 60 && s % 60 === 0) return (s / 60) + ' min';
    return s + ' s';
  }
  function fmtFor(s) { return s > 0 ? 'pendant ' + fmtSecs(s) : 'immédiat'; }
  function unitFor(metric) {
    if (!metric) return '';
    if (/_mv$/.test(metric)) return 'mV';
    if (/voltage|_v$/.test(metric)) return 'V';
    if (/_soc$|percent/.test(metric)) return '%';
    if (/_seconds$/.test(metric)) return 's';
    if (/temp/.test(metric)) return '°C';
    if (/_a$/.test(metric)) return 'A';
    if (/_w$|power/.test(metric)) return 'W';
    return '';
  }
  // Expression simple : [-]métrique[{filtre}] ; sinon expression libre.
  function parseExpr(expr) {
    const m = /^\s*(-)?\s*([A-Za-z_:][A-Za-z0-9_:]*)\s*(?:\{(.*)\})?\s*$/.exec(expr || '');
    return m ? { neg: !!m[1], metric: m[2], filter: m[3] || '' } : null;
  }
  function buildExpr(b) {
    const f = b.filter.trim();
    return (b.neg ? '-' : '') + b.metric.trim() + (f ? '{' + f + '}' : '');
  }
  // Clé d'instance : labels sans __name__, triés (comme l'AlertEngine).
  function labelKey(labels) {
    return JSON.stringify(Object.keys(labels || {}).filter(k => k !== '__name__').sort().map(k => [k, labels[k]]));
  }
  function labelText(labels) {
    const ks = Object.keys(labels || {}).filter(k => k !== '__name__').sort();
    return ks.length ? ks.map(k => k + '="' + labels[k] + '"').join(', ') : '(une seule série)';
  }
  function num(s) {
    const t = String(s == null ? '' : s).trim().replace(',', '.');
    return t === '' ? NaN : Number(t);
  }
  function intOf(s) {
    const t = String(s == null ? '' : s).trim();
    return /^\d{1,9}$/.test(t) ? Number(t) : NaN;
  }
  function originText(o) {
    return o === 'editeur' ? 'éditeur' : o === 'fichier' ? 'fichier' : o === 'restauration' ? 'restauration' : String(o || '');
  }
  function sevText(sev) { return sev === 'critical' ? 'critique' : 'avertissement'; }

  // ── Brouillon ───────────────────────────────────────────────────────────────
  // Les champs numériques restent des chaînes pendant la saisie ; `uid` est stable
  // pendant l'édition (id:<identifiant d'origine> ou new:<n>).
  let newSeq = 0;
  function toDraft(r) {
    const cmp = r.above != null ? 'above' : r.below != null ? 'below' : 'none';
    const p = parseExpr(r.expr);
    return {
      uid: 'id:' + r.id, origId: r.id, id: r.id, description: r.description || '', expr: r.expr,
      raw: !p, b: p || { neg: false, metric: '', filter: '' }, cmp,
      threshold: cmp === 'above' ? String(r.above) : cmp === 'below' ? String(r.below) : '',
      clear: r.clear != null ? String(r.clear) : '',
      for_secs: String(r.for_secs || 0), severity: r.severity, cooldown_secs: String(r.cooldown_secs),
      observation: !!r.observation, brouillon: r.brouillon || null,
    };
  }
  function newRule(existing) {
    let n = 1;
    while (existing.some(r => r.id === 'pq_nouvelle_' + n)) n++;
    newSeq++;
    const b = { neg: false, metric: 'bms_soc', filter: '' };
    return {
      uid: 'new:' + newSeq, origId: null, id: 'pq_nouvelle_' + n, description: 'Nouvelle règle', expr: buildExpr(b),
      raw: false, b, cmp: 'below', threshold: '20', clear: '', for_secs: '0', severity: 'warning', cooldown_secs: '900',
      observation: false, brouillon: null,
    };
  }
  // Règle du brouillon → règle de l'API ; erreurs de saisie dans `errors`.
  function ruleOut(r, errors) {
    const out = {
      id: r.id.trim(), description: r.description, expr: r.expr.trim(), above: null, below: null, clear: null,
      for_secs: 0, severity: r.severity, cooldown_secs: 0,
    };
    const err = (node, msg) => { if (errors) errors.push({ uid: r.uid, node, msg }); };
    if (!ID_RE.test(out.id)) err('alerte', 'identifiant : minuscules, chiffres et _, commence par une lettre');
    if (!out.expr) err('data', 'expression vide');
    if (r.cmp !== 'none') {
      const t = num(r.threshold);
      if (Number.isFinite(t)) out[r.cmp] = t; else err('seuil', 'seuil : nombre attendu');
      if (String(r.clear).trim() !== '') {
        const c = num(r.clear);
        if (Number.isFinite(c)) out.clear = c; else err('seuil', 'seuil de retour : nombre attendu');
      }
    }
    const f = intOf(r.for_secs);
    if (Number.isFinite(f) && f <= MAX_FOR_SECS) out.for_secs = f;
    else err('seuil', 'durée minimale : nombre entier de secondes, 7 jours au plus');
    const cd = intOf(r.cooldown_secs);
    if (Number.isFinite(cd)) out.cooldown_secs = cd; else err('alerte', 'délai entre notifications : nombre entier de secondes');
    // Observation et brouillon de l'IA : gardés tels quels (seule la case les change).
    if (r.observation) out.observation = true;
    if (r.brouillon) out.brouillon = r.brouillon;
    return out;
  }
  function toPayload(d) {
    const errors = [];
    const rules = d.rules.map(r => ruleOut(r, errors));
    const iv = intOf(d.interval_secs);
    const ivOk = Number.isFinite(iv) && iv >= 5 && iv <= 3600;
    if (!ivOk) errors.push({ uid: null, node: null, msg: 'intervalle d\'évaluation : entier entre 5 et 3600 s' });
    // Le routage fait partie du même document : toujours renvoyé, sinon un
    // enregistrement des seules règles remettrait le routage par défaut.
    const routing = RT && d.routing ? RT.out(d.routing, errors) : d.routingRaw;
    return { payload: { interval_secs: ivOk ? iv : 15, notify: !!d.notify, rules, routing }, errors };
  }
  // « règle « id » : message » → rattachée à la règle et au nœud concernés ; erreurs
  // de routage → entrée « routage » et nœud concerné.
  function mapServerErrors(list, rules, routing) {
    return (list || []).map(msg => {
      const rt = RT && routing ? RT.mapError(msg, routing) : null;
      if (rt) return rt;
      const m = /^règle\s*«\s*(.*?)\s*»\s*:\s*([\s\S]*)$/.exec(msg);
      if (!m) return { uid: null, node: null, msg };
      const same = rules.filter(r => r.id.trim() === m[1]);
      const r = /double/.test(m[2]) ? same[same.length - 1] : same[0];
      const node = /^expr/.test(m[2]) ? 'data' : /^(above|below|clear|for_secs)/.test(m[2]) ? 'seuil' : 'alerte';
      return { uid: r ? r.uid : null, node, msg: r ? m[2] : msg };
    });
  }

  function pqState(live) {
    if (!live) return 'neu';
    if (live.error) return 'err';
    if (live.instances.some(i => i.phase === 'firing')) return 'fire';
    if (live.instances.some(i => i.phase === 'pending')) return 'pend';
    return 'ok';
  }
  // Destination des notifications d'une règle (le chemin exact dépend du routage).
  function telegramText(status, notify, origin) {
    if (origin === 'promql' && !notify) return 'notifications coupées (observation)';
    return 'notifications selon le routage';
  }

  // ── Nœuds du graphe ─────────────────────────────────────────────────────────
  function pqNodes(r, rows, state, tg) {
    const p = r.raw ? parseExpr(r.expr) : r.b;
    const unit = unitFor(p && p.metric);
    const u = unit ? ' ' + unit : '';
    const list = rows || [];
    const total = list.length;
    const series = total ? total + (total > 1 ? ' séries' : ' série') : '—';
    const t = num(r.threshold), c = num(r.clear), f = intOf(r.for_secs), cd = intOf(r.cooldown_secs);
    const n = [];
    if (p) {
      n.push({ key: 'data', type: 'MÉTRIQUE', color: TYPE_COLOR.data, title: p.metric || '(à choisir)', l1: p.filter ? 'filtre ' + p.filter : 'toutes les séries', foot: series });
      if (p.neg) n.push({ key: 'op', type: 'OPÉRATION', color: TYPE_COLOR.op, title: '−x', l1: 'changement de signe' });
    } else {
      n.push({ key: 'data', type: 'EXPRESSION PROMQL', color: TYPE_COLOR.data, title: r.expr || '(vide)', foot: series });
    }
    if (r.cmp !== 'none') {
      const sym = r.cmp === 'above' ? '>' : '<';
      const back = r.cmp === 'above' ? '<' : '>';
      const nOver = Number.isFinite(t) ? list.filter(x => (r.cmp === 'above' ? x.v > t : x.v < t)).length : 0;
      n.push({
        key: 'seuil', type: 'SEUIL', color: TYPE_COLOR.seuil,
        title: sym + ' ' + (Number.isFinite(t) ? fmtNum(t) + u : '?'),
        l1: String(r.clear).trim() !== '' ? 'retour ' + back + ' ' + (Number.isFinite(c) ? fmtNum(c) + u : '?') : 'retour dès que la condition cesse',
        l2: Number.isFinite(f) ? fmtFor(f) : '?',
        foot: total ? nOver + ' / ' + total + ' au-delà du seuil' : '—',
      });
    } else {
      n.push({
        key: 'seuil', type: 'CONDITION', color: TYPE_COLOR.seuil, title: 'série présente', l1: 'condition dans l\'expression',
        l2: Number.isFinite(f) ? fmtFor(f) : '?', foot: total ? total + ' présente(s)' : '—',
      });
    }
    n.push({
      key: 'alerte', type: 'ALERTE', color: r.severity === 'critical' ? 'var(--red)' : 'var(--yellow)', title: r.id || '(sans identifiant)',
      l1: sevText(r.severity), l2: 'délai ' + (Number.isFinite(cd) ? fmtSecs(cd) : '?') + ' entre notifications', foot: STATE[state][0],
    });
    n.push({ key: 'sortie', type: 'SORTIES', color: TYPE_COLOR.sortie, title: 'Journal + alerts_firing', l1: tg, l2: 'origine promql' });
    return n;
  }
  function bmsNodes(r, rows, tg) {
    const c = r.condition;
    const u = c.unit ? ' ' + c.unit : '';
    const list = rows || [];
    const total = list.length;
    const nOver = list.filter(x => (c.cmp === 'above' ? x.v > c.threshold : x.v < c.threshold)).length;
    const sym = c.cmp === 'above' ? '>' : '<';
    const back = c.cmp === 'above' ? '<' : '>';
    return [
      { key: 'data', type: 'DONNÉES', color: TYPE_COLOR.data, title: c.source, l1: 'lue par le programme Rust', foot: total ? total + (total > 1 ? ' séries' : ' série') : '—' },
      { key: 'seuil', type: 'CONDITION (RUST)', color: TYPE_COLOR.seuil, title: sym + ' ' + fmtNum(c.threshold) + u, l1: 'retour ' + back + ' ' + fmtNum(c.clear) + u, l2: fmtFor(r.for_secs), foot: total ? nOver + ' / ' + total + ' au-delà du seuil' : '—' },
      { key: 'alerte', type: 'ALERTE', color: r.severity === 'critical' ? 'var(--red)' : 'var(--yellow)', title: r.id, l1: sevText(r.severity), l2: 'délai ' + fmtSecs(r.cooldown_secs) + ' entre notifications', foot: r.firing.length ? 'Déclenchée' : 'Inactive' },
      { key: 'sortie', type: 'SORTIES', color: TYPE_COLOR.sortie, title: 'Journal + alerts_firing', l1: tg, l2: 'origine bms' },
    ];
  }

  function AlNode(props) {
    const d = props.data;
    const cls = (d.sel ? ' sel' : '') + (d.err ? ' err' : '') + (d.stop ? ' stop' : d.hl ? ' hl' : '') + (d.dim ? ' dim' : '');
    return h('div', { className: 'al-node' + cls },
      h(Handle, { type: 'target', position: Position.Left, isConnectable: false }),
      h('div', { className: 'al-ntype' }, h('span', { className: 'al-dot', style: { background: d.color } }), d.type),
      h('div', { className: 'al-ntitle' }, d.title),
      d.l1 ? h('div', { className: 'al-nline' }, d.l1) : null,
      d.l2 ? h('div', { className: 'al-nline' }, d.l2) : null,
      d.foot ? h('div', { className: 'al-nfoot' }, d.foot) : null,
      h(Handle, { type: 'source', position: Position.Right, isConnectable: false }));
  }
  const NODE_TYPES = { al: AlNode };

  // Nœuds en ligne par défaut ; `pos` (position), `edges` ([source, cible]) et `hl`
  // (nœuds surlignés : chemin d'un essai de routage) pour les autres graphes.
  function FlowView(props) {
    const box = useRef(null);
    const inst = useRef(null);
    // Recadrage quand le cadre change de taille (fenêtre redimensionnée, rotation).
    useEffect(() => {
      if (!box.current || !window.ResizeObserver) return undefined;
      let last = 0;
      const ro = new ResizeObserver(entries => {
        const w = Math.round(entries[0].contentRect.width);
        if (w && w !== last) { last = w; if (inst.current) inst.current.fitView({ padding: 0.12 }); }
      });
      ro.observe(box.current);
      return () => ro.disconnect();
    }, []);
    // Dimensions mesurées par ReactFlow, renvoyées avec les nœuds. Les nœuds sont
    // reconstruits à chaque rendu ; sans width/height, ReactFlow 11 les repasse en
    // « non mesurés », donc invisibles (visibility: hidden), et la nouvelle mesure ne
    // revient pas toujours : graphe vide. Clé : graphe + nœud.
    const dims = useRef(new Map());
    const [, setDimsRev] = useState(0);
    const onNodesChange = useCallback(changes => {
      let changed = false;
      for (const c of changes) {
        if (c.type !== 'dimensions' || !c.dimensions) continue;
        const k = (props.flowKey || '') + '|' + c.id;
        const d = dims.current.get(k);
        if (!d || d.width !== c.dimensions.width || d.height !== c.dimensions.height) {
          dims.current.set(k, { width: c.dimensions.width, height: c.dimensions.height });
          changed = true;
        }
      }
      if (changed) setDimsRev(x => x + 1);
    }, [props.flowKey]);
    const hl = props.hl && props.hl.size ? props.hl : null;
    const nodes = props.nodes.map((n, i) => {
      const d = dims.current.get((props.flowKey || '') + '|' + n.key);
      return {
        id: n.key, type: 'al', position: n.pos || { x: i * 230, y: 0 }, draggable: false, connectable: false,
        width: d ? d.width : undefined, height: d ? d.height : undefined,
        data: Object.assign({}, n, { sel: n.key === props.sel, err: props.errNodes.has(n.key), hl: !!(hl && hl.has(n.key)), dim: !!(hl && !hl.has(n.key)) }),
      };
    });
    const pairs = props.edges || props.nodes.slice(1).map((n, i) => [props.nodes[i].key, n.key]);
    const edges = pairs.map(e => {
      const on = !!(hl && hl.has(e[0]) && hl.has(e[1]));
      const color = on ? 'var(--green)' : 'var(--muted)';
      return {
        id: e[0] + '-' + e[1], source: e[0], target: e[1], type: 'smoothstep',
        animated: props.firing || on, style: { stroke: color, strokeWidth: on ? 3 : 2 },
        markerEnd: { type: MarkerType.ArrowClosed, width: 18, height: 18, color },
      };
    });
    return h('div', { className: 'al-canvas', ref: box, style: props.height ? { height: props.height + 'px' } : undefined },
      h(ReactFlow, {
        key: props.flowKey, nodes, edges, nodeTypes: NODE_TYPES, fitView: true, fitViewOptions: { padding: 0.12 },
        onInit: i => { inst.current = i; }, onNodesChange,
        nodesDraggable: false, nodesConnectable: false, elementsSelectable: true, zoomOnScroll: false,
        zoomOnDoubleClick: false, preventScrolling: false, minZoom: 0.3, maxZoom: 1.5,
        onNodeClick: (e, n) => props.onSel(n.id),
      },
      h(Background, { gap: 16, size: 1 }),
      h(Controls, { showInteractive: false })));
  }

  // ── Champs de formulaire ────────────────────────────────────────────────────
  function field(id, label, control, hint) {
    return h('div', { className: 'al-field' },
      h('label', { htmlFor: id }, label), control,
      hint ? h('div', { className: 'al-fhint' }, hint) : null);
  }
  function input(id, value, onChange, opts) {
    const o = opts || {};
    return h('input', {
      id, type: 'text', className: 'al-input' + (o.mono ? ' mono' : ''), value, placeholder: o.placeholder || '',
      list: o.list, inputMode: o.inputMode, spellCheck: false, autoComplete: 'off',
      'aria-invalid': o.invalid ? 'true' : undefined, onChange: e => onChange(e.target.value),
    });
  }
  function select(id, value, onChange, options) {
    return h('select', { id, className: 'al-input', value, onChange: e => onChange(e.target.value) },
      options.map(o => h('option', { key: o[0], value: o[0] }, o[1])));
  }
  function checkbox(id, checked, onChange, label) {
    return h('label', { className: 'al-check', htmlFor: id },
      h('input', { id, type: 'checkbox', checked, onChange: e => onChange(e.target.checked) }), ' ', label);
  }
  function dl(pairs) {
    return h('dl', { className: 'al-dl' }, pairs.map((p, i) => [
      h('dt', { key: 'k' + i }, p[0]), h('dd', { key: 'v' + i }, p[1]),
    ]));
  }
  function mono(text) { return h('span', { className: 'al-mono' }, text); }

  // Brouillon rédigé par l'IA : demande et explication, gardées avec la règle.
  function brouillonIa(r) {
    if (!r.brouillon) return null;
    const b = r.brouillon;
    return h('div', { className: 'al-summary' },
      h('strong', null, 'Brouillon rédigé par l\'IA' + (b.cree_ms ? ' le ' + fmtMs(b.cree_ms) : '')),
      h('div', null, 'Demande : ', b.demande),
      b.explication ? h('div', null, 'Explication : ', b.explication) : null,
      h('div', { className: 'al-fhint' }, r.observation
        ? 'En observation : journal seulement, jamais de notification. Pour l\'activer : simuler, relire, décocher « Observation » puis enregistrer.'
        : 'Activé par l\'utilisateur.'));
  }

  // Simulation de la règle sur les derniers jours (machine d'état du moteur, rien n'est envoyé).
  function SimulationRegle(props) {
    const [res, setRes] = useState(null);
    const [busy, setBusy] = useState(false);
    const [jours, setJours] = useState('7');
    const lancer = async () => {
      setBusy(true);
      const errors = [];
      const rule = ruleOut(props.rule, errors);
      if (errors.length) { setRes({ ok: false, errors: errors.map(e => e.msg) }); setBusy(false); return; }
      const r = await postJson('/api/v1/alerts/rules/simulate', { rule, jours: Number(jours) || 7 });
      setRes(r.ok ? r.d : { ok: false, errors: r.d.errors || ['HTTP ' + r.status] });
      setBusy(false);
    };
    let corps = null;
    if (res && !res.ok) corps = h('div', { className: 'al-valid bad' }, (res.errors || []).join(' ; '));
    else if (res) {
      const n = res.notifications;
      corps = h('div', null,
        dl([
          ['Période', res.periode.texte + ' (pas ' + fmtSecs(res.pas_s) + ')'],
          ['Séries', String(res.series)],
          ['Déclenchements', res.declenchements + ' (' + n.moyenne_par_jour + ' par jour, ' + n.max_par_jour + ' au plus un même jour)'],
          ['Notifications', n.dues + ' dues, ' + n.retenues_par_cooldown + ' retenues par le délai ; ' + n.parties_avec_le_mode_actuel + ' parties avec les réglages actuels'],
          ['Temps en alerte', res.episodes.duree_totale_h + ' h sur ' + res.episodes.total + ' épisode(s)'],
          ['En cours à la fin', res.en_cours_a_la_fin.length ? String(res.en_cours_a_la_fin.length) : 'aucune'],
        ]),
        res.episodes.liste.length ? h('ul', { className: 'al-small' }, res.episodes.liste.slice(0, 8).map((e, i) =>
          h('li', { key: i }, e.debut + ' → ' + (e.fin || 'en cours') + ' · ' + e.duree_min + ' min · ' + fmtNum(e.valeur_au_declenchement)
            + (Object.keys(e.instance).length ? ' · ' + Object.entries(e.instance).map(x => x[0] + '=' + x[1]).join(', ') : '')))) : null,
        res.avertissements.map((a, i) => h('div', { key: 'a' + i, className: 'al-fhint' }, a)));
    }
    return h('div', { className: 'al-field' },
      h('label', { htmlFor: 'al-sim-j' }, 'Simulation sur les derniers jours'),
      h('div', { className: 'al-inline' },
        h('input', { id: 'al-sim-j', className: 'al-input small', inputMode: 'numeric', value: jours, onChange: e => setJours(e.target.value) }), ' jours ',
        h('button', { type: 'button', className: 'al-btn', disabled: busy, onClick: lancer }, busy ? 'Simulation…' : 'Simuler')),
      h('div', { className: 'al-fhint' }, 'Rejoue la règle sur l\'historique avec la machine d\'état du moteur (durée minimale, seuil de retour, délai) ; rien n\'est envoyé.'),
      corps);
  }

  // Propriétés modifiables d'une règle PromQL, pour le nœud choisi.
  function editForm(r, nodeKey, upd, ctx) {
    const errs = ctx.errs;
    const bad = n => errs.some(e => e.node === n);
    const p = parseExpr(r.expr);
    switch (nodeKey) {
      case 'data':
      case 'op': {
        const raw = r.raw;
        const setB = change => { const b = Object.assign({}, r.b, change); upd({ b, expr: buildExpr(b) }); };
        const seg = h('div', { className: 'al-seg', role: 'group', 'aria-label': 'Saisie de l\'expression' },
          h('button', { type: 'button', 'aria-pressed': !raw, disabled: raw && !p, title: raw && !p ? 'Expression trop complexe pour le constructeur' : '', onClick: () => upd({ raw: false, b: p || r.b, expr: p ? r.expr : buildExpr(r.b) }) }, 'Constructeur'),
          h('button', { type: 'button', 'aria-pressed': raw, onClick: () => upd({ raw: true }) }, 'Expression libre'));
        if (raw) {
          return h('div', null, seg,
            field('al-f-expr', 'Expression PromQL',
              h('textarea', { id: 'al-f-expr', className: 'al-input mono', rows: 3, value: r.expr, spellCheck: false, 'aria-invalid': bad('data') ? 'true' : undefined, onChange: e => upd({ expr: e.target.value }) }),
              'Vecteur instantané ; chaque série renvoyée est une instance d\'alerte.'));
        }
        const metricsHint = ctx.metrics && ctx.metrics.list
          ? ctx.metrics.list.length + ' métriques connues (liste de suggestions).'
          : 'Liste des métriques indisponible' + (ctx.metrics && ctx.metrics.error ? ' (' + ctx.metrics.error + ')' : '') + ' : saisie libre.';
        return h('div', null, seg,
          field('al-f-metric', 'Métrique', input('al-f-metric', r.b.metric, v => setB({ metric: v }), { mono: true, list: 'al-metric-list', invalid: bad('data'), placeholder: 'bms_soc' }), metricsHint),
          field('al-f-filter', 'Filtre de séries (optionnel)', input('al-f-filter', r.b.filter, v => setB({ filter: v }), { mono: true, placeholder: 'bms_id="0x01"' }), 'Labels PromQL, sans accolades (ex. bms_id="0x01"). Vide = toutes les séries de la métrique.'),
          checkbox('al-f-neg', r.b.neg, v => setB({ neg: v }), 'Changer le signe (−x)'),
          h('div', { className: 'al-fhint', style: { marginTop: '0.6rem' } }, 'Expression : ', mono(r.expr || '(vide)')));
      }
      case 'seuil': {
        const unit = unitFor(p && p.metric);
        const u = unit ? ' (' + unit + ')' : '';
        const t = num(r.threshold), c = num(r.clear), f = intOf(r.for_secs);
        let summary = '';
        if (r.cmp !== 'none' && Number.isFinite(t)) {
          const sym = r.cmp === 'above' ? '>' : '<';
          const back = r.cmp === 'above' ? '<' : '>';
          summary = 'Déclenche quand la valeur ' + sym + ' ' + fmtNum(t) + (unit ? ' ' + unit : '')
            + (Number.isFinite(f) && f > 0 ? ' pendant ' + fmtSecs(f) : '')
            + ' ; retour quand elle ' + (String(r.clear).trim() !== '' && Number.isFinite(c) ? back + ' ' + fmtNum(c) + (unit ? ' ' + unit : '') : 'ne dépasse plus le seuil') + '.';
        }
        return h('div', null,
          field('al-f-cmp', 'Condition', select('al-f-cmp', r.cmp, v => upd(v === 'none' ? { cmp: v, clear: '' } : { cmp: v }), [
            ['above', 'au-dessus du seuil (>)'], ['below', 'en dessous du seuil (<)'], ['none', 'toute série renvoyée (condition dans l\'expression)'],
          ])),
          r.cmp !== 'none' ? field('al-f-thr', 'Seuil' + u, input('al-f-thr', r.threshold, v => upd({ threshold: v }), { inputMode: 'decimal', invalid: bad('seuil') && !Number.isFinite(t) })) : null,
          r.cmp !== 'none' ? field('al-f-clear', 'Seuil de retour' + u + ' (optionnel)', input('al-f-clear', r.clear, v => upd({ clear: v }), { inputMode: 'decimal', placeholder: 'vide = dès que la condition cesse', invalid: bad('seuil') && String(r.clear).trim() !== '' }),
            r.cmp === 'above' ? 'Doit être ≤ au seuil ; évite les alertes qui clignotent autour du seuil.' : 'Doit être ≥ au seuil ; évite les alertes qui clignotent autour du seuil.') : null,
          field('al-f-for', 'Durée minimale (s)', input('al-f-for', r.for_secs, v => upd({ for_secs: v }), { inputMode: 'numeric', invalid: !Number.isFinite(f) }), '0 = immédiat. La condition doit tenir aussi longtemps avant le déclenchement.'),
          summary ? h('div', { className: 'al-summary' }, summary) : null);
      }
      case 'alerte':
        return h('div', null,
          field('al-f-id', 'Identifiant', input('al-f-id', r.id, v => upd({ id: v }), { mono: true, invalid: bad('alerte') && !ID_RE.test(r.id.trim()) }), 'Minuscules, chiffres et _. Changer l\'identifiant repart d\'un état neuf pour cette règle.'),
          field('al-f-desc', 'Description', input('al-f-desc', r.description, v => upd({ description: v })), 'Texte du journal et des notifications.'),
          field('al-f-sev', 'Gravité', select('al-f-sev', r.severity, v => upd({ severity: v }), [['warning', 'avertissement'], ['critical', 'critique']])),
          field('al-f-cd', 'Délai entre notifications (s)', input('al-f-cd', r.cooldown_secs, v => upd({ cooldown_secs: v }), { inputMode: 'numeric', invalid: !Number.isFinite(intOf(r.cooldown_secs)) }), 'Par instance : pas de nouvelle notification de déclenchement avant ce délai.'),
          checkbox('al-f-obs', !!r.observation, v => upd({ observation: v }), 'Observation : journal seulement, jamais de notification'),
          brouillonIa(r),
          h(SimulationRegle, { key: 'sim-' + r.uid, rule: r }));
      default:
        return dl([
          ['Journal', 'chaque déclenchement et chaque retour (origine promql)'],
          ['Série', mono('alerts_firing')],
          ['Notifications', ctx.tg + ' — case « Notifications des règles PromQL » de la barre d\'édition ; chemin : entrée « routage » de la liste'],
        ]);
    }
  }

  // Propriétés en lecture seule (règle PromQL ou native).
  function readProps(cur, nodeKey, tg) {
    if (cur.kind === 'bms') {
      const r = cur.r, c = r.condition;
      switch (nodeKey) {
        case 'data':
          return dl([['Donnée lue', c.source], ['Évaluation', 'programme Rust, à chaque lecture des BMS'], ['Valeurs affichées', h('span', null, mono(c.expr), ' (même donnée, lue en PromQL)')]]);
        case 'seuil':
          return dl([['Condition', c.cmp === 'above' ? 'au-dessus du seuil' : 'en dessous du seuil'], ['Seuil', withUnit(c.threshold, c.unit)], ['Seuil de retour', withUnit(c.clear, c.unit)], ['Durée minimale', fmtFor(r.for_secs)]]);
        case 'alerte':
          return dl([['Identifiant', mono(r.id)], ['Description', r.description], ['Gravité', sevText(r.severity)], ['Délai entre notifications', fmtSecs(r.cooldown_secs) + ' (par BMS)'], ['Modifier', 'config.toml, section [alerts] ; non modifiable ici']]);
        default:
          return dl([['Journal', 'chaque déclenchement et chaque retour (origine bms)'], ['Série', mono('alerts_firing')], ['Notifications', tg + ' (entrée « routage » de la liste)']]);
      }
    }
    const r = cur.r;
    const p = parseExpr(r.expr);
    const unit = unitFor(p && p.metric);
    switch (nodeKey) {
      case 'data':
        return dl([['Expression', mono(r.expr)]].concat(p ? [['Métrique', mono(p.metric)], ['Filtre', p.filter ? mono(p.filter) : 'aucun (toutes les séries)']] : []));
      case 'op':
        return dl([['Opération', 'changement de signe (−x)'], ['Usage', 'le SmartShunt compte la décharge en négatif (convention Victron) ; la règle la veut en positif']]);
      case 'seuil':
        return r.cmp !== 'none'
          ? dl([['Condition', r.cmp === 'above' ? 'au-dessus du seuil' : 'en dessous du seuil'], ['Seuil', withUnit(num(r.threshold), unit)], ['Seuil de retour', r.clear !== '' ? withUnit(num(r.clear), unit) : 'aucun (retour dès que la condition cesse)'], ['Durée minimale', fmtFor(intOf(r.for_secs))]])
          : dl([['Condition', 'toute série renvoyée par l\'expression'], ['Durée minimale', fmtFor(intOf(r.for_secs))]]);
      case 'alerte':
        return h('div', null,
          dl([['Identifiant', mono(r.id)], ['Description', r.description], ['Gravité', sevText(r.severity)], ['Délai entre notifications', fmtSecs(intOf(r.cooldown_secs)) + ' (par instance)'],
            ['Notifications', r.observation ? 'aucune : règle en observation' : 'selon le routage']]),
          brouillonIa(r),
          h(SimulationRegle, { key: 'sim-' + r.uid, rule: r }));
      default:
        return dl([['Journal', 'chaque déclenchement et chaque retour (origine promql)'], ['Série', mono('alerts_firing')], ['Notifications', tg + ' (entrée « routage » de la liste)']]);
    }
  }

  // ── En-tête de page (hors React) ────────────────────────────────────────────
  function setHeader(s) {
    const nf = s.native.reduce((n, x) => n + x.firing.length, 0);
    const pf = s.promql.reduce((n, x) => n + x.instances.filter(i => i.phase === 'firing').length, 0);
    const badge = document.getElementById('alert-status-badge');
    if (badge) {
      const n = nf + pf;
      badge.className = 'al-chip ' + (n ? 'chip-fire' : 'chip-ok');
      badge.textContent = n ? n + ' alerte(s) déclenchée(s)' + (pf && !s.notify ? ', dont ' + pf + ' PromQL en observation' : '') : 'Aucune alerte déclenchée';
    }
    const mode = document.getElementById('al-mode');
    if (mode) {
      if (!s.enabled) { mode.className = 'al-chip chip-bms'; mode.textContent = 'Règles PromQL désactivées'; }
      else if (s.notify) { mode.className = 'al-chip chip-ok'; mode.textContent = 'Notifications PromQL actives'; }
      else { mode.className = 'al-chip chip-warn'; mode.textContent = 'Observation : notify = false'; }
    }
    const ev = document.getElementById('al-eval');
    if (ev) {
      ev.textContent = s.enabled
        ? 'Évaluation toutes les ' + s.interval_secs + ' s · dernière ' + fmtMs(s.last_eval_ms) + (s.last_eval_duration_ms != null ? ' (' + s.last_eval_duration_ms + ' ms)' : '')
        : 'Fichier ' + (s.rules_file || '—');
    }
    const ts = document.getElementById('alert-ts');
    if (ts) ts.textContent = new Date().toLocaleTimeString('fr-FR');
  }

  async function postJson(url, body) {
    const resp = await fetch(url, {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const d = await resp.json().catch(() => ({ ok: false, errors: ['réponse illisible (HTTP ' + resp.status + ')'] }));
    return { ok: resp.ok && d.ok !== false, status: resp.status, d };
  }

  // Vue « Routage » (alerts_routing.js, inclus avant ce fichier).
  const RT = window.AlRoutingFactory
    ? window.AlRoutingFactory({ h, React, FlowView, field, input, select, checkbox, dl, mono, fmtMs, fmtSecs, fmtNum, intOf, postJson, sevText })
    : null;

  // ── Pré-listes (mode édition) ───────────────────────────────────────────────
  // Besoins proposés d'après les métriques présentes et les règles en place
  // (GET /api/v1/alerts/besoins), et reprise d'une règle en place. Une règle ajoutée
  // ainsi part en observation ; rien n'est appliqué avant « Enregistrer et appliquer ».
  const ETAT_BESOIN = {
    possible: ['possible', 'chip-ok'], a_preciser: ['à préciser', 'chip-warn'],
    en_observation: ['en observation', 'chip-pq'], bloque: ['bloqué', 'chip-bms'],
  };
  function PreListes(props) {
    const [besoins, setBesoins] = useState(null);
    const [err, setErr] = useState(null);
    useEffect(() => {
      let fini = false;
      fetch('/api/v1/alerts/besoins', { cache: 'no-store' })
        .then(r => (r.ok ? r.json() : r.text().then(t => { throw new Error(t || ('HTTP ' + r.status)); })))
        .then(b => { if (!fini) setBesoins(b); })
        .catch(e => { if (!fini) setErr(String(e.message || e)); });
      return () => { fini = true; };
    }, []);
    const familles = [];
    for (const b of besoins || []) {
      let g = familles.find(x => x[0] === b.famille);
      if (!g) familles.push(g = [b.famille, []]);
      g[1].push(b);
    }
    const creable = b => b.etat === 'possible' || b.etat === 'a_preciser';
    const pq = props.rules.filter(r => r.origId != null);
    return h('div', { className: 'al-prelistes' },
      h('div', { className: 'al-group' }, 'Besoin proposé'),
      err ? h('div', { className: 'al-hint' }, 'Besoins illisibles : ' + err)
        : !besoins ? h('div', { className: 'al-hint' }, 'Calcul des besoins…')
        : !besoins.length ? h('div', { className: 'al-hint' }, 'Aucun besoin : tout est couvert.')
        : familles.map(([f, bs]) => h('div', { key: f, className: 'al-prel-famille' },
            h('div', { className: 'al-small' }, f),
            bs.map(b => h('button', {
              type: 'button', key: b.id, className: 'al-row al-prel', disabled: !creable(b),
              title: b.raison + (b.detail ? ' — ' + b.detail : '') + (b.couvert_par.length ? ' — en place : ' + b.couvert_par.map(c => c.id).join(', ') : ''),
              onClick: () => props.onBesoin(b),
            },
              h('span', { className: 'al-prel-titre' }, b.titre),
              h('span', { className: 'al-chip ' + (ETAT_BESOIN[b.etat] || ETAT_BESOIN.bloque)[1] }, (ETAT_BESOIN[b.etat] || [b.etat])[0]))))),
      h('div', { className: 'al-group' }, 'Reprendre une règle en place'),
      h('select', {
        className: 'al-input', value: '', 'aria-label': 'Règle à reprendre',
        onChange: e => { const r = pq.find(x => x.uid === e.target.value); if (r) props.onReprendre(r); },
      },
        h('option', { value: '' }, 'Choisir une règle PromQL…'),
        pq.map(r => h('option', { key: r.uid, value: r.uid }, r.id + (r.description ? ' — ' + r.description : '')))));
  }

  // ── Composant principal ─────────────────────────────────────────────────────
  function Editor() {
    const [status, setStatus] = useState(null);
    const [statusErr, setStatusErr] = useState(null);
    const [tick, setTick] = useState(0);
    const [edit, setEdit] = useState(false);
    const [draft, setDraft] = useState(null);
    const [baseVersion, setBaseVersion] = useState(null);
    const [sel, setSel] = useState(null);
    const [node, setNode] = useState('seuil');
    const [query, setQuery] = useState('');
    const [val, setVal] = useState({ busy: false, ok: true, errors: [], toml: '' });
    const [rows, setRows] = useState({ expr: null, rows: null, error: null });
    const [metrics, setMetrics] = useState(null);
    const [versions, setVersions] = useState(null);
    const [activeText, setActiveText] = useState(null);
    const [viewed, setViewed] = useState(null);
    const [side, setSide] = useState('toml');
    const [note, setNote] = useState('');
    const [busy, setBusy] = useState(false);
    const [msg, setMsg] = useState(null);
    const [shown, setShown] = useState(0);
    const [rstatus, setRstatus] = useState(null);
    const [rstatusErr, setRstatusErr] = useState(null);
    const [pre, setPre] = useState(false);
    const rowSeq = useRef(0);

    // État du routage : alertes déclenchées et leur chemin, silences actifs, décisions.
    const refreshRouting = useCallback(async () => {
      try {
        const resp = await fetch('/api/v1/alerts/routing', { cache: 'no-store' });
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        setRstatus(await resp.json());
        setRstatusErr(null);
      } catch (e) {
        setRstatusErr(String(e.message || e));
      }
    }, []);

    const refresh = useCallback(async () => {
      try {
        const resp = await fetch('/api/v1/alerts/rules', { cache: 'no-store' });
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        const s = await resp.json();
        setStatus(s);
        setStatusErr(null);
        setHeader(s);
        return s;
      } catch (e) {
        setStatusErr(String(e.message || e));
        return null;
      }
    }, []);

    // Rafraîchissement au rythme de l'évaluation (5 s minimum).
    useEffect(() => {
      let alive = true;
      let timer = null;
      const loop = async () => {
        const [s] = await Promise.all([refresh(), refreshRouting()]);
        if (!alive) return;
        setTick(t => t + 1);
        timer = setTimeout(loop, Math.max(5, (s && s.interval_secs) || 15) * 1000);
      };
      loop();
      return () => { alive = false; clearTimeout(timer); };
    }, [refresh, refreshRouting]);

    // Onglet de nouveau visible : le graphe est remonté pour recalculer son cadrage.
    useEffect(() => {
      const onTab = e => { if (e.detail === 'graphe') setShown(n => n + 1); };
      document.addEventListener('al-tab', onTab);
      return () => document.removeEventListener('al-tab', onTab);
    }, []);

    const activeId = status && status.version ? status.version.id : null;
    const pqRules = useMemo(() => (edit && draft ? draft.rules : status ? status.promql.map(toDraft) : []), [edit, draft, status]);
    const natives = status ? status.native : [];
    const liveById = useMemo(() => {
      const m = new Map();
      if (status) for (const x of status.promql) m.set(x.id, x);
      return m;
    }, [status]);
    // Routage affiché : brouillon en édition, sinon section [routing] en vigueur.
    const rview = useMemo(() => (RT && status ? RT.toDraft(status.routing) : null), [status]);
    // Règles proposées par l'essai de routage et le formulaire de silence.
    const ruleChoices = useMemo(() => pqRules.filter(r => r.id.trim())
      .map(r => ({ id: r.id.trim(), severity: r.severity, origin: 'promql' }))
      .concat(natives.map(n => ({ id: n.id, severity: n.severity, origin: 'bms' }))), [pqRules, natives]);

    // Validation : saisie côté navigateur, puis serveur (même code que l'enregistrement).
    const client = useMemo(() => (edit && draft ? toPayload(draft) : null), [edit, draft]);
    useEffect(() => {
      if (!client) { setVal({ busy: false, ok: true, errors: [], toml: '' }); return undefined; }
      if (client.errors.length) { setVal({ busy: false, ok: false, errors: client.errors, toml: '' }); return undefined; }
      let alive = true;
      const rulesNow = draft.rules;
      const routingNow = draft.routing;
      setVal(v => Object.assign({}, v, { busy: true }));
      const t = setTimeout(async () => {
        try {
          const res = await postJson('/api/v1/alerts/rules/validate', client.payload);
          if (!alive) return;
          if (res.status !== 200) throw new Error((res.d.errors || []).join(' ; ') || 'HTTP ' + res.status);
          setVal({ busy: false, ok: !!res.d.ok, errors: mapServerErrors(res.d.errors, rulesNow, routingNow), toml: res.d.toml || '' });
        } catch (e) {
          if (alive) setVal({ busy: false, ok: false, errors: [{ uid: null, node: null, msg: 'validation impossible : ' + (e.message || e) }], toml: '' });
        }
      }, 400);
      return () => { alive = false; clearTimeout(t); };
    }, [client]); // eslint-disable-line react-hooks/exhaustive-deps

    // Différences entre le brouillon et les règles en vigueur.
    const changes = useMemo(() => {
      if (!edit || !draft || !status) return null;
      const base = new Map(status.promql.map(x => [x.id, JSON.stringify(ruleOut(toDraft(x)))]));
      const badge = new Map();
      const kept = new Set();
      let added = 0, modified = 0;
      for (const r of draft.rules) {
        if (r.origId == null || !base.has(r.origId)) { added++; badge.set(r.uid, 'neu'); continue; }
        kept.add(r.origId);
        if (JSON.stringify(ruleOut(r)) !== base.get(r.origId)) { modified++; badge.set(r.uid, 'mod'); }
      }
      const removed = status.promql.filter(x => !kept.has(x.id)).map(x => x.id);
      const globals = intOf(draft.interval_secs) !== status.interval_secs || !!draft.notify !== !!status.notify;
      const routing = !!(RT && draft.routing) && JSON.stringify(RT.out(draft.routing)) !== RT.canon(status.routing);
      return { added, modified, removed, globals, routing, badge, dirty: added + modified + removed.length > 0 || globals || routing };
    }, [edit, draft, status]);

    useEffect(() => {
      if (!changes || !changes.dirty) return undefined;
      const f = e => { e.preventDefault(); e.returnValue = ''; };
      window.addEventListener('beforeunload', f);
      return () => window.removeEventListener('beforeunload', f);
    }, [changes]);

    const errByUid = useMemo(() => {
      const m = new Map();
      for (const e of val.errors) {
        if (!e.uid) continue;
        if (!m.has(e.uid)) m.set(e.uid, []);
        m.get(e.uid).push(e);
      }
      return m;
    }, [val]);
    const globalErrors = val.errors.filter(e => !e.uid);

    const items = useMemo(() => {
      const list = pqRules.map(r => {
        const st = pqState(r.origId != null ? liveById.get(r.origId) : null);
        let badge = null;
        if (errByUid.has(r.uid)) badge = ['erreur', 'chip-err'];
        else if (changes && changes.badge.get(r.uid) === 'neu') badge = ['nouvelle', 'chip-pq'];
        else if (changes && changes.badge.get(r.uid) === 'mod') badge = ['modifiée', 'chip-pend'];
        const extra = r.brouillon && r.observation ? ['brouillon IA', 'chip-pend'] : r.observation ? ['observation', 'chip-pend'] : r.brouillon ? ['IA', 'chip-pq'] : null;
        return { key: 'pq/' + r.uid, group: 'pq', id: r.id, desc: r.description, severity: r.severity, state: st, badge, extra };
      });
      for (const n of natives) {
        list.push({ key: 'bms/' + n.id, group: 'bms', id: n.id, desc: n.description, severity: n.severity, state: n.firing.length ? 'fire' : 'ok', badge: null });
      }
      if (RT) {
        const nSil = rstatus ? rstatus.silences_active : 0;
        const held = rstatus ? rstatus.firing.filter(f => f.held).length : 0;
        let badge = null;
        if (errByUid.has('routing')) badge = ['erreur', 'chip-err'];
        else if (changes && changes.routing) badge = ['modifié', 'chip-pend'];
        list.unshift({
          key: 'routing', group: 'rt', id: 'routage', desc: 'Routage des notifications : silences, inhibitions, routes, récepteurs',
          severity: null, state: nSil || held ? 'pend' : 'ok', badge, extra: nSil ? [nSil + ' silence(s)', 'chip-warn'] : null,
        });
      }
      return list;
    }, [pqRules, natives, liveById, errByUid, changes, rstatus]);

    // Entrée de la liste désignée par l'adresse (#routage, #promql:id, #bms:id), ou null.
    const keyOfHash = () => {
      const hs = decodeURIComponent(location.hash.slice(1));
      let want = null;
      if (hs === 'routage') {
        want = 'routing';
      } else if (hs.startsWith('promql:')) {
        const r = pqRules.find(x => x.id === hs.slice(7));
        if (r) want = 'pq/' + r.uid;
      } else if (hs.startsWith('bms:')) {
        want = 'bms/' + hs.slice(4);
      }
      return items.some(x => x.key === want) ? want : null;
    };

    // Sélection : lien, sinon première alerte déclenchée, sinon première règle.
    useEffect(() => {
      if (!status || items.some(x => x.key === sel)) return;
      // L'entrée « routage » n'existe qu'une fois l'état du routage reçu : l'attendre,
      // sinon la sélection retombe sur une règle si les règles arrivent avant.
      if (location.hash === '#routage' && RT && !rstatus && !rstatusErr) return;
      const want = keyOfHash();
      const firing = items.find(x => x.state === 'fire');
      const first = items.find(x => x.group !== 'rt');
      setSel(want || (firing && firing.key) || (first && first.key) || null);
    }, [status, items, sel, pqRules, rstatus, rstatusErr]);

    // Adresse changée sans rechargement (lien interne, précédent/suivant, saisie) :
    // la sélection suit. replaceState (synchronisation ci-dessous) ne déclenche pas
    // hashchange, donc pas de boucle.
    useEffect(() => {
      const onHash = () => {
        const want = keyOfHash();
        if (want) setSel(want);
      };
      window.addEventListener('hashchange', onHash);
      return () => window.removeEventListener('hashchange', onHash);
    }, [items, pqRules]);

    const cur = useMemo(() => {
      if (!sel) return null;
      if (sel === 'routing') return RT ? { kind: 'routing' } : null;
      if (sel.startsWith('pq/')) {
        const r = pqRules.find(x => 'pq/' + x.uid === sel);
        return r ? { kind: 'pq', r, live: r.origId != null ? liveById.get(r.origId) : null } : null;
      }
      const n = natives.find(x => 'bms/' + x.id === sel);
      return n ? { kind: 'bms', r: n } : null;
    }, [sel, pqRules, natives, liveById]);

    let hashKey = null;
    if (cur && cur.kind === 'routing') hashKey = 'routage';
    else if (cur && cur.kind === 'pq') hashKey = cur.r.origId != null ? 'promql:' + cur.r.origId : '';
    else if (cur) hashKey = 'bms:' + cur.r.id;
    useEffect(() => {
      const pg = document.getElementById('panel-graphe');
      if (hashKey == null || (pg && pg.hidden)) return;
      history.replaceState(null, '', hashKey ? '#' + hashKey : location.pathname + location.search);
    }, [hashKey, shown]);

    // Valeurs en direct de l'expression sélectionnée (celle du brouillon en édition).
    let qExpr = null;
    if (cur && cur.kind === 'pq') qExpr = cur.r.expr.trim();
    else if (cur && cur.kind === 'bms') qExpr = cur.r.condition.expr;
    useEffect(() => {
      if (!qExpr) { setRows({ expr: qExpr, rows: null, error: null }); return undefined; }
      const seq = ++rowSeq.current;
      const t = setTimeout(async () => {
        let out;
        try {
          const resp = await fetch('/api/v1/query?query=' + encodeURIComponent(qExpr), { cache: 'no-store' });
          const d = await resp.json();
          if (!resp.ok || d.status !== 'success') throw new Error(d.error || ('HTTP ' + resp.status));
          if (d.data.resultType !== 'vector') throw new Error('résultat de type ' + d.data.resultType + ', la règle attend un vecteur');
          const list = d.data.result.map(x => ({ labels: x.metric, key: labelKey(x.metric), v: parseFloat(x.value[1]) }))
            .sort((a, b) => labelText(a.labels).localeCompare(labelText(b.labels), 'fr', { numeric: true }));
          out = { expr: qExpr, rows: list, error: null };
        } catch (e) {
          out = { expr: qExpr, rows: null, error: String(e.message || e) };
        }
        if (seq === rowSeq.current) setRows(out);
      }, 350);
      return () => clearTimeout(t);
    }, [qExpr, tick]);

    // Liste des métriques (suggestions du constructeur), seulement en édition.
    useEffect(() => {
      if (!edit || (metrics && metrics.list)) return undefined;
      let alive = true;
      fetch('/api/v1/label/__name__/values', { cache: 'no-store' })
        .then(r => r.json())
        .then(d => {
          if (!alive) return;
          if (d.status === 'success' && Array.isArray(d.data)) setMetrics({ list: d.data.slice().sort(), error: null });
          else setMetrics({ list: null, error: d.error || 'réponse inattendue' });
        })
        .catch(e => { if (alive) setMetrics({ list: null, error: String(e.message || e) }); });
      return () => { alive = false; };
    }, [edit, tick]); // eslint-disable-line react-hooks/exhaustive-deps

    const loadVersions = useCallback(async () => {
      try {
        const resp = await fetch('/api/v1/alerts/rules/versions?limit=50', { cache: 'no-store' });
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        const d = await resp.json();
        setVersions({ list: d.versions, error: null });
      } catch (e) {
        setVersions({ list: null, error: String(e.message || e) });
      }
    }, []);
    useEffect(() => { loadVersions(); }, [loadVersions, activeId]);

    useEffect(() => {
      if (activeId == null) { setActiveText(null); return undefined; }
      let alive = true;
      fetch('/api/v1/alerts/rules/versions/' + activeId, { cache: 'no-store' })
        .then(r => (r.ok ? r.json() : Promise.reject(new Error('HTTP ' + r.status))))
        .then(d => { if (alive) setActiveText({ id: activeId, toml: d.toml, error: null }); })
        .catch(e => { if (alive) setActiveText({ id: activeId, toml: null, error: String(e.message || e) }); });
      return () => { alive = false; };
    }, [activeId]);

    // ── Actions ───────────────────────────────────────────────────────────────
    function startEdit() {
      if (!status) return;
      setDraft({
        interval_secs: String(status.interval_secs), notify: !!status.notify, rules: status.promql.map(toDraft),
        routing: RT ? RT.toDraft(status.routing) : null, routingRaw: status.routing,
      });
      setBaseVersion(activeId);
      setNote('');
      setMsg(null);
      setViewed(null);
      setEdit(true);
    }
    // Sélection gardée en sortie d'édition : routage, règle PromQL (par identifiant) ou aucune.
    function keptSel() {
      if (cur && cur.kind === 'routing') return 'routing';
      if (cur && cur.kind === 'pq') return cur.r.origId != null ? 'pq/id:' + cur.r.origId : null;
      return cur ? sel : null;
    }
    function leaveEdit(keep) {
      setEdit(false);
      setDraft(null);
      setNote('');
      setSel(keep || null);
    }
    function cancelEdit() {
      if (changes && changes.dirty && !window.confirm('Abandonner les modifications non enregistrées ?')) return;
      leaveEdit(keptSel());
      setMsg(null);
    }
    function setRouting(fn) {
      setDraft(d => Object.assign({}, d, { routing: fn(d.routing) }));
    }
    function updRule(uid, change) {
      setDraft(d => Object.assign({}, d, { rules: d.rules.map(r => (r.uid === uid ? Object.assign({}, r, change) : r)) }));
    }
    function addRule() {
      const r = newRule(draft.rules);
      setDraft(d => Object.assign({}, d, { rules: d.rules.concat([r]) }));
      setSel('pq/' + r.uid);
      setNode('data');
      setQuery('');
    }
    function dupRule(r, observation) {
      const base = r.id.trim() + '_copie';
      let id = base, n = 2;
      while (draft.rules.some(x => x.id.trim() === id)) id = base + '_' + n++;
      newSeq++;
      const c = Object.assign({}, r, { uid: 'new:' + newSeq, origId: null, id, b: Object.assign({}, r.b) },
        observation ? { observation: true, brouillon: null } : {});
      setDraft(d => Object.assign({}, d, { rules: d.rules.concat([c]) }));
      setSel('pq/' + c.uid);
      setNode('alerte');
    }
    // Besoin de la pré-liste → nouvelle règle du brouillon, en observation.
    function addFromBesoin(b) {
      const c = toDraft(b.rule);
      let id = c.id, n = 2;
      while (draft.rules.some(x => x.id.trim() === id)) id = b.rule.id + '_' + n++;
      newSeq++;
      Object.assign(c, { uid: 'new:' + newSeq, origId: null, id, observation: true, brouillon: null });
      setDraft(d => Object.assign({}, d, { rules: d.rules.concat([c]) }));
      setSel('pq/' + c.uid);
      setNode('alerte');
      setQuery('');
    }
    function delRule(r) {
      if (!window.confirm('Retirer la règle « ' + r.id + ' » du brouillon ? Rien n\'est appliqué avant « Enregistrer et appliquer ».')) return;
      setDraft(d => Object.assign({}, d, { rules: d.rules.filter(x => x.uid !== r.uid) }));
      setSel(null);
    }

    async function save() {
      if (!client || client.errors.length || !val.ok || val.busy || busy) return;
      if (client.payload.notify && !status.notify
        && !window.confirm('Les notifications Telegram des règles PromQL vont être activées : chaque déclenchement enverra un message. Continuer ?')) return;
      if (changes && changes.routing && RT
        && !window.confirm('Le routage des notifications change : ' + RT.summary(client.payload.routing) + '. Il s\'applique dès l\'enregistrement. Continuer ?')) return;
      setBusy(true);
      setMsg(null);
      let keep = keptSel();
      if (cur && cur.kind === 'pq') keep = cur.r.id.trim() ? 'pq/id:' + cur.r.id.trim() : null;
      try {
        const res = await postJson('/api/v1/alerts/rules', Object.assign({}, client.payload, { note: note.trim() }));
        if (!res.ok) {
          const errs = res.d.errors && res.d.errors.length ? res.d.errors : ['HTTP ' + res.status];
          setVal({ busy: false, ok: false, errors: mapServerErrors(errs, draft.rules, draft.routing), toml: '' });
          setMsg({ kind: 'err', text: 'Enregistrement refusé, rien n\'a été appliqué : ' + errs.join(' ; ') });
          return;
        }
        const v = res.d.version;
        await refresh();
        leaveEdit(keep);
        refreshRouting();
        setMsg({
          kind: 'ok',
          text: v && v.id === activeId
            ? 'Contenu identique à la version n°' + v.id + ' : aucune nouvelle version.'
            : 'Version n°' + (v ? v.id : '?') + ' enregistrée et appliquée (' + res.d.rules + ' règle(s) PromQL).',
        });
        loadVersions();
      } catch (e) {
        setMsg({ kind: 'err', text: 'Erreur réseau (' + (e.message || e) + ') : vérifier la version en vigueur avant de réessayer.' });
      } finally {
        setBusy(false);
      }
    }

    async function versionOp(url, confirmText, okText, sameText, errPrefix) {
      if (edit || busy || !window.confirm(confirmText)) return;
      setBusy(true);
      setMsg(null);
      try {
        const res = await postJson(url);
        await Promise.all([refresh(), refreshRouting()]);
        if (!res.ok) {
          setMsg({ kind: 'err', text: errPrefix + (res.d.errors || []).join(' ; ') });
        } else {
          const v = res.d.version;
          setMsg({ kind: 'ok', text: v && v.id === activeId ? sameText(v) : okText(v, res.d.rules) });
          setViewed(null);
        }
        loadVersions();
      } catch (e) {
        setMsg({ kind: 'err', text: 'Erreur réseau (' + (e.message || e) + ') : vérifier la version en vigueur.' });
      } finally {
        setBusy(false);
      }
    }
    function restore(v) {
      versionOp('/api/v1/alerts/rules/versions/' + v.id + '/restore',
        'Restaurer la version n°' + v.id + ' (' + v.rules + ' règle(s)) ? Elle est recopiée comme nouvelle version et appliquée immédiatement.',
        (nv, n) => 'Version n°' + v.id + ' restaurée : version n°' + (nv ? nv.id : '?') + ' appliquée (' + n + ' règle(s)).',
        nv => 'La version n°' + v.id + ' a le même contenu que la version en vigueur n°' + nv.id + ' : rien de changé.',
        'Restauration refusée : ');
    }
    function reloadFile() {
      versionOp('/api/v1/alerts/rules/reload',
        'Relire ' + (status.rules_file || 'le fichier de règles') + ' ? S\'il diffère de la version en vigueur, il devient une nouvelle version, appliquée immédiatement.',
        (nv, n) => 'Fichier importé : version n°' + (nv ? nv.id : '?') + ' appliquée (' + n + ' règle(s)).',
        nv => 'Fichier identique à la version en vigueur n°' + nv.id + ' : rien de changé.',
        'Fichier refusé, version en vigueur conservée : ');
    }
    async function viewVersion(v) {
      try {
        const resp = await fetch('/api/v1/alerts/rules/versions/' + v.id, { cache: 'no-store' });
        if (!resp.ok) throw new Error('HTTP ' + resp.status);
        const d = await resp.json();
        setViewed({ version: d.version, toml: d.toml });
        setSide('toml');
      } catch (e) {
        setMsg({ kind: 'err', text: 'Lecture de la version n°' + v.id + ' impossible : ' + (e.message || e) });
      }
    }

    // ── Rendu ─────────────────────────────────────────────────────────────────
    if (!status) {
      return h('div', { className: 'bms-card al-empty' }, statusErr ? 'État des règles indisponible (' + statusErr + ').' : 'Chargement…');
    }
    const notify = edit ? !!draft.notify : !!status.notify;
    const curErrs = cur && cur.kind === 'pq' ? errByUid.get(cur.r.uid) || [] : [];
    const errNodes = new Set(curErrs.map(e => e.node));
    const rowsNow = rows.expr === qExpr ? rows : { expr: qExpr, rows: null, error: null };
    let nodes = [], curState = 'ok';
    if (cur) {
      if (cur.kind === 'pq') {
        curState = pqState(cur.live);
        nodes = pqNodes(cur.r, rowsNow.rows, curState, telegramText(status, notify, 'promql'));
        if (cur.live && cur.live.error) errNodes.add('alerte');
      } else if (cur.kind === 'bms') {
        curState = cur.r.firing.length ? 'fire' : 'ok';
        nodes = bmsNodes(cur.r, rowsNow.rows, telegramText(status, notify, 'bms'));
      }
    }
    const nodeKey = nodes.some(n => n.key === node) ? node : 'seuil';
    const tg = telegramText(status, notify, cur && cur.kind === 'bms' ? 'bms' : 'promql');
    const canSave = edit && !busy && !val.busy && val.ok && client && !client.errors.length && changes && changes.dirty;
    const v = status.version;

    // Barre d'outils.
    let toolbar;
    if (!edit) {
      toolbar = h('div', { className: 'bms-card al-toolbar' },
        h('div', { className: 'al-tb-info' },
          h('strong', null, 'Règles PromQL et routage en vigueur : '),
          v ? 'version n°' + v.id + ' du ' + fmtMs(v.saved_at_ms) + ' (' + originText(v.origin) + (v.note ? ' — ' + v.note : '') + ')' : 'version inconnue',
          ' · ', status.promql.length + ' règle(s)'),
        h('div', { className: 'al-tb-actions' },
          h('button', { type: 'button', className: 'al-btn primary', onClick: startEdit, disabled: busy || !status.rules_file, title: status.rules_file ? '' : 'Règles PromQL désactivées (rules_file vide)' }, 'Modifier les règles'),
          h('button', { type: 'button', className: 'al-btn', onClick: reloadFile, disabled: busy || !status.rules_file }, 'Relire le fichier')));
    } else {
      const c = changes;
      const parts = c ? [
        c.added ? c.added + ' nouvelle(s)' : '', c.modified ? c.modified + ' modifiée(s)' : '',
        c.removed.length ? c.removed.length + ' supprimée(s) (' + c.removed.join(', ') + ')' : '', c.globals ? 'réglages globaux modifiés' : '',
        c.routing ? 'routage modifié' : '',
      ].filter(Boolean) : [];
      const nErr = val.errors.length;
      toolbar = h('div', { className: 'bms-card al-toolbar editing' },
        h('div', { className: 'al-tb-row' },
          h('span', { className: 'al-chip chip-pend' }, 'Édition'),
          h('label', { className: 'al-inline', htmlFor: 'al-interval' }, 'Évaluation toutes les',
            h('input', { id: 'al-interval', className: 'al-input small', inputMode: 'numeric', value: draft.interval_secs, 'aria-invalid': globalErrors.length ? 'true' : undefined, onChange: e => { const x = e.target.value; setDraft(d => Object.assign({}, d, { interval_secs: x })); } }),
            's'),
          checkbox('al-notify', !!draft.notify, x => setDraft(d => Object.assign({}, d, { notify: x })), 'Notifications des règles PromQL (selon le routage)'),
          h('span', { className: 'al-muted' }, parts.length ? 'Changements : ' + parts.join(' · ') : 'Aucun changement')),
        h('div', { className: 'al-tb-row' },
          h('label', { className: 'al-inline', htmlFor: 'al-note' }, 'Note'),
          h('input', { id: 'al-note', className: 'al-input grow', value: note, maxLength: 200, placeholder: 'ex. seuil SOC bas à 22 %', onChange: e => setNote(e.target.value) }),
          h('button', { type: 'button', className: 'al-btn primary', disabled: !canSave, onClick: save }, busy ? 'Enregistrement…' : 'Enregistrer et appliquer'),
          h('button', { type: 'button', className: 'al-btn', disabled: busy, onClick: cancelEdit }, c && c.dirty ? 'Annuler les modifications' : 'Quitter l\'édition'),
          h('span', { className: 'al-valid ' + (val.busy ? '' : nErr ? 'bad' : 'good'), role: 'status' },
            val.busy ? 'Validation…' : nErr ? nErr + ' erreur(s) à corriger' : 'Brouillon valide')));
    }

    // Liste des règles.
    const q = query.trim().toLowerCase();
    const shownItems = items.filter(x => !q || x.id.toLowerCase().includes(q) || (x.desc || '').toLowerCase().includes(q));
    const group = (title, list, noCount) => (list.length ? [h('div', { className: 'al-group', key: 'g-' + title }, title + (noCount ? '' : ' (' + list.length + ')'))].concat(list.map(x =>
      h('button', { type: 'button', key: x.key, className: 'al-row' + (x.key === sel ? ' sel' : ''), title: x.desc, 'aria-pressed': x.key === sel, onClick: () => setSel(x.key) },
        h('span', { className: 'al-dot', style: { background: STATE[x.state][2] }, title: STATE[x.state][0] }),
        h('span', { className: 'al-id' }, x.id || '(sans identifiant)'),
        x.badge ? h('span', { className: 'al-chip ' + x.badge[1] }, x.badge[0]) : null,
        x.extra ? h('span', { className: 'al-chip ' + x.extra[1] }, x.extra[0]) : null,
        x.severity ? h('span', { className: 'al-chip ' + (x.severity === 'critical' ? 'chip-crit' : 'chip-warn') }, x.severity === 'critical' ? 'crit.' : 'avert.') : null))) : []);
    const listPanel = h('aside', { className: 'bms-card al-list', 'aria-label': 'Règles' },
      h('label', { htmlFor: 'al-search', className: 'al-small' }, 'Rechercher une règle'),
      h('input', { id: 'al-search', type: 'search', className: 'al-input', value: query, placeholder: 'identifiant ou description', autoComplete: 'off', onChange: e => setQuery(e.target.value) }),
      edit ? h('button', { type: 'button', className: 'al-btn full', onClick: addRule }, '+ Nouvelle règle PromQL') : null,
      edit ? h('button', { type: 'button', className: 'al-btn full', 'aria-expanded': pre, onClick: () => setPre(p => !p) }, pre ? '− Fermer les pré-listes' : '+ Depuis les pré-listes…') : null,
      edit && pre ? h(PreListes, { rules: draft.rules, onBesoin: addFromBesoin, onReprendre: r => dupRule(r, true) }) : null,
      group('Notifications', shownItems.filter(x => x.group === 'rt'), true),
      group('Règles PromQL', shownItems.filter(x => x.group === 'pq')),
      group('Règles natives Rust', shownItems.filter(x => x.group === 'bms')),
      shownItems.length ? null : h('div', { className: 'al-hint' }, 'Aucune règle ne correspond.'),
      h('div', { className: 'al-legend' },
        ['ok', 'pend', 'fire', 'err'].map(k => h('span', { key: k }, h('span', { className: 'al-dot', style: { background: STATE[k][2] } }), STATE[k][0].toLowerCase()))));

    // Règle sélectionnée : en-tête, graphe, propriétés, valeurs.
    let ruleCard, propsCard, instCard, routingView = null;
    if (!cur) {
      ruleCard = h('section', { className: 'bms-card al-rulecard' }, h('div', { className: 'al-rule-hdr' }, h('h2', null, '—'), h('span', { className: 'al-muted' }, 'Choisir une règle dans la liste.')));
    } else if (cur.kind === 'routing') {
      routingView = h(RT.RoutingView, {
        edit, view: edit ? draft.routing : rview, setR: setRouting, rs: rstatus, rsErr: rstatusErr,
        errs: errByUid.get('routing') || [], notify, telegram: !!status.telegram, rules: ruleChoices,
        tick, shown, setMsg, refreshRouting,
      });
    } else {
      const r = cur.r;
      const evalErr = cur.kind === 'pq' && cur.live && cur.live.error;
      ruleCard = h('section', { className: 'bms-card al-rulecard' },
        h('div', { className: 'al-rule-hdr' },
          h('h2', null, r.id || '(sans identifiant)'),
          h('span', { className: 'al-muted' }, r.description),
          h('span', { className: 'al-chip ' + (cur.kind === 'pq' ? 'chip-pq' : 'chip-bms') }, cur.kind === 'pq' ? 'PromQL' : 'native Rust'),
          h('span', { className: 'al-chip ' + STATE[curState][1] }, STATE[curState][0]),
          edit && cur.kind === 'pq' ? h('span', { className: 'al-hdr-actions' },
            h('button', { type: 'button', className: 'al-btn', onClick: () => dupRule(r) }, 'Dupliquer'),
            h('button', { type: 'button', className: 'al-btn danger', onClick: () => delRule(r) }, 'Supprimer')) : null),
        evalErr ? h('div', { className: 'al-msg err inset' }, 'Erreur d\'évaluation : ' + cur.live.error) : null,
        curErrs.length ? h('ul', { className: 'al-msg err inset al-errlist' }, curErrs.map((e, i) => h('li', { key: i }, NODE_LABEL[e.node] ? NODE_LABEL[e.node] + ' : ' + e.msg : e.msg))) : null,
        h(FlowView, {
          nodes, sel: nodeKey, errNodes, firing: curState === 'fire', onSel: setNode,
          flowKey: sel + '|' + nodes.map(n => n.key).join(',') + '|' + shown,
        }));

      const seg = h('div', { className: 'al-seg', role: 'group', 'aria-label': 'Nœud affiché' },
        nodes.map(n => h('button', { type: 'button', key: n.key, 'aria-pressed': n.key === nodeKey, className: errNodes.has(n.key) ? 'bad' : '', onClick: () => setNode(n.key) }, NODE_LABEL[n.key])));
      const editable = edit && cur.kind === 'pq';
      propsCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, editable ? 'Propriétés (modifiables)' : 'Propriétés'),
        seg,
        editable
          ? editForm(r, nodeKey, change => updRule(r.uid, change), { errs: curErrs, metrics, tg })
          : readProps(cur, nodeKey, tg),
        edit && cur.kind === 'bms' ? h('p', { className: 'al-hint' }, 'Règle native : seuils dans config.toml, non modifiable ici.') : null);

      // Valeurs en direct.
      let body;
      const pp = cur.kind === 'pq' ? (r.raw ? parseExpr(r.expr) : r.b) : null;
      const unit = cur.kind === 'bms' ? r.condition.unit : unitFor(pp && pp.metric);
      if (rowsNow.rows == null) {
        body = h('div', { className: 'al-hint' }, rowsNow.error ? 'Valeurs indisponibles : ' + rowsNow.error : 'Chargement…');
      } else {
        const t = cur.kind === 'pq' ? num(r.threshold) : NaN;
        const showDraft = edit && cur.kind === 'pq' && r.cmp !== 'none' && Number.isFinite(t);
        const lines = rowsNow.rows.map(x => {
          let st = cur.kind === 'pq' && !cur.live ? 'neu' : 'ok', extra = '';
          if (cur.kind === 'bms') {
            const addr = x.labels.bms_id;
            const firing = r.firing.map(String);
            if (addr != null ? firing.includes(String(addr)) : firing.length > 0) {
              st = 'fire';
              if (addr == null) extra = ' (BMS ' + firing.join(', ') + ')';
            }
          } else if (cur.live) {
            const inst = cur.live.instances.find(i => labelKey(i.labels) === x.key);
            if (inst && inst.phase === 'firing') st = 'fire';
            else if (inst && inst.phase === 'pending') { st = 'pend'; extra = ' depuis ' + fmtMs(inst.since_ms); }
          }
          const fires = showDraft ? (r.cmp === 'above' ? x.v > t : x.v < t) : null;
          return { key: x.key, lbl: labelText(x.labels), val: withUnit(x.v, unit), st, extra, fires };
        });
        if (cur.kind === 'pq' && cur.live) {
          const seen = new Set(rowsNow.rows.map(x => x.key));
          for (const i of cur.live.instances) {
            if (i.phase === 'inactive' || seen.has(labelKey(i.labels))) continue;
            lines.push({ key: 'gone' + labelKey(i.labels), lbl: labelText(i.labels), val: withUnit(i.value, unit) + ' (dernière)', st: i.phase === 'firing' ? 'fire' : 'pend', extra: ' — série absente', fires: null });
          }
        }
        body = lines.length
          ? h('table', { className: 'al-table' },
            h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Série'), h('th', { scope: 'col' }, 'Valeur'), h('th', { scope: 'col' }, 'État'), showDraft ? h('th', { scope: 'col' }, 'Brouillon') : null)),
            h('tbody', null, lines.map(l => h('tr', { key: l.key },
              h('td', { className: 'al-mono' }, l.lbl),
              h('td', { style: { whiteSpace: 'nowrap' } }, l.val),
              h('td', null, h('span', { className: 'al-chip ' + STATE[l.st][1] }, STATE[l.st][0]), l.extra),
              showDraft ? h('td', null, l.fires == null ? '—' : l.fires ? h('span', { className: 'al-chip chip-fire' }, 'déclencherait') : h('span', { className: 'al-chip chip-ok' }, 'non')) : null))))
          : h('div', { className: 'al-hint' }, 'Aucune série renvoyée pour ', mono(qExpr || ''), '.');
      }
      instCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, 'Valeurs en direct'),
        h('div', { style: { overflowX: 'auto' } }, body),
        h('p', { className: 'al-hint' }, cur.kind === 'bms'
          ? 'Même donnée lue en PromQL. État : moteur natif, qui lit les BMS directement.'
          : edit
            ? 'Valeurs de l\'expression du brouillon. État : dernière évaluation des règles en vigueur ; « Brouillon » : effet du seuil modifié.'
            : 'Valeurs de l\'expression à l\'instant présent. État : dernière évaluation de l\'AlertEngine.'));
    }

    // TOML et historique des versions.
    let sideBody;
    if (side === 'toml') {
      let title, text, actions = null;
      if (viewed) {
        title = 'Version n°' + viewed.version.id + ' du ' + fmtMs(viewed.version.saved_at_ms) + ' (' + originText(viewed.version.origin) + ')';
        text = viewed.toml;
        actions = h('div', { className: 'al-tb-actions' },
          viewed.version.id !== activeId ? h('button', { type: 'button', className: 'al-btn', disabled: edit || busy, onClick: () => restore(viewed.version) }, 'Restaurer cette version') : null,
          h('button', { type: 'button', className: 'al-btn', onClick: () => setViewed(null) }, 'Fermer'));
      } else if (edit) {
        title = 'TOML qui sera enregistré';
        text = val.busy ? 'Validation…' : val.ok ? val.toml : 'Brouillon invalide :\n' + val.errors.map(e => '- ' + e.msg).join('\n');
      } else {
        title = activeId != null ? 'Version en vigueur n°' + activeId : 'Version en vigueur';
        text = activeText && activeText.id === activeId ? (activeText.toml != null ? activeText.toml : 'Indisponible : ' + activeText.error) : activeId != null ? 'Chargement…' : 'Aucune version enregistrée.';
      }
      sideBody = h('div', null, h('div', { className: 'al-side-hdr' }, h('strong', null, title), actions), h('pre', { className: 'al-pre' }, text));
    } else if (!versions) {
      sideBody = h('div', { className: 'al-hint' }, 'Chargement…');
    } else if (!versions.list) {
      sideBody = h('div', { className: 'al-hint' }, 'Historique indisponible : ' + versions.error);
    } else {
      sideBody = h('div', { style: { overflowX: 'auto' } }, h('table', { className: 'al-table' },
        h('thead', null, h('tr', null, ['N°', 'Date', 'Origine', 'Règles', 'Note', ''].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
        h('tbody', null, versions.list.map(x => h('tr', { key: x.id, className: x.id === activeId ? 'al-active' : '' },
          h('td', null, x.id, x.id === activeId ? h('span', { className: 'al-chip chip-ok', style: { marginLeft: '0.4rem' } }, 'en vigueur') : null),
          h('td', { style: { whiteSpace: 'nowrap' } }, fmtMs(x.saved_at_ms)),
          h('td', null, originText(x.origin)),
          h('td', null, x.rules),
          h('td', { className: 'al-note' }, x.note),
          h('td', { style: { whiteSpace: 'nowrap' } },
            h('button', { type: 'button', className: 'al-btn', onClick: () => viewVersion(x) }, 'Voir'),
            x.id !== activeId ? h('button', { type: 'button', className: 'al-btn', disabled: edit || busy, title: edit ? 'Quitter l\'édition d\'abord' : '', onClick: () => restore(x), style: { marginLeft: '0.3rem' } }, 'Restaurer') : null))))));
    }
    const sideCard = h('section', { className: 'bms-card al-side' },
      h('div', { className: 'al-seg', role: 'group', 'aria-label': 'Définition ou historique' },
        h('button', { type: 'button', 'aria-pressed': side === 'toml', onClick: () => setSide('toml') }, 'Définition TOML'),
        h('button', { type: 'button', 'aria-pressed': side === 'versions', onClick: () => setSide('versions') }, 'Versions' + (versions && versions.list ? ' (' + versions.list.length + ')' : ''))),
      sideBody);

    return h(React.Fragment, null,
      edit && metrics && metrics.list ? h('datalist', { id: 'al-metric-list' }, metrics.list.map(m => h('option', { key: m, value: m }))) : null,
      toolbar,
      msg ? h('div', { className: 'al-msg ' + msg.kind, role: msg.kind === 'err' ? 'alert' : 'status' }, msg.text) : null,
      edit && baseVersion !== activeId ? h('div', { className: 'al-msg warn', role: 'status' }, 'La version en vigueur a changé pendant l\'édition (n°' + activeId + ') : enregistrer la remplacera par ce brouillon.') : null,
      globalErrors.length ? h('div', { className: 'al-msg err', role: 'alert' }, globalErrors.map(e => e.msg).join(' ; ')) : null,
      errByUid.has('routing') && !routingView
        ? h('div', { className: 'al-msg err', role: 'alert' }, 'Le routage du brouillon contient ' + errByUid.get('routing').length + ' erreur(s) : entrée « routage » de la liste.')
        : null,
      status.load_error && status.load_error.length ? h('div', { className: 'al-msg err' }, 'Dernier chargement refusé, règles précédentes conservées : ' + status.load_error.join(' ; ')) : null,
      statusErr ? h('div', { className: 'al-msg warn' }, 'Rafraîchissement impossible (' + statusErr + ') : affichage du dernier état connu.') : null,
      h('div', { className: 'al-layout' },
        listPanel,
        h('div', { className: 'al-main' },
          routingView || ruleCard,
          cur && !routingView ? h('div', { className: 'al-cards' }, propsCard, instCard) : null,
          sideCard)));
  }

  ReactDOM.createRoot(root).render(h(Editor));
})();
