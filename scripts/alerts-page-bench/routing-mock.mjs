// Simulation du routage des notifications pour le banc : même logique et mêmes
// messages que crates/daly-bms-server/src/bridges/alert_routing.rs.
const HINT = 'attendu étiquette="valeur" (opérateurs =, !=, =~, !~)';
const LABEL = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;
const NAME = /^[a-z][a-z0-9_]{0,39}$/;
const RECEIVERS = ['telegram', 'mqtt'];
export const DEFAULT_ROUTE = 'defaut';

export function defaultRouting() { return { default_receivers: ['telegram'], route: [], inhibit: [] }; }

export function parseMatcher(text) {
  const s = String(text).trim();
  if (s.length > 256) return { error: 'filtre trop long (256 caractères au plus)' };
  const label = /^[A-Za-z0-9_]*/.exec(s)[0];
  if (!LABEL.test(label)) return { error: `filtre « ${s} » : ${HINT}` };
  let rest = s.slice(label.length).trimStart();
  const op = ['=~', '!~', '!=', '='].find(o => rest.startsWith(o));
  if (!op) return { error: `filtre « ${s} » : ${HINT}` };
  rest = rest.slice(op.length).trim();
  if (!(rest.length >= 2 && rest.startsWith('"') && rest.endsWith('"'))) return { error: `filtre « ${s} » : valeur entre guillemets doubles attendue` };
  const inner = rest.slice(1, -1);
  let value = '';
  for (let i = 0; i < inner.length; i++) {
    const c = inner[i];
    if (c === '\\' && (inner[i + 1] === '"' || inner[i + 1] === '\\')) { value += inner[++i]; continue; }
    if (c === '"') return { error: `filtre « ${s} » : guillemet non échappé dans la valeur` };
    value += c;
  }
  let re = null;
  if (op === '=~' || op === '!~') {
    try { re = new RegExp('^(?:' + value + ')$'); } catch (e) { return { error: `filtre « ${s} » : expression régulière invalide (${e.message})` }; }
  }
  return { m: { label, op, value, re } };
}
function matches(m, l) {
  const v = l[m.label] ?? '';
  if (m.op === '=') return v === m.value;
  if (m.op === '!=') return v !== m.value;
  if (m.op === '=~') return m.re.test(v);
  return !m.re.test(v);
}
const allMatch = (ms, l) => ms.every(m => matches(m, l));
function parseList(list, ctx, errors) {
  if (list.length > 20) errors.push(`${ctx} : 20 filtres au plus`);
  return list.map(t => {
    const r = parseMatcher(t);
    if (r.error) errors.push(`${ctx} : ${r.error}`);
    return r.m;
  }).filter(Boolean);
}
function checkReceivers(list, ctx, errors) {
  list.forEach((r, i) => {
    if (!RECEIVERS.includes(r)) errors.push(`${ctx} : récepteur « ${r} » inconnu (telegram ou mqtt)`);
    else if (list.slice(0, i).includes(r)) errors.push(`${ctx} : récepteur « ${r} » en double`);
  });
}
function checkLabels(list, what, ctx, errors) {
  if (list.length > 10) errors.push(`${ctx} : ${what} : 10 étiquettes au plus`);
  list.forEach((l, i) => {
    if (!LABEL.test(l)) errors.push(`${ctx} : ${what} : étiquette « ${l} » invalide`);
    else if (list.slice(0, i).includes(l)) errors.push(`${ctx} : ${what} : étiquette « ${l} » en double`);
  });
}

