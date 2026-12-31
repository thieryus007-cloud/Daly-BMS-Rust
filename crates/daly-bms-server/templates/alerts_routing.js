// Routage des notifications : vue « Routage » de l'onglet Graphe de /dashboard/alerts
// (silences, inhibitions, routes, récepteurs). Inclus par Askama avant
// alerts_editor.js, qui appelle window.AlRoutingFactory(ui) avec ses utilitaires.
// Ne jamais écrire deux accolades ouvrantes de suite, ni une accolade ouvrante suivie
// de « % » ou de « # ».
(function () {
  'use strict';
  window.AlRoutingFactory = function (ui) {
    const h = ui.h;
    const React = ui.React;
    const { useState, useEffect, useCallback } = React;
    const { FlowView, field, input, select, checkbox, dl, mono, fmtMs, fmtSecs, fmtNum, intOf, postJson, sevText } = ui;

    const RECEIVERS = [['telegram', 'Telegram'], ['mqtt', 'MQTT']];
    const RX_NAME = { telegram: 'Telegram', mqtt: 'MQTT' };
    const COLOR = { src: 'var(--red)', sil: 'var(--muted)', inh: 'var(--purple)', route: 'var(--accent)', def: 'var(--muted)', rx: 'var(--green)' };
    const NODE_LABEL = { src: 'Notifications', sil: 'Silences', inh: 'Inhibitions', def: 'Par défaut', 'rx:telegram': 'Telegram', 'rx:mqtt': 'MQTT' };
    const KIND = { fired: 'déclenchement', resolved: 'effacement', reminder: 'rappel', released: 'libéré' };
    const DURATIONS = [
      [900, '15 min'], [1800, '30 min'], [3600, '1 h'], [7200, '2 h'], [14400, '4 h'], [28800, '8 h'], [43200, '12 h'],
      [86400, '24 h'], [259200, '3 jours'], [604800, '7 jours'], [2592000, '30 jours'],
    ];
    const QUICK_SILENCE_SECS = 7200;
    let seq = 0;

    // ── Utilitaires ───────────────────────────────────────────────────────────
    function lines(s) { return String(s == null ? '' : s).split('\n').map(x => x.trim()).filter(Boolean); }
    function words(s) { return String(s == null ? '' : s).split(/[\s,]+/).filter(Boolean); }
    function quote(v) { return '"' + String(v).replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"'; }
    function rxText(list) { return list && list.length ? list.map(r => RX_NAME[r] || r).join(', ') : 'aucun envoi'; }
    function durText(s) {
      const d = DURATIONS.find(x => x[0] === s);
      return d ? d[1] : fmtSecs(s);
    }
    function labelsLine(l) {
      const ks = Object.keys(l || {}).filter(k => k !== '__name__').sort();
      return ks.map(k => k + '=' + l[k]).join(', ');
    }
    function alertText(rule, labels) {
      const t = labelsLine(labels);
      return t ? rule + ' (' + t + ')' : rule;
    }
    function hint(text) { return h('div', { className: 'al-hint' }, text); }
    function area(id, value, onChange, o) {
      const opt = o || {};
      return h('textarea', {
        id, className: 'al-input mono', rows: opt.rows || 3, value, spellCheck: false, placeholder: opt.placeholder || '',
        'aria-invalid': opt.invalid ? 'true' : undefined, onChange: e => onChange(e.target.value),
      });
    }
    function rxToggle(list, rx, on) { return RECEIVERS.map(x => x[0]).filter(x => (x === rx ? on : list.includes(x))); }
    // Options d'une route effective (RouteSpec de l'API).
    function specText(r) {
      const parts = [];
      parts.push(r.group_wait_secs > 0 ? 'groupée ' + fmtSecs(r.group_wait_secs) + (r.group_by.length ? ' par ' + r.group_by.join(', ') : '') : 'immédiate');
      if (r.repeat_secs > 0) parts.push('rappel toutes les ' + fmtSecs(r.repeat_secs));
      if (!r.send_resolved) parts.push('sans effacement');
      return parts.join(' · ');
    }

    // ── Brouillon ─────────────────────────────────────────────────────────────
    // Section [routing] de l'API → brouillon (champs texte pendant la saisie).
    // Les uid sont déterministes : la vue en lecture garde sa sélection d'un
    // rafraîchissement à l'autre.
    function toDraft(cfg) {
      const c = cfg || {};
      return {
        default_receivers: (c.default_receivers || ['telegram']).slice(),
        routes: (c.route || []).map((r, i) => ({
          uid: 'rt' + i, name: r.name, matchers: (r.matchers || []).join('\n'), receivers: (r.receivers || []).slice(),
          group_by: (r.group_by || []).join(', '), group_wait_secs: String(r.group_wait_secs || 0),
          repeat_secs: String(r.repeat_secs || 0), send_resolved: r.send_resolved !== false, cont: !!r.continue,
        })),
        inhibits: (c.inhibit || []).map((x, i) => ({
          uid: 'ih' + i, source: (x.source || []).join('\n'), target: (x.target || []).join('\n'), equal: (x.equal || []).join(', '),
        })),
      };
    }
    // Brouillon → section [routing] de l'API ; erreurs de saisie dans `errors`.
    function out(d, errors) {
      const err = (node, msg) => { if (errors) errors.push({ uid: 'routing', node, msg }); };
      const o = { default_receivers: d.default_receivers.slice(), route: [], inhibit: [] };
      d.routes.forEach((r, i) => {
        const name = r.name.trim();
        const gw = intOf(r.group_wait_secs), rp = intOf(r.repeat_secs);
        const ctx = 'route « ' + (name || 'n°' + (i + 1)) + ' » : ';
        if (!Number.isFinite(gw)) err('r:' + r.uid, ctx + 'attente de groupement : nombre entier de secondes');
        if (!Number.isFinite(rp)) err('r:' + r.uid, ctx + 'rappel : nombre entier de secondes (0 = aucun)');
        o.route.push({
          name, matchers: lines(r.matchers), receivers: r.receivers.slice(), group_by: words(r.group_by),
          group_wait_secs: Number.isFinite(gw) ? gw : 0, repeat_secs: Number.isFinite(rp) ? rp : 0,
          send_resolved: !!r.send_resolved, continue: !!r.cont,
        });
      });
      for (const x of d.inhibits) o.inhibit.push({ source: lines(x.source), target: lines(x.target), equal: words(x.equal) });
      return o;
    }
    // Forme comparable d'une section [routing] de l'API (détection des changements).
    function canon(cfg) { return JSON.stringify(out(toDraft(cfg))); }
    function summary(o) {
      return o.route.length + ' route(s), ' + o.inhibit.length + ' inhibition(s), par défaut → ' + rxText(o.default_receivers);
    }
    // Message d'erreur du serveur → nœud du routage (null : pas une erreur de routage).
    function mapError(msg, d) {
      let m = /^routage\s*:\s*default_receivers\s*:\s*([\s\S]*)$/.exec(msg);
      if (m) return { uid: 'routing', node: 'def', msg: 'par défaut : ' + m[1] };
      m = /^routage\s*:\s*([\s\S]*)$/.exec(msg);
      if (m) return { uid: 'routing', node: null, msg: m[1] };
      m = /^route\s*«\s*(.*?)\s*»\s*:\s*([\s\S]*)$/.exec(msg);
      if (m) {
        const same = d.routes.filter(r => r.name.trim() === m[1]);
        const r = /^nom en double/.test(m[2]) ? same[same.length - 1] : same[0];
        return { uid: 'routing', node: r ? 'r:' + r.uid : null, msg };
      }
      m = /^route n°(\d+)\s*:/.exec(msg);
      if (m) {
        const r = d.routes[Number(m[1]) - 1];
        return { uid: 'routing', node: r ? 'r:' + r.uid : null, msg };
      }
      if (/^inhibition n°\d+\s*:/.test(msg)) return { uid: 'routing', node: 'inh', msg };
      return null;
    }

    // ── Graphe ────────────────────────────────────────────────────────────────
    function routeOpts(r) {
      const gw = intOf(r.group_wait_secs), rp = intOf(r.repeat_secs);
      const parts = [];
      if (gw > 0) parts.push('groupe ' + fmtSecs(gw));
      if (rp > 0) parts.push('rappel ' + fmtSecs(rp));
      if (!r.send_resolved) parts.push('sans effacement');
      return parts.length ? parts.join(' · ') : 'envoi immédiat';
    }
    function inhText(x) {
      const s = lines(x.source), t = lines(x.target);
      return (s[0] || '?') + ' masque ' + (t[0] || '?');
    }
    function graph(d, c) {
      const rs = c.rs;
      const firing = rs ? rs.firing : [];
      const routable = firing.filter(f => f.routable);
      const n = d.routes.length + 1;
      const mid = ((n - 1) * 130) / 2;
      const X = [0, 230, 460, 690, 920];
      const nodes = [
        {
          key: 'src', type: 'NOTIFICATIONS', color: COLOR.src, title: rs ? firing.length + ' alerte(s) déclenchée(s)' : '—',
          l1: 'déclenchements, effacements, rappels', l2: 'PromQL : ' + (c.notify ? 'routées' : 'en observation, non routées'),
          foot: rs ? routable.length + ' passent par le routage' : '—', pos: { x: X[0], y: mid },
        },
        {
          key: 'sil', type: 'SILENCES', color: COLOR.sil, title: rs ? rs.silences_active + ' actif(s)' : '—',
          l1: 'retiennent les notifications', l2: 'effet immédiat, hors versions',
          foot: rs ? routable.filter(f => f.silenced_by != null).length + ' alerte(s) couverte(s)' : '—', pos: { x: X[1], y: mid },
        },
        {
          key: 'inh', type: 'INHIBITIONS', color: COLOR.inh, title: d.inhibits.length + ' règle(s)',
          l1: d.inhibits.length ? inhText(d.inhibits[0]) : 'aucune', l2: d.inhibits.length > 1 ? '+ ' + (d.inhibits.length - 1) + ' autre(s)' : '',
          foot: c.edit ? 'brouillon' : rs ? routable.filter(f => f.silenced_by == null && f.inhibited_by != null).length + ' alerte(s) inhibée(s)' : '—',
          pos: { x: X[2], y: mid },
        },
      ];
      d.routes.forEach((r, i) => {
        const ms = lines(r.matchers);
        nodes.push({
          key: 'r:' + r.uid, type: 'ROUTE ' + (i + 1), color: COLOR.route, title: r.name.trim() || '(sans nom)',
          l1: ms.length ? ms.join(', ') : 'toutes les notifications', l2: routeOpts(r),
          foot: '→ ' + rxText(r.receivers) + (r.cont ? ' · continue' : ''), pos: { x: X[3], y: i * 130 },
        });
      });
      nodes.push({
        key: 'def', type: 'PAR DÉFAUT', color: COLOR.def, title: 'defaut',
        l1: d.routes.length ? 'si aucune route ne prend' : 'toutes les notifications', l2: 'envoi immédiat',
        foot: '→ ' + rxText(d.default_receivers), pos: { x: X[3], y: (n - 1) * 130 },
      });
      const used = rx => d.routes.filter(r => r.receivers.includes(rx)).length + (d.default_receivers.includes(rx) ? 1 : 0);
      nodes.push({
        key: 'rx:telegram', type: 'RÉCEPTEUR', color: COLOR.rx, title: 'Telegram', l1: c.telegram ? 'jeton et chat configurés' : 'non configuré',
        foot: used('telegram') + ' route(s)', pos: { x: X[4], y: mid - 65 },
      });
      nodes.push({
        key: 'rx:mqtt', type: 'RÉCEPTEUR', color: COLOR.rx, title: 'MQTT', l1: rs ? (rs.mqtt ? rs.mqtt_topic : 'pont MQTT inactif') : '—',
        foot: used('mqtt') + ' route(s)', pos: { x: X[4], y: mid + 65 },
      });
      const keys = new Set(nodes.map(x => x.key));
      const edges = [['src', 'sil'], ['sil', 'inh']];
      for (const r of d.routes) {
        edges.push(['inh', 'r:' + r.uid]);
        for (const x of r.receivers) edges.push(['r:' + r.uid, 'rx:' + x]);
      }
      edges.push(['inh', 'def']);
      for (const x of d.default_receivers) edges.push(['def', 'rx:' + x]);
      return { nodes, edges: edges.filter(e => keys.has(e[0]) && keys.has(e[1])), height: Math.max(250, Math.min(620, 170 + n * 80)) };
    }
    function routeKey(d, name) {
      if (name === 'defaut') return 'def';
      const r = d.routes.find(x => x.name.trim() === name);
      return r ? 'r:' + r.uid : null;
    }
    // Chemin d'un essai (réponse de /routing/preview) → nœuds surlignés.
    function pathOf(d, p) {
      const hl = new Set(['src', 'sil']);
      const stop = new Set();
      if (p.silenced_by != null) { stop.add('sil'); return { hl, stop }; }
      hl.add('inh');
      if (p.inhibited_by != null) { stop.add('inh'); return { hl, stop }; }
      for (const r of p.routes) {
        const k = routeKey(d, r.name);
        if (!k) continue;
        hl.add(k);
        for (const x of r.receivers) hl.add('rx:' + x);
      }
      return { hl, stop };
    }

    // ── Vue ───────────────────────────────────────────────────────────────────
    // props : edit, view (brouillon ou routage en vigueur), setR, rs (GET /routing),
    // rsErr, errs, notify, telegram, rules, tick, shown, setMsg, refreshRouting.
    function RoutingView(p) {
      const d = p.view;
      const rs = p.rs;
      const [node, setNode] = useState('src');
      const [bmsIds, setBmsIds] = useState(null);
      const [sil, setSil] = useState({ list: null, error: null });
      const [trial, setTrial] = useState(null);
      const [prev, setPrev] = useState(null);
      const [form, setForm] = useState({ rule: '', bms: '', sev: '', extra: '', dur: '7200', comment: '' });
      const [formErr, setFormErr] = useState([]);
      const [busy, setBusy] = useState(false);

      useEffect(() => {
        let alive = true;
        fetch('/api/v1/label/bms_id/values', { cache: 'no-store' })
          .then(r => r.json())
          .then(x => { if (alive) setBmsIds(x.status === 'success' && Array.isArray(x.data) ? x.data.slice().sort() : []); })
          .catch(() => { if (alive) setBmsIds([]); });
        return () => { alive = false; };
      }, []);

      const loadSil = useCallback(async () => {
        try {
          const resp = await fetch('/api/v1/alerts/silences', { cache: 'no-store' });
          if (!resp.ok) throw new Error('HTTP ' + resp.status);
          const x = await resp.json();
          setSil({ list: x.silences, error: null });
        } catch (e) {
          setSil(s => ({ list: s.list, error: String(e.message || e) }));
        }
      }, []);
      useEffect(() => { loadSil(); }, [loadSil, p.tick]);

      // Essai par défaut : première alerte déclenchée, sinon première règle native.
      function fromFiring(f) {
        const extra = Object.keys(f.labels).filter(k => k !== 'bms_id').sort().map(k => k + '=' + f.labels[k]).join(', ');
        return { rule: f.rule, bms: f.labels.bms_id || '', extra };
      }
      useEffect(() => {
        if (trial || !rs || !p.rules.length || bmsIds == null) return;
        const f = rs.firing.find(x => x.routable) || rs.firing[0];
        if (f) { setTrial(fromFiring(f)); return; }
        const r = p.rules.find(x => x.origin === 'bms') || p.rules[0];
        setTrial({ rule: r.id, bms: r.origin === 'bms' && bmsIds.length ? bmsIds[0] : '', extra: '' });
      }, [rs, p.rules, trial, bmsIds]); // eslint-disable-line react-hooks/exhaustive-deps

      function trialLabels(t) {
        const r = p.rules.find(x => x.id === t.rule);
        const l = {};
        for (const part of String(t.extra).split(',')) {
          const m = /^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.*?)\s*$/.exec(part);
          if (m) l[m[1]] = m[2].replace(/^"(.*)"$/, '$1');
        }
        if (t.bms) l.bms_id = t.bms;
        l.rule = t.rule;
        l.severity = r ? r.severity : 'warning';
        l.origin = r ? r.origin : 'promql';
        return l;
      }
      const draftJson = p.edit ? JSON.stringify(out(d)) : '';
      const trialJson = trial ? JSON.stringify(trialLabels(trial)) : '';
      useEffect(() => {
        if (!trialJson) return undefined;
        let alive = true;
        const t = setTimeout(async () => {
          const body = { labels: JSON.parse(trialJson) };
          if (draftJson) body.routing = JSON.parse(draftJson);
          try {
            const res = await postJson('/api/v1/alerts/routing/preview', body);
            if (alive) setPrev({ ok: res.ok, errors: res.d.errors && res.d.errors.length ? res.d.errors : res.ok ? [] : ['HTTP ' + res.status], res: res.ok ? res.d : null });
          } catch (e) {
            if (alive) setPrev({ ok: false, errors: [String(e.message || e)], res: null });
          }
        }, 300);
        return () => { alive = false; clearTimeout(t); };
      }, [trialJson, draftJson, rs]); // rs : chaque rafraîchissement (silences, alertes déclenchées)

      // ── Actions ─────────────────────────────────────────────────────────────
      function updRoute(uid, change) {
        p.setR(r => Object.assign({}, r, { routes: r.routes.map(x => (x.uid === uid ? Object.assign({}, x, change) : x)) }));
      }
      function moveRoute(uid, dir) {
        p.setR(r => {
          const a = r.routes.slice();
          const i = a.findIndex(x => x.uid === uid);
          const j = i + dir;
          if (i < 0 || j < 0 || j >= a.length) return r;
          const tmp = a[i];
          a[i] = a[j];
          a[j] = tmp;
          return Object.assign({}, r, { routes: a });
        });
      }
      function addRoute() {
        seq++;
        let k = 1;
        while (d.routes.some(x => x.name.trim() === 'route_' + k)) k++;
        const r = {
          uid: 'rtn' + seq, name: 'route_' + k, matchers: 'severity="critical"', receivers: ['telegram'], group_by: '',
          group_wait_secs: '0', repeat_secs: '0', send_resolved: true, cont: false,
        };
        p.setR(x => Object.assign({}, x, { routes: x.routes.concat([r]) }));
        setNode('r:' + r.uid);
      }
      function delRoute(r) {
        if (!window.confirm('Retirer la route « ' + r.name + ' » du brouillon ? Rien n\'est appliqué avant « Enregistrer et appliquer ».')) return;
        p.setR(x => Object.assign({}, x, { routes: x.routes.filter(y => y.uid !== r.uid) }));
        setNode('def');
      }
      function updInh(uid, change) {
        p.setR(r => Object.assign({}, r, { inhibits: r.inhibits.map(x => (x.uid === uid ? Object.assign({}, x, change) : x)) }));
      }
      function addInhibit() {
        seq++;
        const x = { uid: 'ihn' + seq, source: 'rule="soc_critical"', target: 'rule="soc_low"', equal: 'bms_id' };
        p.setR(r => Object.assign({}, r, { inhibits: r.inhibits.concat([x]) }));
        setNode('inh');
      }
      function delInh(i, x) {
        if (!window.confirm('Retirer l\'inhibition n°' + (i + 1) + ' du brouillon ?')) return;
        p.setR(r => Object.assign({}, r, { inhibits: r.inhibits.filter(y => y.uid !== x.uid) }));
      }

      async function createSilence(matchers, secs, comment) {
        const until = new Date(Date.now() + secs * 1000).toLocaleString('fr-FR');
        if (!window.confirm('Créer un silence de ' + durText(secs) + ' (jusqu\'au ' + until + ') ?\n\nFiltres : ' + matchers.join(', ')
          + '\n\nLes notifications qui correspondent ne partiront pas pendant ce temps. Le silence s\'applique immédiatement et peut être levé à tout moment.')) return false;
        setBusy(true);
        setFormErr([]);
        try {
          const res = await postJson('/api/v1/alerts/silences', { matchers, duration_secs: secs, comment });
          if (!res.ok) {
            const errs = res.d.errors && res.d.errors.length ? res.d.errors : ['HTTP ' + res.status];
            setFormErr(errs);
            p.setMsg({ kind: 'err', text: 'Silence refusé : ' + errs.join(' ; ') });
            return false;
          }
          const s = res.d.silence;
          p.setMsg({ kind: 'ok', text: 'Silence n°' + s.id + ' créé, jusqu\'au ' + fmtMs(s.ends_ms) + '.' });
          await Promise.all([loadSil(), p.refreshRouting()]);
          return true;
        } catch (e) {
          p.setMsg({ kind: 'err', text: 'Erreur réseau (' + (e.message || e) + ') : vérifier la liste des silences.' });
          return false;
        } finally {
          setBusy(false);
        }
      }
      function quickSilence(f) {
        const ms = ['rule=' + quote(f.rule)].concat(Object.keys(f.labels).sort().map(k => k + '=' + quote(f.labels[k])));
        createSilence(ms, QUICK_SILENCE_SECS, 'silence rapide depuis la page Alertes');
      }
      async function expire(s) {
        if (!window.confirm('Lever le silence n°' + s.id + ' (' + s.matchers.join(', ') + ') ? Les déclenchements qu\'il retient partiront si leur alerte est toujours déclenchée.')) return;
        setBusy(true);
        try {
          const res = await postJson('/api/v1/alerts/silences/' + s.id + '/expire');
          if (!res.ok) p.setMsg({ kind: 'err', text: 'Levée du silence n°' + s.id + ' refusée : ' + ((res.d.errors || []).join(' ; ') || 'HTTP ' + res.status) });
          else p.setMsg({ kind: 'ok', text: res.d.changed ? 'Silence n°' + s.id + ' levé.' : 'Le silence n°' + s.id + ' était déjà terminé.' });
          await Promise.all([loadSil(), p.refreshRouting()]);
        } catch (e) {
          p.setMsg({ kind: 'err', text: 'Erreur réseau (' + (e.message || e) + ') : vérifier la liste des silences.' });
        } finally {
          setBusy(false);
        }
      }
      const formMatchers = [].concat(
        form.rule ? ['rule=' + quote(form.rule)] : [], form.bms ? ['bms_id=' + quote(form.bms)] : [],
        form.sev ? ['severity=' + quote(form.sev)] : [], lines(form.extra));
      async function submitForm() {
        const done = await createSilence(formMatchers, Number(form.dur), form.comment.trim());
        if (done) setForm(f => Object.assign({}, f, { rule: '', bms: '', sev: '', extra: '', comment: '' }));
      }

      // ── Graphe ──────────────────────────────────────────────────────────────
      const g = graph(d, { rs, edit: p.edit, notify: p.notify, telegram: p.telegram });
      const path = prev && prev.res ? pathOf(d, prev.res) : null;
      const nodes = path ? g.nodes.map(x => (path.stop.has(x.key) ? Object.assign({}, x, { stop: true }) : x)) : g.nodes;
      const errNodes = new Set(p.errs.map(e => e.node).filter(Boolean));
      const nodeKey = nodes.some(x => x.key === node) ? node : 'src';
      const hdr = h('div', { className: 'al-rule-hdr' },
        h('h2', null, 'routage'),
        h('span', { className: 'al-muted' }, 'Routage des notifications'),
        h('span', { className: 'al-chip ' + (p.telegram ? 'chip-ok' : 'chip-warn') }, p.telegram ? 'Telegram configuré' : 'Telegram non configuré'),
        h('span', { className: 'al-chip ' + (rs && rs.mqtt ? 'chip-ok' : 'chip-bms') }, rs && rs.mqtt ? 'MQTT actif' : 'MQTT inactif'),
        p.edit ? h('span', { className: 'al-hdr-actions' },
          h('button', { type: 'button', className: 'al-btn', onClick: addRoute }, '+ Route'),
          h('button', { type: 'button', className: 'al-btn', onClick: addInhibit }, '+ Inhibition')) : null);
      const card = h('section', { className: 'bms-card al-rulecard' },
        hdr,
        p.rsErr ? h('div', { className: 'al-msg warn inset' }, 'État du routage indisponible (' + p.rsErr + ').') : null,
        p.errs.length ? h('ul', { className: 'al-msg err inset al-errlist' }, p.errs.map((e, i) => h('li', { key: i }, e.msg))) : null,
        h(FlowView, {
          nodes, edges: g.edges, hl: path ? path.hl : null, height: g.height, sel: nodeKey, errNodes, firing: false, onSel: setNode,
          flowKey: 'routing|' + nodes.map(x => x.key).join(',') + '|' + p.shown,
        }));

      // ── Propriétés du nœud choisi ───────────────────────────────────────────
      function routeProps(r, i) {
        const ms = lines(r.matchers);
        const gw = intOf(r.group_wait_secs), rp = intOf(r.repeat_secs), gb = words(r.group_by);
        if (!p.edit) {
          return dl([
            ['Nom', mono(r.name)],
            ['Ordre', 'n°' + (i + 1) + ' sur ' + d.routes.length],
            ['Filtres', ms.length ? h('span', null, ms.map((m, j) => h('div', { key: j }, mono(m)))) : 'aucun : toutes les notifications'],
            ['Récepteurs', rxText(r.receivers)],
            ['Groupement', gw > 0 ? 'attente ' + fmtSecs(gw) + (gb.length ? ', groupes par ' + gb.join(', ') : ', un seul groupe') : 'aucun : envoi immédiat'],
            ['Rappel', rp > 0 ? 'toutes les ' + fmtSecs(rp) + ' tant que l\'alerte reste déclenchée' : 'aucun'],
            ['Effacements', r.send_resolved ? 'envoyés' : 'non envoyés'],
            ['Ensuite', r.cont ? 'continue vers les routes suivantes' : 'arrêt : les routes suivantes ne voient pas la notification'],
          ]);
        }
        const bad = errNodes.has('r:' + r.uid);
        return h('div', null,
          h('div', { className: 'al-tb-actions', style: { marginBottom: '0.75rem' } },
            h('button', { type: 'button', className: 'al-btn', disabled: i === 0, onClick: () => moveRoute(r.uid, -1) }, '↑ Monter'),
            h('button', { type: 'button', className: 'al-btn', disabled: i === d.routes.length - 1, onClick: () => moveRoute(r.uid, 1) }, '↓ Descendre'),
            h('button', { type: 'button', className: 'al-btn danger', onClick: () => delRoute(r) }, 'Supprimer la route')),
          field('al-r-name', 'Nom', input('al-r-name', r.name, v => updRoute(r.uid, { name: v }), { mono: true, invalid: bad && !/^[a-z][a-z0-9_]{0,39}$/.test(r.name.trim()) }),
            'Minuscules, chiffres et _ (40 caractères au plus). Apparaît dans le journal du service.'),
          field('al-r-match', 'Filtres (un par ligne)', area('al-r-match', r.matchers, v => updRoute(r.uid, { matchers: v }), { placeholder: 'severity="critical"', invalid: bad }),
            'Tous doivent être satisfaits. Opérateurs =, !=, =~ (expression régulière), !~. Étiquettes : rule, severity (critical, warning), origin (bms, promql), bms_id, et celles des séries PromQL. Vide = toutes les notifications.'),
          h('div', { className: 'al-field' },
            h('label', null, 'Récepteurs'),
            h('div', { className: 'al-tb-row' }, RECEIVERS.map(x => h('span', { key: x[0] },
              checkbox('al-r-rx-' + x[0], r.receivers.includes(x[0]), on => updRoute(r.uid, { receivers: rxToggle(r.receivers, x[0], on) }), x[1])))),
            h('div', { className: 'al-fhint' }, 'Aucun récepteur : les notifications prises par cette route ne partent pas.')),
          field('al-r-gw', 'Attente de groupement (s)', input('al-r-gw', r.group_wait_secs, v => updRoute(r.uid, { group_wait_secs: v }), { inputMode: 'numeric', invalid: !Number.isFinite(gw) }),
            '0 = envoi immédiat. Sinon, les notifications d\'un même groupe partent ensemble, en un message, à la fin de l\'attente (1 h au plus).'),
          field('al-r-gb', 'Grouper par (étiquettes)', input('al-r-gb', r.group_by, v => updRoute(r.uid, { group_by: v }), { mono: true, placeholder: 'rule, severity' }),
            'Séparées par des virgules. Vide = un seul groupe pour la route.'),
          field('al-r-rep', 'Rappel (s)', input('al-r-rep', r.repeat_secs, v => updRoute(r.uid, { repeat_secs: v }), { inputMode: 'numeric', invalid: !Number.isFinite(rp) }),
            '0 = aucun. Sinon entre 300 s et 7 jours : renvoi tant que l\'alerte reste déclenchée (14400 = 4 h).'),
          checkbox('al-r-res', r.send_resolved, v => updRoute(r.uid, { send_resolved: v }), 'Envoyer les effacements'),
          h('div', { style: { marginTop: '0.4rem' } },
            checkbox('al-r-cont', r.cont, v => updRoute(r.uid, { cont: v }), 'Continuer vers les routes suivantes')));
      }
      function inhProps() {
        const intro = 'Un déclenchement qui satisfait « cible » n\'est pas envoyé tant qu\'une autre alerte déclenchée satisfait « source »,'
          + ' avec les mêmes valeurs pour les étiquettes « égales ». Il part quand la source s\'efface, si son alerte est toujours déclenchée.'
          + ' Les effacements ne sont jamais inhibés.';
        if (!p.edit) {
          return h('div', null,
            d.inhibits.length
              ? h('table', { className: 'al-table' },
                h('thead', null, h('tr', null, ['N°', 'Source (déclenchée)', 'Cible (masquée)', 'Égales'].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
                h('tbody', null, d.inhibits.map((x, i) => h('tr', { key: x.uid },
                  h('td', null, i + 1),
                  h('td', null, lines(x.source).map((m, j) => h('div', { key: j }, mono(m)))),
                  h('td', null, lines(x.target).map((m, j) => h('div', { key: j }, mono(m)))),
                  h('td', null, words(x.equal).join(', ') || '—')))))
              : hint('Aucune inhibition.'),
            h('p', { className: 'al-hint' }, intro));
        }
        return h('div', null,
          h('p', { className: 'al-hint', style: { marginTop: 0 } }, intro),
          d.inhibits.map((x, i) => h('div', { key: x.uid, className: 'al-subcard' },
            h('div', { className: 'al-side-hdr' }, h('strong', null, 'Inhibition n°' + (i + 1)),
              h('button', { type: 'button', className: 'al-btn danger', onClick: () => delInh(i, x) }, 'Supprimer')),
            field('al-i-src-' + i, 'Source : filtres de l\'alerte déclenchée (un par ligne)', area('al-i-src-' + i, x.source, v => updInh(x.uid, { source: v }), { rows: 2, placeholder: 'rule="soc_critical"' })),
            field('al-i-tgt-' + i, 'Cible : filtres des alertes masquées (un par ligne)', area('al-i-tgt-' + i, x.target, v => updInh(x.uid, { target: v }), { rows: 2, placeholder: 'rule="soc_low"' })),
            field('al-i-eq-' + i, 'Étiquettes égales', input('al-i-eq-' + i, x.equal, v => updInh(x.uid, { equal: v }), { mono: true, placeholder: 'bms_id' }),
              'Séparées par des virgules. Ex. bms_id : seul le même BMS est masqué.'))),
          h('button', { type: 'button', className: 'al-btn', onClick: addInhibit }, '+ Ajouter une inhibition'));
      }
      function nodeProps(key) {
        if (key.startsWith('r:')) {
          const i = d.routes.findIndex(r => 'r:' + r.uid === key);
          return i >= 0 ? routeProps(d.routes[i], i) : null;
        }
        switch (key) {
          case 'src':
            return dl([
              ['Notifications', 'déclenchement (hors délai entre notifications de la règle), effacement, rappel'],
              ['Étiquettes', h('span', null, mono('rule'), ', ', mono('severity'), ', ', mono('origin'), ', ', mono('bms_id'), ' (règles natives), étiquettes des séries (PromQL)')],
              ['PromQL', p.notify ? 'routées (notify = true)' : 'en observation (notify = false) : ni notification, ni rappel'],
              ['Hors routage', 'le journal SQLite et la série alerts_firing sont toujours écrits'],
            ]);
          case 'sil':
            return dl([
              ['Actifs', rs ? String(rs.silences_active) : '—'],
              ['Effet', 'notification non envoyée ; un déclenchement retenu part à la fin du silence si l\'alerte est toujours déclenchée'],
              ['Gérer', 'carte « Silences » ci-dessous : effet immédiat, hors versions des règles'],
            ]);
          case 'inh':
            return inhProps();
          case 'def':
            if (!p.edit) {
              return dl([
                ['Récepteurs', rxText(d.default_receivers)],
                ['Reçoit', d.routes.length ? 'les notifications qu\'aucune route ne prend' : 'toutes les notifications (aucune route)'],
                ['Envoi', 'immédiat, sans groupement ni rappel'],
              ]);
            }
            return h('div', null,
              h('div', { className: 'al-field' },
                h('label', null, 'Récepteurs par défaut'),
                h('div', { className: 'al-tb-row' }, RECEIVERS.map(x => h('span', { key: x[0] },
                  checkbox('al-d-rx-' + x[0], d.default_receivers.includes(x[0]), on => p.setR(r => Object.assign({}, r, { default_receivers: rxToggle(r.default_receivers, x[0], on) })), x[1])))),
                h('div', { className: 'al-fhint' }, 'Notifications qu\'aucune route ne prend. Aucun récepteur : elles ne partent pas.')));
          case 'rx:telegram':
            return dl([
              ['État', p.telegram ? 'jeton et chat configurés ([alerts] de config.toml)' : 'non configuré : rien n\'est envoyé'],
              ['Message', 'un par notification ; un message unique pour un groupe'],
              ['Routes', d.routes.filter(r => r.receivers.includes('telegram')).map(r => r.name).concat(d.default_receivers.includes('telegram') ? ['par défaut'] : []).join(', ') || 'aucune'],
            ]);
          case 'rx:mqtt':
            return dl([
              ['État', rs ? (rs.mqtt ? 'pont MQTT actif' : 'pont MQTT inactif ([mqtt] enabled = false) : rien n\'est publié') : '—'],
              ['Topic', rs && rs.mqtt_topic ? mono(rs.mqtt_topic) : '—'],
              ['Contenu', 'JSON : status (firing, resolved, reminder), rule, description, severity, origin, labels, value, since_ms, ts_ms, route'],
              ['Publication', 'QoS 1, non retenue'],
              ['Routes', d.routes.filter(r => r.receivers.includes('mqtt')).map(r => r.name).concat(d.default_receivers.includes('mqtt') ? ['par défaut'] : []).join(', ') || 'aucune'],
            ]);
          default:
            return null;
        }
      }
      const propsCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, p.edit ? 'Propriétés (modifiables)' : 'Propriétés'),
        h('div', { className: 'al-seg', role: 'group', 'aria-label': 'Nœud affiché' },
          nodes.map(x => h('button', {
            type: 'button', key: x.key, 'aria-pressed': x.key === nodeKey, className: errNodes.has(x.key) ? 'bad' : '', onClick: () => setNode(x.key),
          }, x.key.startsWith('r:') ? x.title : NODE_LABEL[x.key]))),
        nodeProps(nodeKey));

      // ── Essai ───────────────────────────────────────────────────────────────
      let result;
      if (!prev) result = hint('Calcul…');
      else if (!prev.ok) result = h('div', { className: 'al-msg err', style: { marginBottom: 0 } }, (p.edit ? 'Brouillon invalide, essai impossible : ' : 'Essai impossible : ') + prev.errors.join(' ; '));
      else {
        const x = prev.res;
        const rowsOut = [];
        if (x.silenced_by != null) rowsOut.push(['Retenue', 'silence n°' + x.silenced_by + ' : rien ne part ; un déclenchement part à la fin du silence s\'il dure encore']);
        else if (x.inhibited_by != null) rowsOut.push(['Retenue', 'inhibition n°' + x.inhibited_by + ' : un déclenchement attend que l\'alerte source s\'efface ; un effacement part']);
        else rowsOut.push(['Retenue', 'aucune (ni silence, ni inhibition)']);
        for (const r of x.routes) rowsOut.push([r.name === 'defaut' ? 'Par défaut' : 'Route ' + r.name, rxText(r.receivers) + (r.receivers.length ? ' · ' + specText(r) : '')]);
        result = h('div', { className: 'al-summary', role: 'status' }, dl(rowsOut));
      }
      const ruleOpts = p.rules.map(r => [r.id, r.id + ' (' + (r.origin === 'bms' ? 'native' : 'PromQL') + ', ' + sevText(r.severity) + ')']);
      if (trial && !p.rules.some(r => r.id === trial.rule)) ruleOpts.unshift([trial.rule, trial.rule]);
      const setT = change => setTrial(t => Object.assign({}, t, change));
      const tester = h('section', { className: 'bms-card al-card' },
        h('h3', null, 'Essayer le routage'),
        trial ? h('div', null,
          field('al-t-rule', 'Alerte (règle)', select('al-t-rule', trial.rule, v => setT({ rule: v }), ruleOpts)),
          field('al-t-bms', 'BMS (bms_id)', select('al-t-bms', trial.bms, v => setT({ bms: v }), [['', '(aucun)']].concat((bmsIds || []).map(b => [b, b])))),
          field('al-t-extra', 'Autres étiquettes (optionnel)', input('al-t-extra', trial.extra, v => setT({ extra: v }), { mono: true, placeholder: 'source=bms_0x02' }),
            'étiquette=valeur, séparées par des virgules (étiquettes des séries PromQL).'),
          result) : hint(rs ? 'Chargement…' : 'Routage indisponible.'),
        h('p', { className: 'al-hint' }, (p.edit ? 'Chemin selon le brouillon' : 'Chemin selon le routage en vigueur')
          + ', avec les silences et les alertes déclenchées du moment ; surligné dans le graphe. N\'envoie rien.'));

      // ── Alertes déclenchées ─────────────────────────────────────────────────
      function pathCell(f) {
        if (!f.routable) return h('span', null, h('span', { className: 'al-chip chip-bms' }, 'observation'), ' non routée (PromQL, notify = false)');
        const routes = f.routes.map(r => (r.name === 'defaut' ? 'par défaut' : r.name) + ' → ' + rxText(r.receivers)).join(' ; ');
        let stop = null;
        if (f.silenced_by != null) stop = h('span', { className: 'al-chip chip-warn' }, 'silence n°' + f.silenced_by);
        else if (f.inhibited_by != null) stop = h('span', { className: 'al-chip chip-pq' }, 'inhibition n°' + f.inhibited_by);
        return h('span', null, stop, stop ? ' puis ' : '', routes || 'aucune route', f.held ? h('div', { className: 'al-fhint' }, 'Déclenchement retenu (' + f.held + '), envoyé à la levée.') : null);
      }
      let firingBody;
      if (!rs) firingBody = hint(p.rsErr ? 'Indisponible : ' + p.rsErr : 'Chargement…');
      else if (!rs.firing.length) firingBody = hint('Aucune alerte déclenchée.');
      else {
        firingBody = h('div', { style: { overflowX: 'auto' } }, h('table', { className: 'al-table' },
          h('thead', null, h('tr', null, ['Alerte', 'Depuis', 'Valeur', 'Chemin des notifications', ''].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
          h('tbody', null, rs.firing.map(f => h('tr', { key: f.origin + '|' + f.rule + '|' + labelsLine(f.labels) },
            h('td', null, h('span', { className: 'al-mono' }, alertText(f.rule, f.labels)), ' ',
              h('span', { className: 'al-chip ' + (f.severity === 'critical' ? 'chip-crit' : 'chip-warn') }, f.severity === 'critical' ? 'crit.' : 'avert.')),
            h('td', { style: { whiteSpace: 'nowrap' } }, fmtMs(f.since_ms)),
            h('td', { style: { whiteSpace: 'nowrap' } }, fmtNum(f.value)),
            h('td', null, pathCell(f)),
            h('td', { style: { whiteSpace: 'nowrap' } },
              h('button', { type: 'button', className: 'al-btn', onClick: () => setTrial(fromFiring(f)) }, 'Chemin'),
              h('button', { type: 'button', className: 'al-btn', style: { marginLeft: '0.3rem' }, disabled: busy, onClick: () => quickSilence(f) }, 'Silence ' + durText(QUICK_SILENCE_SECS))))))));
      }
      const firingCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, 'Alertes déclenchées et chemin de leurs notifications'),
        firingBody,
        h('p', { className: 'al-hint' }, 'Chemin selon le routage en vigueur. « Silence ' + durText(QUICK_SILENCE_SECS) + ' » : cette alerte précise (règle et étiquettes), après confirmation.'));

      // ── Silences ────────────────────────────────────────────────────────────
      const now = Date.now();
      let silBody;
      if (sil.list == null) silBody = hint(sil.error ? 'Silences indisponibles : ' + sil.error : 'Chargement…');
      else if (!sil.list.length) silBody = hint('Aucun silence en cours, ni terminé depuis 7 jours.');
      else {
        silBody = h('div', { style: { overflowX: 'auto' } }, h('table', { className: 'al-table' },
          h('thead', null, h('tr', null, ['N°', 'Filtres', 'Période', 'Couvre en ce moment', 'Commentaire', ''].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
          h('tbody', null, sil.list.map(s => h('tr', { key: s.id, className: s.active ? 'al-active' : '' },
            h('td', null, s.id),
            h('td', null, s.matchers.map((m, i) => h('div', { key: i }, mono(m)))),
            h('td', null, s.active
              ? h('span', null, h('span', { className: 'al-chip chip-warn' }, 'actif'), ' jusqu\'au ' + fmtMs(s.ends_ms))
              : s.starts_ms > now
                ? h('span', null, h('span', { className: 'al-chip chip-pend' }, 'à venir'), ' ' + fmtMs(s.starts_ms))
                : h('span', null, h('span', { className: 'al-chip chip-bms' }, 'terminé'), ' le ' + fmtMs(s.ends_ms))),
            h('td', null, s.active ? (s.matches.length ? s.matches.join(' ; ') : 'aucune alerte déclenchée') : '—'),
            h('td', { className: 'al-note' }, s.comment || '—'),
            h('td', null, s.active ? h('button', { type: 'button', className: 'al-btn', disabled: busy, onClick: () => expire(s) }, 'Lever') : null))))));
      }
      const allRules = p.rules.map(r => [r.id, r.id]);
      const setF = change => setForm(f => Object.assign({}, f, change));
      const silCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, 'Silences'),
        silBody,
        sil.list != null && sil.error ? h('div', { className: 'al-msg warn', style: { marginTop: '0.6rem' } }, 'Rafraîchissement impossible (' + sil.error + ').') : null,
        h('h4', null, 'Nouveau silence'),
        h('div', { className: 'al-formgrid' },
          field('al-s-rule', 'Règle', select('al-s-rule', form.rule, v => setF({ rule: v }), [['', '(toutes)']].concat(allRules))),
          field('al-s-bms', 'BMS', select('al-s-bms', form.bms, v => setF({ bms: v }), [['', '(tous)']].concat((bmsIds || []).map(b => [b, b])))),
          field('al-s-sev', 'Gravité', select('al-s-sev', form.sev, v => setF({ sev: v }), [['', '(toutes)'], ['critical', 'critique'], ['warning', 'avertissement']])),
          field('al-s-dur', 'Durée', select('al-s-dur', form.dur, v => setF({ dur: v }), DURATIONS.map(x => [String(x[0]), x[1]])))),
        field('al-s-extra', 'Autres filtres (optionnel, un par ligne)', area('al-s-extra', form.extra, v => setF({ extra: v }), { rows: 2, placeholder: 'origin="promql"' })),
        field('al-s-comment', 'Commentaire', h('input', {
          id: 'al-s-comment', type: 'text', className: 'al-input', value: form.comment, maxLength: 200, placeholder: 'ex. maintenance du pack 0x02',
          onChange: e => setF({ comment: e.target.value }),
        })),
        h('div', { className: 'al-summary' }, 'Filtres : ', formMatchers.length ? mono(formMatchers.join(', ')) : 'aucun (choisir au moins une règle, un BMS, une gravité ou un filtre)'),
        formErr.length ? h('ul', { className: 'al-msg err al-errlist', style: { marginTop: '0.6rem' } }, formErr.map((e, i) => h('li', { key: i }, e))) : null,
        h('button', { type: 'button', className: 'al-btn primary', style: { marginTop: '0.6rem' }, disabled: busy || !formMatchers.length, onClick: submitForm }, 'Créer le silence'),
        h('p', { className: 'al-hint' }, 'Effet immédiat sur Telegram et MQTT ; le journal et la série alerts_firing restent écrits. Les silences ne font pas partie des versions des règles.'));

      // ── Décisions ───────────────────────────────────────────────────────────
      let decBody;
      if (!rs) decBody = hint(p.rsErr ? 'Indisponible : ' + p.rsErr : 'Chargement…');
      else {
        decBody = h('div', null,
          rs.groups.length ? h('div', { style: { overflowX: 'auto', marginBottom: '0.75rem' } }, h('table', { className: 'al-table' },
            h('thead', null, h('tr', null, ['Groupe en attente', 'Route', 'Notifications', 'Envoi'].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
            h('tbody', null, rs.groups.map((x, i) => h('tr', { key: i },
              h('td', { className: 'al-mono' }, x.group || '(un seul groupe)'),
              h('td', null, x.route),
              h('td', null, x.notes),
              h('td', { style: { whiteSpace: 'nowrap' } }, fmtMs(x.due_ms))))))) : null,
          rs.decisions.length
            ? h('div', { style: { overflowX: 'auto' } }, h('table', { className: 'al-table' },
              h('thead', null, h('tr', null, ['Heure', 'Alerte', 'Type', 'Décision'].map((c, i) => h('th', { scope: 'col', key: i }, c)))),
              h('tbody', null, rs.decisions.slice(0, 50).map((x, i) => h('tr', { key: i },
                h('td', { style: { whiteSpace: 'nowrap' } }, fmtMs(x.at_ms)),
                h('td', { className: 'al-mono' }, alertText(x.rule, x.instance)),
                h('td', null, KIND[x.kind] || x.kind),
                h('td', null, x.outcome))))))
            : hint('Aucune notification depuis le démarrage du service.'));
      }
      const decCard = h('section', { className: 'bms-card al-card' },
        h('h3', null, 'Décisions du routage'),
        decBody,
        h('p', { className: 'al-hint' }, 'Les 200 dernières, en mémoire depuis le démarrage du service (le journal du service les garde aussi).'));

      return h(React.Fragment, null,
        card,
        h('div', { className: 'al-cards' }, propsCard, tester),
        h('div', { className: 'al-cards' }, firingCard),
        h('div', { className: 'al-cards' }, silCard),
        h('div', { className: 'al-cards' }, decCard));
    }

    return { toDraft, out, canon, summary, mapError, RoutingView };
  };
})();
