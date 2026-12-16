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
  resubscriptions: 0, error: null, values, last_events: {}, thread: null, control: false, updated_at: now(), ...extra,
});

function reset() {
  posts.length = 0;
  state = {
    gateway: { status: 'online', status_at: null, stats: { version: '0.1.0', started_at: now() - 3600, uptime_s: 3600, nodes: 9, available: 8, control_enabled: true, control_allow: [1, 3, 9], fabric_label: 'Pi5', otbr: 4, at: now() } },
    nodes: [
      node(1, 'Lampe salon', 'light', { on: true, onoff_ep: 1, level: 127, brightness_pct: 50, level_ep: 1, color_temp_mireds: 370, color_temp_k: 2703, ct_min_mireds: 250, ct_max_mireds: 454, color_ep: 1 },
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

const body = req => new Promise(res => { let b = ''; req.on('data', c => { b += c; }); req.on('end', () => { try { res(JSON.parse(b || '{}')); } catch (_) { res(null); } }); });
const send = (res, status, obj) => { res.writeHead(status, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(obj)); };

http.createServer(async (req, res) => {
  const url = new URL(req.url, 'http://x');
  const p = url.pathname;
  if (req.method === 'GET' && (p === '/' || p === '/dashboard/matter')) {
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    return res.end(fs.readFileSync(htmlPath));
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
  if (req.method !== 'POST' || !p.startsWith('/api/v1/matter/')) return send(res, 404, { ok: false, error: 'introuvable' });

  const b = await body(req);
  posts.push({ path: p, body: b });
  if (b === null) return send(res, 400, { ok: false, error: 'JSON invalide' });
  if (p === '/api/v1/matter/commission') {
    if (typeof b.code !== 'string') return send(res, 400, { ok: false, error: "code d'appairage manquant" });
    if (b.code === 'MT:BAD') return send(res, 400, { ok: false, error: "code d'appairage invalide" });
    await new Promise(r => setTimeout(r, 1200));
    const id = Math.max(...state.nodes.map(n => n.node_id)) + 1;
    state.nodes.push(node(id, b.label || `Nœud ${id}`, 'light', { on: false, onoff_ep: 1, level: 254, brightness_pct: 100, level_ep: 1 }));
    return send(res, 200, { ok: true, node_id: id, vendor_id: 0xFFF1, product_id: 0x8001 });
  }
  const m = /^\/api\/v1\/matter\/nodes\/(\d+)\/(\w+)$/.exec(p);
  const n = m && state.nodes.find(x => x.node_id === Number(m[1]));
  if (!n) return send(res, 404, { ok: false, error: 'nœud inconnu' });
  switch (m[2]) {
    case 'command': {
      if (!n.control) return send(res, 403, { ok: false, error: `nœud ${n.node_id} absent de [control] allow` });
      setTimeout(() => {
        const v = n.values;
        if (b.action === 'on') v.on = true;
        else if (b.action === 'off') v.on = false;
        else if (b.action === 'toggle') v.on = !v.on;
        else if (b.action === 'brightness') { v.on = true; v.brightness_pct = b.value; v.level = Math.round(b.value * 254 / 100); }
        else if (b.action === 'color_temp') { v.color_temp_k = b.value; v.color_temp_mireds = Math.round(1e6 / b.value); }
      }, 400);
      return send(res, 200, { ok: true });
    }
    case 'label': n.label = String(b.label || '').trim(); return send(res, 200, { ok: true });
    case 'resubscribe': return send(res, 200, { ok: true, subscriptions: 1 });
    case 'remove':
      if (!b.confirm) return send(res, 400, { ok: false, error: 'confirmation requise (confirm: true)' });
      state.nodes = state.nodes.filter(x => x !== n);
      return send(res, 200, { ok: true, removed_on_device: !b.force });
    default: return send(res, 404, { ok: false, error: 'action inconnue' });
  }
}).listen(PORT, '127.0.0.1', () => console.log(`banc Matter sur http://127.0.0.1:${PORT}/dashboard/matter`));