// Configuration compilée, ou { errors }.
export function compile(cfg) {
  const errors = [];
  checkReceivers(cfg.default_receivers, 'routage : default_receivers', errors);
  if (cfg.route.length > 50) errors.push('routage : 50 routes au plus');
  if (cfg.inhibit.length > 50) errors.push('routage : 50 inhibitions au plus');
  const routes = cfg.route.map((r, i) => {
    let ctx;
    if (NAME.test(r.name)) ctx = `route « ${r.name} »`;
    else { errors.push(`route n°${i + 1} : nom « ${r.name} » invalide ([a-z][a-z0-9_]*, 40 car. max)`); ctx = `route n°${i + 1}`; }
    if (r.name === DEFAULT_ROUTE) errors.push(`${ctx} : nom réservé à la route par défaut`);
    else if (cfg.route.slice(0, i).some(o => o.name === r.name)) errors.push(`${ctx} : nom en double`);
    const ms = parseList(r.matchers, ctx, errors);
    checkReceivers(r.receivers, ctx, errors);
    checkLabels(r.group_by, 'group_by', ctx, errors);
    if (r.group_wait_secs > 3600) errors.push(`${ctx} : group_wait_secs > 3600`);
    if (r.repeat_secs !== 0 && !(r.repeat_secs >= 300 && r.repeat_secs <= 604800)) {
      errors.push(`${ctx} : repeat_secs = ${r.repeat_secs} : 0 (aucun rappel) ou entre 300 et 604800`);
    }
    const spec = { name: r.name, receivers: r.receivers, group_by: r.group_by, group_wait_secs: r.group_wait_secs, repeat_secs: r.repeat_secs, send_resolved: r.send_resolved };
    return { spec, ms, cont: r.continue };
  });
  const inhibits = cfg.inhibit.map((x, i) => {
    const ctx = `inhibition n°${i + 1}`;
    if (!x.source.length || !x.target.length) errors.push(`${ctx} : source et target exigent au moins un filtre chacune`);
    const source = parseList(x.source, `${ctx} : source`, errors);
    const target = parseList(x.target, `${ctx} : target`, errors);
    checkLabels(x.equal, 'equal', ctx, errors);
    return { source, target, equal: x.equal };
  });
  if (errors.length) return { errors };
  const def = { name: DEFAULT_ROUTE, receivers: cfg.default_receivers, group_by: [], group_wait_secs: 0, repeat_secs: 0, send_resolved: true };
  return { routes, inhibits, def };
}
export function select(c, labels) {
  const out = [];
  for (const r of c.routes) {
    if (allMatch(r.ms, labels)) {
      out.push(r.spec);
      if (!r.cont) break;
    }
  }
  return out.length ? out : [c.def];
}
export function inhibitedBy(c, target, firing) {
  const same = (a, b) => JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort());
  const i = c.inhibits.findIndex(x => allMatch(x.target, target)
    && firing.some(s => !same(s, target) && allMatch(x.source, s) && x.equal.every(l => s[l] === target[l])));
  return i < 0 ? null : i + 1;
}

