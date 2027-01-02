// Banc de test local de la page Matter : page rendue + API /api/v1/matter simulée en mémoire.
// Aucune requête vers le Pi5 : appareils, OTBR et identifiants sont fictifs.
import http from 'node:http';
import fs from 'node:fs';

const [, , htmlPath] = process.argv;
const PORT = Number(process.env.PORT || 8098);
// LIVE=http://127.0.0.1:18091 : API de la passerelle réelle par un tunnel SSH (lecture seule).
const LIVE = process.env.LIVE || '';
const now = () => Math.floor(Date.now() / 1000);
const posts = [];
let state;

const neighbor = (ext, rloc16, child, lqi = 3, rssi = -58) =>
  ({ ext_address: ext, rloc16, lqi, avg_rssi: rssi, last_rssi: rssi, rx_on_when_idle: !child, full_thread_device: !child, is_child: child, age_s: 3 });
const thread = (role, rloc16, ext, neighbors) =>
  ({ role, channel: 15, partition_id: 42, leader_router_id: 7, ext_address: ext, rloc16, neighbors });
const node = (id, label, kind, values, extra = {}) => ({
  node_id: id, label, kind, kinds: [kind], vendor_id: 0xFFF1, product_id: 0x8000 + id,
  info: { vendor: 'Fabricant fictif', product: `Produit ${kind}`, sw: '1.0.0' },
  available: true, link: 'subscribed', sleepy: false, last_report: now() - 4, max_interval_s: 60,
  resubscriptions: 0, error: null, values, last_events: {}, thread: null, control: false, actions: ['identify'], updated_at: now(), ...extra,
});

function reset() {
  posts.length = 0;
  state = {
    gateway: { status: 'online', status_at: null, stats: { version: '0.1.0', started_at: now() - 3600, uptime_s: 3600, nodes: 13, available: 12, control_enabled: true, control_allow: [1, 3, 9], control_auto: [], fabric_label: 'Pi5', otbr: 4,
      ble: { enabled: true, adapter: 'hci1' }, commissioning: null, at: now() } },
    nodes: [
      node(1, 'Lampe salon', 'light', { on: true, onoff_ep: 1, level: 127, brightness_pct: 50, level_ep: 1, color_temp_mireds: 370, color_temp_k: 2703, ct_min_mireds: 250, ct_max_mireds: 454,
        color_ep: 1, color_modes: ['xy', 'ct'], color_mode: 'ct' },
        { control: true, thread: thread('router', 0x1c00, '00000000000000a1', [neighbor('00000000000000b5', 0x1c01, true), neighbor('00000000000000b7', 0x1c02, true, 2, -80), neighbor('00000000000000f2', 0x0800, false)]) }),
      node(2, 'Lampe chambre', 'light', { on: false, onoff_ep: 1, level: 20, brightness_pct: 8, level_ep: 1 },
        { thread: thread('router', 0x2000, '00000000000000a2', [neighbor('00000000000000f3', 0x0c00, false)]) }),
      node(3, 'Prise lave-linge', 'plug', { on: true, onoff_ep: 1, power_w: 512.3, voltage_v: 231.4, current_a: 2.215, energy_kwh: 123.456 },
        { control: true, thread: thread('leader', 0x1800, '00000000000000a3', [neighbor('00000000000000b4', 0x1801, true, 1, -91)]) }),
      node(4, 'Télécommande', 'switch', { switches: [{ ep: 1, positions: 2, position: 0 }, { ep: 2, positions: 2, position: 0 }, { ep: 3, positions: 2, position: 0 }], battery_pct: 90 },
        { sleepy: true, thread: thread('sleepy_end_device', 0x1801, '00000000000000b4', [neighbor('00000000000000a3', 0x1800, false, 1, -91)]) }),
      node(5, 'Détecteur couloir', 'occupancy', { occupied: true, illuminance_lx: 35.5, battery_pct: 85 },
        { kinds: ['occupancy', 'illuminance'], sleepy: true, thread: thread('sleepy_end_device', 0x1c01, '00000000000000b5', [neighbor('00000000000000a1', 0x1c00, false)]) }),
      node(6, 'Station météo', 'climate', { temperature_c: 21.34, humidity_pct: 45.7, pressure_hpa: 1013 },
        { thread: thread('end_device', 0x2001, '00000000000000b6', [neighbor('00000000000000a2', 0x2000, false)]) }),
      node(7, 'Porte entrée', 'contact', { contact_closed: false, battery_pct: 100 },
        { sleepy: true, thread: thread('sleepy_end_device', 0x1c02, '00000000000000b7', [neighbor('00000000000000a1', 0x1c00, false, 2, -80)]) }),
      node(8, 'Prise cuisine', 'plug', {}, { available: false, link: 'failed', error: 'abonnement impossible : délai de réponse dépassé', last_report: null }),
      // Appareil à plusieurs types (comme le Thingy:53) : une carte dans chaque onglet concerné.
      node(9, 'Multicapteur entrée', 'light', { on: false, onoff_ep: 4, level: 254, brightness_pct: 100, level_ep: 4, switches: [{ ep: 5, positions: 3, position: 0 }],
        occupied: false, illuminance_lx: 980, temperature_c: 17.84, humidity_pct: 61.1, pressure_hpa: 1001, battery_pct: 95 },
        { kinds: ['light', 'switch', 'occupancy', 'climate', 'illuminance'], control: true, thread: thread('end_device', 0x2002, '00000000000000b9', [neighbor('00000000000000a2', 0x2000, false)]) }),
      // Molette IKEA BILRESA (produit 0x8000) : 9 touches, 3 canaux.
      node(10, 'Molette salon', 'switch', { switches: Array.from({ length: 9 }, (_, i) => ({ ep: i + 1, positions: 2, position: 0 })), battery_pct: 74 },
        { vendor_id: 0x117C, product_id: 0x8000, sleepy: true, thread: thread('sleepy_end_device', 0x1c03, '00000000000000ba', [neighbor('00000000000000a1', 0x1c00, false)]) }),
      // Détecteurs : fumée et monoxyde de carbone, fuite, qualité de l'air (avec sa température).
      node(21, 'Fumée cuisine', 'alarm', { smoke: false, co: true, testing: false, device_fault: false, end_of_life: false, alarm_state: 'co', co_ppm: 84.5, battery_pct: 96 }, { sleepy: true }),
      node(22, 'Fuite lave-linge', 'leak', { leak: false, battery_pct: 88 }, { sleepy: true }),
      node(23, 'Air chambre', 'air', { air_quality: 'moderate', co2_ppm: 1234, pm25_ugm3: 7.3, temperature_c: 23.4, humidity_pct: 48 }, { kinds: ['air', 'climate'] }),
    ],
    otbr: [
      { name: 'otbr-1', host: '192.0.2.12', location: 'RDC', checked_at: now() - 5, last_ok: now() - 7200, online: false, error: 'pas de réponse en 5 s' },
      ...[2, 3, 4].map(i => ({ name: `otbr-${i}`, host: `192.0.2.1${i}`, location: ['', '', 'Étage', 'Garage', 'Atelier'][i], checked_at: now() - 5, last_ok: now() - 5, online: true,
        state: 3, role: 'router', network_name: 'Essai', ext_address: `00000000000000f${i}`, rloc16: [0, 0, 0x0800, 0x0c00, 0x1000][i], partition_id: 42, leader_router_id: 7, num_routers: 6 })),
    ],
    events: [],
  };
}
reset();

