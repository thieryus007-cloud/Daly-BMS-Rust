// Banc de test local de la page Alertes. GET en lecture relayés au Pi5 ; nouveaux
// points d'API simulés en mémoire ; tout autre POST refusé (jamais d'écriture en production).
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { compile, defaultRouting, inhibitedBy, normRouting, routingToml, select, silenceMatches, toApi, validateSilence } from './routing-mock.mjs';

const [, , htmlPath, vendorDir, PI5] = process.argv;
const PORT = Number(process.env.PORT || 8099);
const MOCK_QUERY = process.env.MOCK_QUERY === '1';
const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);

const RULE_KEYS = ['id', 'description', 'expr', 'above', 'below', 'clear', 'for_secs', 'severity', 'cooldown_secs'];
const mock = { versions: [], file: null, rules: null, notify: null, interval: null, natives: [], routing: defaultRouting(), silences: [], decisions: [] };
const posts = [];
// Alerte déclenchée simulée (aucune en production pendant les tests) : chemin, silence rapide.
const FAKE_FIRING = { rule: 'cell_imbalance', bms: '0x02', value: 72, since_ms: Date.now() - 20 * 60e3 };
function resetRouting() {
  mock.routing = defaultRouting();
  mock.silences = [];
  mock.decisions = [{ at_ms: FAKE_FIRING.since_ms, rule: FAKE_FIRING.rule, instance: { bms_id: FAKE_FIRING.bms }, kind: 'fired', outcome: 'defaut : envoyée vers telegram', routes: ['defaut'] }];
}
resetRouting();