// Désérialisation stricte comme serde (deny_unknown_fields, valeurs par défaut).
export function normRouting(raw) {
  if (raw == null) return [defaultRouting(), null];
  const bad = msg => [null, 'requête : routing : ' + msg];
  const strs = v => Array.isArray(v) && v.every(x => typeof x === 'string');
  const uint = v => Number.isInteger(v) && v >= 0;
  if (typeof raw !== 'object' || Array.isArray(raw)) return bad('objet attendu');
  for (const k of Object.keys(raw)) if (!['default_receivers', 'route', 'inhibit'].includes(k)) return bad(`unknown field \`${k}\``);
  const cfg = { default_receivers: raw.default_receivers ?? ['telegram'], route: [], inhibit: [] };
  if (!strs(cfg.default_receivers)) return bad('default_receivers : liste de chaînes attendue');
  for (const r of raw.route ?? []) {
    for (const k of Object.keys(r)) if (!['name', 'matchers', 'receivers', 'group_by', 'group_wait_secs', 'repeat_secs', 'send_resolved', 'continue'].includes(k)) return bad(`unknown field \`${k}\``);
    if (typeof r.name !== 'string') return bad('missing field `name`');
    const x = {
      name: r.name, matchers: r.matchers ?? [], receivers: r.receivers ?? [], group_by: r.group_by ?? [],
      group_wait_secs: r.group_wait_secs ?? 0, repeat_secs: r.repeat_secs ?? 0, send_resolved: r.send_resolved ?? true, continue: r.continue ?? false,
    };
    if (!strs(x.matchers) || !strs(x.receivers) || !strs(x.group_by)) return bad('liste de chaînes attendue');
    if (!uint(x.group_wait_secs) || !uint(x.repeat_secs)) return bad('entier ≥ 0 attendu');
    if (typeof x.send_resolved !== 'boolean' || typeof x.continue !== 'boolean') return bad('booléen attendu');
    cfg.route.push(x);
  }
  for (const r of raw.inhibit ?? []) {
    for (const k of Object.keys(r)) if (!['source', 'target', 'equal'].includes(k)) return bad(`unknown field \`${k}\``);
    if (!strs(r.source) || !strs(r.target)) return bad('missing field `source` ou `target`');
    const x = { source: r.source, target: r.target, equal: r.equal ?? [] };
    if (!strs(x.equal)) return bad('equal : liste de chaînes attendue');
    cfg.inhibit.push(x);
  }
  return [cfg, null];
}
export function isDefault(cfg) {
  return cfg.route.length === 0 && cfg.inhibit.length === 0 && JSON.stringify(cfg.default_receivers) === '["telegram"]';
}
// Sérialisation comme serde (clés par défaut omises).
export function toApi(cfg) {
  const o = { default_receivers: cfg.default_receivers };
  if (cfg.route.length) {
    o.route = cfg.route.map(r => {
      const x = { name: r.name };
      if (r.matchers.length) x.matchers = r.matchers;
      x.receivers = r.receivers;
      if (r.group_by.length) x.group_by = r.group_by;
      if (r.group_wait_secs) x.group_wait_secs = r.group_wait_secs;
      if (r.repeat_secs) x.repeat_secs = r.repeat_secs;
      if (!r.send_resolved) x.send_resolved = false;
      if (r.continue) x.continue = true;
      return x;
    });
  }
  if (cfg.inhibit.length) o.inhibit = cfg.inhibit.map(x => (x.equal.length ? x : { source: x.source, target: x.target }));
  return o;
}
function tomlStr(s) { return '"' + String(s).replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"'; }
const tomlList = l => '[' + l.map(tomlStr).join(', ') + ']';
export function routingToml(cfg) {
  if (isDefault(cfg)) return [];
  const out = ['', '[routing]', 'default_receivers = ' + tomlList(cfg.default_receivers)];
  for (const [k, v] of Object.entries(toApi(cfg))) {
    if (k === 'route') {
      for (const r of v) {
        out.push('', '[[routing.route]]');
        for (const [rk, rv] of Object.entries(r)) out.push(rk + ' = ' + (Array.isArray(rv) ? tomlList(rv) : typeof rv === 'string' ? tomlStr(rv) : String(rv)));
      }
    } else if (k === 'inhibit') {
      for (const x of v) {
        out.push('', '[[routing.inhibit]]');
        for (const [xk, xv] of Object.entries(x)) out.push(xk + ' = ' + tomlList(xv));
      }
    }
  }
  return out;
}

// Silences.
export function validateSilence(matchers, secs, comment) {
  const errors = [];
  if (!matchers.length) errors.push('silence : au moins un filtre');
  const ms = parseList(matchers, 'silence', errors);
  if (!errors.length && ms.every(m => matches(m, {}))) errors.push('silence : au moins un filtre doit exiger une valeur (ex. bms_id="0x02")');
  if (!(secs >= 60 && secs <= 2592000)) errors.push('silence : durée entre 60 s et 2592000 s (30 jours)');
  if ([...comment].length > 200) errors.push('silence : commentaire de 200 caractères au plus');
  return errors;
}
export function silenceMatches(s, labels) {
  return s.matchers.map(t => parseMatcher(t).m).every(m => m && matches(m, labels));
}