// Teinte/saturation -> CIE xy, comme color_hs_to_xy de Home Assistant (et la passerelle).
function hsToXy(h, s) {
  const hh = (h % 360) / 60, c = s / 100, i = Math.floor(hh), f = hh - i;
  const p = 1 - c, q = 1 - c * f, t = 1 - c * (1 - f);
  const rgb = [[1, t, p], [q, 1, p], [p, 1, t], [p, q, 1], [t, p, 1], [1, p, q]][i % 6];
  const [R, G, B] = rgb.map(x => x > 0.04045 ? Math.pow((x + 0.055) / 1.055, 2.4) : x / 12.92);
  const X = R * 0.664511 + G * 0.154324 + B * 0.162028, Y = R * 0.283881 + G * 0.668433 + B * 0.047685, Z = R * 0.000088 + G * 0.072310 + B * 0.986039;
  const sum = X + Y + Z || 1;
  return [Math.round(X / sum * 1e4) / 1e4, Math.round(Y / sum * 1e4) / 1e4];
}

// Historique simulé, relatif à l'heure courante : quelques changements d'état, une coupure de
// liaison (porte entrée), des mesures toutes les 15 min et des appuis (télécommande).
function history(n, hours) {
  const to = Date.now(), from = to - hours * 3600e3, series = {}, presses = [];
  const ago = m => to - m * 60e3;
  const put = (f, start, pts) => {
    const before = pts.filter(q => q[0] < from);
    series[f] = { start: before.length ? before[before.length - 1][1] : start, points: pts.filter(q => q[0] >= from) };
  };
  const v = n.values;
  for (const f of ['on', 'occupied', 'contact_closed']) {
    if (typeof v[f] !== 'boolean') continue;
    const mins = [3000, 1500, 600, 300, 240, 90, 6], cur = v[f] ? 1 : 0;
    const pts = mins.map((m, i) => [ago(m), (mins.length - 1 - i) % 2 === 0 ? cur : 1 - cur]);
    put(f, 1 - pts[0][1], pts);
  }
  put('available', 1, n.node_id === 7 ? [[ago(200), 0], [ago(180), 1]] : n.available ? [] : [[ago(700), 0]]);
  for (const f of ['brightness_pct', 'temperature_c', 'humidity_pct', 'pressure_hpa', 'illuminance_lx', 'power_w']) {
    if (typeof v[f] !== 'number') continue;
    const at = t => Math.round(v[f] * (1 + 0.06 * Math.sin(t / 3.6e6 / 3)) * 100) / 100;
    const pts = [];
    for (let t = Math.ceil(from / 9e5) * 9e5; t <= to; t += 9e5) pts.push([t, at(t)]);
    series[f] = { start: at(from - 9e5), points: pts };
  }
  if (n.node_id === 4) presses.push([ago(50), { ep: 2, event: 'short_release', presses: 1 }], [ago(20), { ep: 1, event: 'multi_press_complete', presses: 2 }]);
  if (n.node_id === 10) presses.push([ago(40), { ep: 2, event: 'multi_press_ongoing', presses: 2 }], [ago(39), { ep: 2, event: 'multi_press_complete', presses: 3 }], [ago(10), { ep: 9, event: 'long_press', presses: null }]);
  return { ok: true, days: 10, node_id: n.node_id, from, to, series, presses: presses.filter(q => q[0] >= from) };
}