function tomlStr(s) { return '"' + String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"'; }
function renderToml(f) {
  const out = ['# Règles PromQL enregistrées par l\'éditeur de la page Alertes.', '# Simulation du banc de test.', '', 'interval_secs = ' + f.interval_secs, 'notify = ' + f.notify];
  for (const r of f.rules) {
    out.push('', '[[rule]]', 'id = ' + tomlStr(r.id), 'description = ' + tomlStr(r.description), 'expr = ' + tomlStr(r.expr));
    for (const k of ['above', 'below', 'clear']) if (r[k] != null) out.push(k + ' = ' + r[k]);
    out.push('for_secs = ' + r.for_secs, 'severity = ' + tomlStr(r.severity), 'cooldown_secs = ' + r.cooldown_secs);
  }
  out.push(...routingToml(f.routing || defaultRouting()));
  return out.join('\n') + '\n';
}
function validate(f) {
  const e = [];
  if (!(f.interval_secs >= 5 && f.interval_secs <= 3600)) e.push(`interval_secs = ${f.interval_secs} hors de [5, 3600]`);
  const seen = new Set();
  for (const r of f.rules) {
    const id = r.id;
    if (!/^[a-z][a-z0-9_]*$/.test(id) || id.length > 64) e.push(`règle « ${id} » : identifiant invalide ([a-z][a-z0-9_]*, 64 car. max)`);
    if (mock.natives.includes(id)) e.push(`règle « ${id} » : identifiant réservé à une règle BMS native`);
    if (seen.has(id)) e.push(`règle « ${id} » : identifiant en double`);
    seen.add(id);
    if (r.severity !== 'warning' && r.severity !== 'critical') e.push(`règle « ${id} » : severity « ${r.severity} » (attendu warning ou critical)`);
    if (r.above != null && r.below != null) e.push(`règle « ${id} » : above et below sont exclusifs`);
    else if (r.above == null && r.below == null && r.clear != null) e.push(`règle « ${id} » : clear exige above ou below`);
    else if (r.above != null && r.clear != null && r.clear > r.above) e.push(`règle « ${id} » : clear (${r.clear}) doit être ≤ above (${r.above})`);
    else if (r.below != null && r.clear != null && r.clear < r.below) e.push(`règle « ${id} » : clear (${r.clear}) doit être ≥ below (${r.below})`);
    if (r.for_secs > 604800) e.push(`règle « ${id} » : for_secs > 604800`);
    const x = String(r.expr || '').trim();
    if (!x) e.push(`règle « ${id} » : expr invalide : expression vide`);
    else if ((x.match(/[{(]/g) || []).length !== (x.match(/[})]/g) || []).length) e.push(`règle « ${id} » : expr invalide : parenthèse ou accolade non fermée`);
  }
  const c = compile(f.routing || defaultRouting());
  if (c.errors) e.push(...c.errors);
  return e;
}
// Désérialisation stricte comme serde (deny_unknown_fields, types).
function parseRequest(body) {
  if (!body || typeof body !== 'object') return [null, ['requête : objet JSON attendu']];
  for (const k of Object.keys(body)) if (!['interval_secs', 'notify', 'rules', 'routing', 'note'].includes(k)) return [null, [`requête : unknown field \`${k}\``]];
  const [routing, rerr] = normRouting(body.routing);
  if (rerr) return [null, [rerr]];
  const f = { interval_secs: body.interval_secs ?? 15, notify: body.notify ?? false, rules: body.rules ?? [], routing };
  if (!Number.isInteger(f.interval_secs) || f.interval_secs < 0) return [null, ['requête : interval_secs entier attendu']];
  if (typeof f.notify !== 'boolean') return [null, ['requête : notify booléen attendu']];
  for (const r of f.rules) {
    for (const k of Object.keys(r)) if (!RULE_KEYS.includes(k)) return [null, [`requête : unknown field \`${k}\``]];
    if (typeof r.id !== 'string' || typeof r.expr !== 'string') return [null, ['requête : id/expr chaîne attendue']];
    for (const k of ['above', 'below', 'clear']) if (r[k] != null && typeof r[k] !== 'number') return [null, [`requête : ${k} nombre attendu`]];
    for (const k of ['for_secs', 'cooldown_secs']) if (r[k] != null && !(Number.isInteger(r[k]) && r[k] >= 0)) return [null, [`requête : ${k} entier ≥ 0 attendu`]];
    r.description ??= ''; r.severity ??= 'warning'; r.cooldown_secs ??= 900; r.for_secs ??= 0;
    r.above ??= null; r.below ??= null; r.clear ??= null;
  }
  return [{ file: f, note: typeof body.note === 'string' ? body.note : '' }, null];
}
function latest() { return mock.versions[mock.versions.length - 1]; }
function meta(v) { return { id: v.id, saved_at_ms: v.saved_at_ms, origin: v.origin, note: v.note, rules: v.rules }; }
function commit(origin, note, file) {
  const toml = renderToml(file);
  const last = latest();
  if (last && last.toml === toml) return last;
  const v = { id: (last ? last.id : 0) + 1, saved_at_ms: Date.now(), origin, note: note.slice(0, 200), rules: file.rules.length, toml, file: structuredClone(file) };
  mock.versions.push(v);
  mock.rules = structuredClone(file.rules);
  mock.notify = file.notify;
  mock.interval = file.interval_secs;
  mock.routing = structuredClone(file.routing || defaultRouting());
  return v;
}

async function pi5(url, init) {
  const r = await fetch(PI5 + url, Object.assign({ signal: AbortSignal.timeout(8000) }, init || {}));
  const text = await r.text();
  return { status: r.status, text, type: r.headers.get('content-type') || 'application/json' };
}
async function realStatus() {
  const r = await pi5('/api/v1/alerts/rules');
  const s = JSON.parse(r.text);
  mock.natives = s.native.map(n => n.id);
  if (!mock.versions.length) {
    // Notifications éteintes au départ, quel que soit le réglage en service : le parcours les active.
    mock.file = { interval_secs: s.interval_secs, notify: false, rules: s.promql.map(p => Object.fromEntries(RULE_KEYS.map(k => [k, p[k] ?? null]))), routing: defaultRouting() };
    const v = commit('fichier', s.rules_file, mock.file);
    v.saved_at_ms = Date.now() - 3 * 3600e3;
  }
  const inst = new Map(s.promql.map(p => [p.id, p]));
  s.promql = mock.rules.map(r => Object.assign({}, r, { error: inst.get(r.id) ? inst.get(r.id).error : null, instances: inst.get(r.id) ? inst.get(r.id).instances : [] }));
  s.notify = mock.notify;
  s.interval_secs = mock.interval;
  s.version = meta(latest());
  s.routing = toApi(mock.routing);
  const fake = s.native.find(n => n.id === FAKE_FIRING.rule);
  if (fake && !fake.firing.includes(FAKE_FIRING.bms)) fake.firing.push(FAKE_FIRING.bms);
  return s;
}

// ── Routage simulé (GET /routing, silences, essai) ─────────────────────────────
function firingList(s) {
  const out = [];
  for (const n of s.native) {
    for (const a of n.firing) {
      const fake = n.id === FAKE_FIRING.rule && a === FAKE_FIRING.bms;
      out.push({ rule: n.id, description: n.description, severity: n.severity, origin: 'bms', labels: { bms_id: a }, since_ms: fake ? FAKE_FIRING.since_ms : Date.now(), value: fake ? FAKE_FIRING.value : 0, routable: true });
    }
  }
  for (const p of s.promql) {
    for (const i of p.instances || []) {
      if (i.phase !== 'firing') continue;
      const labels = Object.fromEntries(Object.entries(i.labels || {}).filter(([k]) => k !== '__name__'));
      out.push({ rule: p.id, description: p.description || p.id, severity: p.severity, origin: 'promql', labels, since_ms: i.since_ms || Date.now(), value: i.value ?? 0, routable: !!s.notify });
    }
  }
  return out;
}
const full = f => Object.assign({}, f.labels, { rule: f.rule, severity: f.severity, origin: f.origin });
const activeSilences = () => { const now = Date.now(); return mock.silences.filter(x => x.starts_ms <= now && now < x.ends_ms); };
async function routingStatus() {
  const s = await realStatus();
  const c = compile(mock.routing);
  const fire = firingList(s);
  const fl = fire.map(full);
  const act = activeSilences();
  return {
    config: toApi(mock.routing), version: s.version, telegram: s.telegram, mqtt: true, mqtt_topic: 'santuario/alerts/<règle>',
    promql_routed: !!s.notify, silences_active: act.length,
    firing: fire.map(f => {
      const l = full(f);
      const sb = act.find(x => silenceMatches(x, l));
      return Object.assign({}, f, { silenced_by: sb ? sb.id : null, inhibited_by: inhibitedBy(c, l, fl), held: null, routes: select(c, l) });
    }),
    groups: [], decisions: mock.decisions,
  };
}
async function silencesList() {
  const fire = firingList(await realStatus());
  const now = Date.now();
  return mock.silences.filter(x => x.ends_ms > now - 7 * 864e5).sort((a, b) => b.id - a.id).map(x => {
    const active = x.starts_ms <= now && now < x.ends_ms;
    const matches = active ? fire.filter(f => silenceMatches(x, full(f))).map(f => f.rule + ' ' + Object.entries(f.labels).map(([k, v]) => k + '=' + v).join(' ')) : [];
    return Object.assign({}, x, { active, matches });
  });
}

// Valeurs simulées quand le metrics-store du Pi5 est indisponible.
const FAKE = { bms_soc: 54.2, bms_voltage: 53.1, bms_max_cell_voltage: 3.352, bms_min_cell_voltage: 3.301, bms_cell_delta_mv: 14, bms_temp_max: 21.5, bms_temp_min: 19.8 };
function fakeQuery(q) {
  const m = /^\s*(-)?\s*([A-Za-z_:][A-Za-z0-9_:]*)\s*(?:\{(.*)\})?\s*$/.exec(q);
  if (!m) return { status: 'success', data: { resultType: 'vector', result: [] } };
  const name = m[2];
  let rows;
  if (name === 'venus_shunt_current_a') rows = [[{}, -12.4]];
  else if (FAKE[name] != null) rows = ['1', '2', '3'].map((id, i) => [{ bms_id: id }, FAKE[name] + i * (name === 'bms_cell_delta_mv' ? 60 : 0.01)]);
  else rows = [];
  const filt = m[3] ? Object.fromEntries([...m[3].matchAll(/(\w+)\s*=\s*"([^"]*)"/g)].map(x => [x[1], x[2]])) : {};
  rows = rows.filter(([l]) => Object.entries(filt).every(([k, v]) => l[k] === v));
  return { status: 'success', data: { resultType: 'vector', result: rows.map(([l, v]) => ({ metric: Object.assign({ __name__: name }, l), value: [Date.now() / 1000, String(m[1] ? -v : v)] })) } };
}

function send(res, code, body, type) {
  res.writeHead(code, { 'content-type': type || 'application/json; charset=utf-8', 'cache-control': 'no-store' });
  res.end(typeof body === 'string' || Buffer.isBuffer(body) ? body : JSON.stringify(body));
}
async function readBody(req) {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  return Buffer.concat(chunks).toString('utf-8');
}

http.createServer(async (req, res) => {
  const u = new URL(req.url, 'http://x');
  const p = u.pathname;
  try {
    if (req.method === 'GET' && p === '/dashboard/alerts') return send(res, 200, fs.readFileSync(htmlPath), 'text/html; charset=utf-8');
    if (req.method === 'GET' && p.startsWith('/static/vendor/')) {
      const f = path.join(vendorDir, path.basename(p));
      if (!fs.existsSync(f)) return send(res, 404, 'introuvable', 'text/plain');
      return send(res, 200, fs.readFileSync(f), p.endsWith('.css') ? 'text/css' : 'text/javascript');
    }
    // Habillage et menu communs, lus dans le dépôt.
    if (req.method === 'GET' && p.startsWith('/socle/')) {
      const f = new URL('../../crates/socle/interface/' + p.split('/').pop(), import.meta.url);
      if (!fs.existsSync(f)) { res.writeHead(404); return res.end(); }
      res.writeHead(200, { 'Content-Type': { css: 'text/css', js: 'text/javascript', svg: 'image/svg+xml', woff2: 'font/woff2' }[p.split('.').pop()] });
      return res.end(fs.readFileSync(f));
    }
    if (p === '/__posts') return send(res, 200, posts);
    if (p === '/__reset') { mock.versions = []; mock.rules = null; posts.length = 0; resetRouting(); return send(res, 200, { ok: true }); }
    if (req.method === 'GET' && p === '/api/v1/alerts/routing') return send(res, 200, await routingStatus());
    if (req.method === 'GET' && p === '/api/v1/alerts/silences') return send(res, 200, { silences: await silencesList() });
    if (req.method === 'GET' && p === '/api/v1/alerts/rules') return send(res, 200, await realStatus());
    if (req.method === 'GET' && p === '/api/v1/alerts/rules/versions') {
      const lim = Math.min(200, Math.max(1, Number(u.searchParams.get('limit') || 50)));
      return send(res, 200, { versions: mock.versions.slice().reverse().slice(0, lim).map(meta) });
    }
    let m = /^\/api\/v1\/alerts\/rules\/versions\/(\d+)$/.exec(p);
    if (req.method === 'GET' && m) {
      const v = mock.versions.find(x => x.id === Number(m[1]));
      return v ? send(res, 200, { version: meta(v), toml: v.toml }) : send(res, 404, 'version introuvable', 'text/plain');
    }
    if (req.method === 'GET' && p === '/api/v1/query') {
      const q = u.searchParams.get('query');
      if (!MOCK_QUERY) {
        const r = await pi5(p + u.search);
        const d = JSON.parse(r.text);
        if (d.status === 'success') return send(res, r.status, r.text);
      }
      return send(res, 200, fakeQuery(q));
    }
    if (req.method === 'GET' && p === '/api/v1/label/__name__/values') {
      if (!MOCK_QUERY) {
        const r = await pi5(p);
        if (JSON.parse(r.text).status === 'success') return send(res, r.status, r.text);
      }
      return send(res, 200, { status: 'success', data: Object.keys(FAKE).concat(['venus_shunt_current_a', 'alerts_firing']) });
    }
    if (req.method === 'GET' && p.startsWith('/api/')) {
      const r = await pi5(p + u.search);
      return send(res, r.status, r.text, r.type);
    }
    if (req.method === 'POST') {
      const text = await readBody(req);
      posts.push({ path: p, body: text });
      log('POST', p, text.slice(0, 160));
      if (p === '/api/v1/alerts/rules/validate' || p === '/api/v1/alerts/rules') {
        let body;
        try { body = JSON.parse(text); } catch (e) { return send(res, 400, 'Failed to parse the request body as JSON', 'text/plain'); }
        const [req2, perr] = parseRequest(body);
        const errors = perr || validate(req2.file);
        if (p.endsWith('/validate')) return send(res, 200, errors.length ? { ok: false, errors, toml: '' } : { ok: true, errors: [], toml: renderToml(req2.file) });
        if (errors.length) return send(res, 422, { ok: false, rules: 0, version: null, errors });
        const v = commit('editeur', req2.note, req2.file);
        return send(res, 200, { ok: true, rules: v.rules, version: meta(v), errors: [] });
      }
      if (p === '/api/v1/alerts/routing/preview') {
        let body;
        try { body = JSON.parse(text); } catch (e) { return send(res, 400, 'Failed to parse the request body as JSON', 'text/plain'); }
        const fail = errors => send(res, 200, { ok: false, errors });
        for (const k of Object.keys(body)) if (!['routing', 'labels'].includes(k)) return fail([`requête : unknown field \`${k}\``]);
        if (!body.labels || typeof body.labels !== 'object') return fail(['requête : missing field `labels`']);
        const [cfg, err] = body.routing !== undefined ? normRouting(body.routing) : [mock.routing, null];
        if (err) return fail([err]);
        const c = compile(cfg);
        if (c.errors) return fail(c.errors);
        const fl = firingList(await realStatus()).map(full);
        const sb = activeSilences().find(x => silenceMatches(x, body.labels));
        return send(res, 200, { ok: true, errors: [], silenced_by: sb ? sb.id : null, inhibited_by: inhibitedBy(c, body.labels, fl), routes: select(c, body.labels) });
      }
      if (p === '/api/v1/alerts/silences') {
        let body;
        try { body = JSON.parse(text); } catch (e) { return send(res, 400, 'Failed to parse the request body as JSON', 'text/plain'); }
        const fail = errors => send(res, 422, { ok: false, errors, silence: null });
        for (const k of Object.keys(body)) if (!['matchers', 'duration_secs', 'comment'].includes(k)) return fail([`requête : unknown field \`${k}\``]);
        if (!Array.isArray(body.matchers) || !Number.isInteger(body.duration_secs) || body.duration_secs < 0) return fail(['requête : matchers (liste) et duration_secs (entier) attendus']);
        const matchers = body.matchers.map(x => String(x).trim());
        const comment = String(body.comment ?? '').trim();
        const errors = validateSilence(matchers, body.duration_secs, comment);
        if (errors.length) return fail(errors);
        const now = Date.now();
        const sil = { id: mock.silences.reduce((n, x) => Math.max(n, x.id), 0) + 1, matchers, created_ms: now, starts_ms: now, ends_ms: now + body.duration_secs * 1000, comment };
        mock.silences.push(sil);
        return send(res, 200, { ok: true, errors: [], silence: sil });
      }
      m = /^\/api\/v1\/alerts\/silences\/(\d+)\/expire$/.exec(p);
      if (m) {
        const sil = mock.silences.find(x => x.id === Number(m[1]));
        if (!sil) return send(res, 404, `silence n°${m[1]} introuvable`, 'text/plain');
        const now = Date.now();
        const changed = sil.ends_ms > now;
        if (changed) sil.ends_ms = now;
        return send(res, 200, { ok: true, changed });
      }
      m = /^\/api\/v1\/alerts\/rules\/versions\/(\d+)\/restore$/.exec(p);
      if (m) {
        const old = mock.versions.find(x => x.id === Number(m[1]));
        if (!old) return send(res, 422, { ok: false, rules: 0, version: null, errors: [`version n°${m[1]} introuvable`] });
        const v = commit('restauration', `version n°${old.id}`, old.file);
        return send(res, 200, { ok: true, rules: v.rules, version: meta(v), errors: [] });
      }
      if (p === '/api/v1/alerts/rules/reload') {
        const v = commit('fichier', '/etc/daly-bms/alert-rules.toml', mock.file);
        return send(res, 200, { ok: true, rules: v.rules, version: meta(v), errors: [] });
      }
      return send(res, 403, { error: 'POST bloqué par le banc de test (aucune écriture en production)' });
    }
    return send(res, 404, 'introuvable', 'text/plain');
  } catch (e) {
    log('ERREUR', p, e.message);
    return send(res, 502, { status: 'error', error: 'banc : ' + e.message });
  }
}).listen(PORT, '127.0.0.1', () => log('banc sur http://127.0.0.1:' + PORT, 'Pi5', PI5, MOCK_QUERY ? '(valeurs simulées)' : ''));