const body = req => new Promise(res => { let b = ''; req.on('data', c => { b += c; }); req.on('end', () => { try { res(JSON.parse(b || '{}')); } catch (_) { res(null); } }); });
const send = (res, status, obj) => { res.writeHead(status, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(obj)); };

http.createServer(async (req, res) => {
  const url = new URL(req.url, 'http://x');
  const p = url.pathname;
  if (req.method === 'GET' && (p === '/' || p === '/dashboard/matter')) {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    return res.end(fs.readFileSync(htmlPath));
  }
  // Habillage et menu communs, lus dans le dépôt.
  if (req.method === 'GET' && p.startsWith('/socle/')) {
    const f = new URL('../../crates/socle/interface/' + p.split('/').pop(), import.meta.url);
    if (!fs.existsSync(f)) { res.writeHead(404); return res.end(); }
    res.writeHead(200, { 'Content-Type': { css: 'text/css', js: 'text/javascript', svg: 'image/svg+xml', woff2: 'font/woff2' }[p.split('.').pop()] });
    return res.end(fs.readFileSync(f));
  }
  if (p === '/__reset') { reset(); return send(res, 200, { ok: true }); }
  if (p === '/__posts') return send(res, 200, posts);
  if (p === '/__press') {
    const id = Number(url.searchParams.get('node')), ep = Number(url.searchParams.get('ep'));
    const n = state.nodes.find(x => x.node_id === id);
    const e = { node_id: id, endpoint: ep, event: url.searchParams.get('event') || 'short_release', position: 0, presses: Number(url.searchParams.get('presses') || 1), at: now(), label: n.label };
    n.last_events[String(ep)] = e;
    state.events.unshift({ ...e, received_at: new Date().toISOString() });
    return send(res, 200, { ok: true });
  }
  if (p === '/__gateway') { state.gateway.status = url.searchParams.get('status'); return send(res, 200, { ok: true }); }
  if (LIVE && p.startsWith('/api/')) {
    // Mode réel : données de la passerelle du Pi5 (tunnel SSH), écritures refusées.
    if (req.method !== 'GET' || p !== '/api/v1/matter') return send(res, 403, { ok: false, error: 'banc en lecture seule (mode réel)' });
    try {
      const [nodes, otbr] = await Promise.all(['/api/nodes', '/api/otbr'].map(u => fetch(LIVE + u).then(r => r.json())));
      return send(res, 200, { now: new Date().toISOString(), gateway: { status: 'online', status_at: null, stats: { version: 'réel', nodes: nodes.length, available: nodes.filter(n => n.available).length, control_enabled: false, control_allow: [], fabric_label: 'Pi5' } }, nodes, otbr, events: [] });
    } catch (e) { return send(res, 502, { ok: false, error: 'passerelle injoignable : ' + e.message }); }
  }
  if (req.method === 'GET' && p === '/api/v1/matter') {
    const n3 = state.nodes.find(x => x.node_id === 3);
    if (n3) n3.values.power_w = Math.round((500 + Math.random() * 30) * 10) / 10;
    return send(res, 200, { now: new Date().toISOString(), ...state });
  }
  const hm = /^\/api\/v1\/matter\/nodes\/(\d+)\/history$/.exec(p);
  if (req.method === 'GET' && hm) {
    const n = state.nodes.find(x => x.node_id === Number(hm[1]));
    if (!n) return send(res, 404, { ok: false, error: 'nœud inconnu' });
    return send(res, 200, history(n, Math.min(240, Math.max(0.1, Number(url.searchParams.get('hours') || 24)))));
  }
  if (req.method !== 'POST' || !p.startsWith('/api/v1/matter/')) return send(res, 404, { ok: false, error: 'introuvable' });

  const b = await body(req);
  posts.push({ path: p, body: b });
  if (b === null) return send(res, 400, { ok: false, error: 'JSON invalide' });
  if (p === '/api/v1/matter/commission') {
    if (typeof b.code !== 'string') return send(res, 400, { ok: false, error: "code d'appairage manquant" });
    if (b.code === 'MT:BAD') return send(res, 400, { ok: false, error: "code d'appairage invalide" });
    // Comme la passerelle : étapes publiées dans gateway/stats → commissioning (src/steps.rs).
    // « MT:LENT » : par IP, plus long que l'attente HTTP (réponse « pending »). « MT:ANNONCE » :
    // appareil jamais visible sur le réseau, second essai puis conseil de remise à zéro.
    // « MT:RIEN » : aucune annonce.
    const st = state.gateway.stats, slow = b.code === 'MT:LENT', never = b.code === 'MT:ANNONCE', none = b.code === 'MT:RIEN', ble = !slow && !none;
    const LABELS = { search: "Recherche de l'appareil", dataset: 'Lecture des réglages du réseau Thread', link: 'Connexion et vérification du code',
      identity: "Vérification de l'identité de l'appareil", access: 'Accès donné au Pi5', network: "Connexion de l'appareil au réseau Thread",
      announce: 'Appareil visible sur le réseau', finish: 'Session sécurisée et fin' };
    const since = Date.now() / 1000;
    let attempt = 1, note = null, steps = [];
    const reset = ids => { steps = ids.map(id => ({ id, label: LABELS[id], state: 'pending', detail: null, from: null, to: null })); };
    const BLE_STEPS = Object.keys(LABELS), IP_STEPS = BLE_STEPS.filter(x => x !== 'dataset' && x !== 'network');
    const publish = extra => { st.commissioning = { running: false, attempt, since, at: now(), steps: structuredClone(steps), note, advice: [], ...extra }; };
    const phase = (id, detail = null, to = 'running', extra = {}) => {
      const i = steps.findIndex(s => s.id === id), t = now();
      steps.slice(0, i).forEach(s => { s.state = 'done'; s.from ??= t; s.to ??= t; });
      Object.assign(steps[i], { state: to, detail: detail ?? steps[i].detail, from: steps[i].from ?? t, to: to === 'running' ? null : t });
      publish({ running: to === 'running', step: id, message: LABELS[id], ...extra });
    };
    let id = 1; while (state.nodes.some(n => n.node_id === id)) id++;
    const finish = () => {
      state.nodes.push(node(id, b.label || `Nœud ${id}`, ble ? 'plug' : 'light', ble ? { on: false, onoff_ep: 1 } : { on: false, onoff_ep: 1, level: 254, brightness_pct: 100, level_ep: 1 },
        { control: true, vendor_id: 0xFFF1, product_id: 0x8010 }));
      { st.control_allow = [...st.control_allow, id]; st.control_auto = [...st.control_auto, id]; }
      const r = { ok: true, node_id: id, vendor_id: 0xFFF1, product_id: 0x8010, method: ble ? 'ble' : 'ip', control: true };
      phase('finish', null, 'done', { ok: true, node_id: id, method: r.method, control: r.control, message: `nœud ${id} mis en service` });
      return r;
    };
    const sleep = ms => new Promise(r => setTimeout(r, ms));
    if (slow) {
      reset(IP_STEPS);
      phase('search', "pas d'annonce Bluetooth : recherche sur le réseau");
      setTimeout(finish, 7000);
      await sleep(1000);
      return send(res, 200, { ok: true, pending: true, message: "mise en service toujours en cours : le résultat s'affichera sur la page" });
    }
    if (none) {
      reset(IP_STEPS);
      phase('search', 'aucune annonce, ni en Bluetooth ni sur le réseau', 'failed', { ok: false, message: 'arrêt', technical: 'discovery',
        advice: ["Appareil neuf ou remis à zéro : le débrancher puis le rebrancher près du Pi5 (ou retirer la pile 10 s), et relancer aussitôt : il ne s'annonce que quelques minutes.",
          "Appareil déjà dans Home Assistant ou dans la Maison d'Apple : y ouvrir le partage et saisir le code affiché alors, pas celui de l'étiquette.",
          "Si rien n'y fait, le remettre à zéro (voir sa notice) : il quitte alors toutes les autres applications."] });
      return send(res, 502, { ok: false, error: 'échec de la mise en service par IP : discovery' });
    }
    reset(BLE_STEPS);
    phase('search');
    await sleep(3500);
    phase('dataset', 'lus sur otbr-3');
    phase('link');
    if (never) {
      const stop = () => phase('announce', 'connecté à Thread, mais jamais visible sur le réseau en 60 s', 'failed', { ok: false, message: 'arrêt',
        technical: 'driver: commissioning: CASE session establishment failed',
        advice: ["Remettre l'appareil à zéro, puis relancer avec le même code. Capteur IKEA TIMMERFLOTTE : appuyer 10 s sur le bouton intérieur, à côté de °C/°F, jusqu'à la fin du compte à rebours.",
          "Si l'échec se répète après la remise à zéro : regarder l'onglet OTBR (routeurs Thread) et noter l'heure de l'essai."] });
      phase('announce');
      stop();
      attempt = 2; note = 'Premier essai arrêté à « Appareil visible sur le réseau » : second essai automatique.';
      reset(BLE_STEPS);
      phase('search');
      await sleep(3500);
      phase('announce');
      await sleep(3500);
      stop();
      return send(res, 502, { ok: false, error: 'échec de la mise en service Bluetooth : CASE session establishment failed' });
    }
    await sleep(3500);
    return send(res, 200, finish());
  }
  const m = /^\/api\/v1\/matter\/nodes\/(\d+)\/(\w+)$/.exec(p);
  const n = m && state.nodes.find(x => x.node_id === Number(m[1]));
  if (!n) return send(res, 404, { ok: false, error: 'nœud inconnu' });
  switch (m[2]) {
    case 'command': {
      if (!n.control) return send(res, 403, { ok: false, error: 'commandes non autorisées pour cet appareil' });
      setTimeout(() => {
        const v = n.values;
        if (b.action === 'on') v.on = true;
        else if (b.action === 'off') v.on = false;
        else if (b.action === 'toggle') v.on = !v.on;
        else if (b.action === 'brightness') { v.on = true; v.brightness_pct = b.value; v.level = Math.round(b.value * 254 / 100); }
        else if (b.action === 'color_temp') { v.color_temp_k = b.value; v.color_temp_mireds = Math.round(1e6 / b.value); v.color_mode = 'ct'; }
        else if (b.action === 'color') { [v.color_x, v.color_y] = hsToXy(b.hue, b.saturation); v.color_mode = 'xy'; }
      }, 400);
      return send(res, 200, { ok: true });
    }
    case 'control': {
      n.control = b.allowed === true;
      const st = state.gateway.stats; st.control_allow = state.nodes.filter(x => x.control).map(x => x.node_id);
      return send(res, 200, { ok: true, control: n.control });
    }
    case 'label': n.label = String(b.label || '').trim(); return send(res, 200, { ok: true });
    case 'resubscribe': return send(res, 200, { ok: true, subscriptions: 1 });
    case 'ping': {
      // Adresses de documentation ; un appareil endormi ne répond pas pendant le ping.
      await new Promise(r => setTimeout(r, 600));
      const address = `fd00:db8:2::${n.node_id.toString(16)}`;
      const base = { ok: true, address, routed: true, sleepy: !!n.sleepy, sent: 4, addresses: [`fd00:db8:1::ff:fe00:${n.node_id}`, address] };
      return send(res, 200, n.sleepy ? { ...base, received: 0, rtt_ms: null } : { ...base, received: 4, rtt_ms: { min: 41.2, avg: 52.7, max: 68.9 } });
    }
    case 'remove':
      if (!b.confirm) return send(res, 400, { ok: false, error: 'confirmation requise (confirm: true)' });
      state.nodes = state.nodes.filter(x => x !== n);
      return send(res, 200, { ok: true, removed_on_device: !b.force });
    default: return send(res, 404, { ok: false, error: 'action inconnue' });
  }
}).listen(PORT, '127.0.0.1', () => console.log(`banc Matter sur http://127.0.0.1:${PORT}/dashboard/matter`));
