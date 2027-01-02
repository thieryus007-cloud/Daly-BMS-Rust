// Faux daly-bms-server (18080), home-rules (18092), energy-manager (18081) et courtier MQTT (18883), sur
// 127.0.0.1 : ils servent un jeu enregistré. Aucune commande n'atteint la maison. Toute écriture reçue est notée
// dans `recu` et refusée ; un essai qui commande (`obeir`) voit son effet dans le jeu 300 ms plus tard.
//
//   node amont.mjs calme        jeu servi jusqu'à Ctrl+C ; pilotage : POST http://127.0.0.1:18092/banc/…
import { existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as tcp } from 'node:net';
import { pathToFileURL } from 'node:url';
import { bibliotheque, effet, rangements } from './musique.mjs';
import { RETENUS, vecu } from './vecu.mjs';

export const PORTS = { daly: 18080, hr: 18092, em: 18081, mqtt: 18883 };

/** Jours d'avant la veille : la même journée, plus ou moins forte. */
const ALLURE = [1, 1, 0.92, 1.08, 0.45, 0.97, 0.8];
const NOUVEAUX = ['bms1', 'bms2', 'bms3', 'mppt', 'multiplus', 'rs', 'ats', 'compteurs', 'departs', 'shelly', 'regles', 'toshiba', 'toshiba_regles', 'lecteur', 'programmes', 'regles_alertes', 'traces', 'evenements', 'moniteur', 'ble'];
/** Un jeu, complété par sa base, puis modifié par ses `changements` ({cle, chemin, valeur}). */
export function lireJeu(nom) {
  const f = (j, k) => new URL(`donnees/${j}/${k}.json`, import.meta.url), json = (j, k) => JSON.parse(readFileSync(f(j, k), 'utf8'));
  const jeu = json(nom, 'jeu'), base = jeu.base ? lireJeu(jeu.base) : { docs: {} }, docs = structuredClone(base.docs);
  for (const k of ['registre', 'valeurs', 'objets', 'lieux', 'matter', 'automatismes', 'alertes', 'temperatures', 'plan', 'prevision', 'ombre', 'et-si', 'qualite', 'linge', 'eau', 'energie', ...NOUVEAUX]) if (existsSync(f(nom, k))) docs[k] = json(nom, k);
  const r = { ts: jeu.ts ?? base.ts, docs };
  for (const c of jeu.changements ?? []) changer(r, c);
  return r;
}
/** `point` : valeur d'un point ; sinon `cle` et `chemin` (pointeur JSON, « - » ajoute à une liste). */
export function changer(jeu, { cle, chemin, point, valeur, ts, ...reste }) {
  if (point) { const p = jeu.docs.valeurs.valeurs.find(x => x.point === point); if (!p) throw new Error(`point inconnu : ${point}`); if (valeur !== undefined) p.valeur = valeur; Object.assign(p, reste, { ts: ts ?? jeu.maintenant?.() ?? jeu.ts }); return; }
  const l = chemin.split('/').slice(1).map(x => x.replaceAll('~1', '/')), der = l.pop(), o = l.reduce((a, k) => a[k], jeu.docs[cle]);
  if (der === '-') o.push(valeur); else o[der] = valeur;
}

/** Courtier MQTT 3.1.1 réduit : abonnements et messages QoS 0, de quoi réveiller le service. */
function courtier(port) {
  const clients = new Map(), chaine = s => { const b = Buffer.from(s); return Buffer.concat([Buffer.from([b.length >> 8, b.length & 255]), b]); };
  const correspond = (f, s) => { const a = f.split('/'), b = s.split('/'); return a.every((x, i) => x === '#' || (b[i] !== undefined && (x === '+' || x === b[i]))) && (a.at(-1) === '#' || a.length === b.length); };
  const trame = (sujet, x) => { const b = Buffer.concat([chaine(sujet), Buffer.from(x)]), l = b.length < 128 ? [b.length] : [(b.length & 127) | 128, b.length >> 7]; return Buffer.concat([Buffer.from([0x30, ...l]), b]); };
  const s = tcp(c => {
    let t = Buffer.alloc(0); clients.set(c, []); c.on('close', () => clients.delete(c)); c.on('error', () => clients.delete(c));
    c.on('data', d => {
      t = Buffer.concat([t, d]);
      while (t.length >= 2) {
        let n = 0, m = 1, i = 1; for (;; i++) { if (i >= t.length) return; n += (t[i] & 127) * m; m *= 128; if (!(t[i] & 128)) { i++; break; } }
        if (t.length < i + n) return;
        const genre = t[0] >> 4, corps = t.subarray(i, i + n); t = t.subarray(i + n);
        if (genre === 1) c.write(Buffer.from([0x20, 2, 0, 0]));
        else if (genre === 12) c.write(Buffer.from([0xd0, 0]));
        else if (genre === 8) { const f = []; for (let k = 2; k < corps.length;) { const l = corps.readUInt16BE(k); f.push(corps.toString('utf8', k + 2, k + 2 + l)); k += 3 + l; } clients.get(c).push(...f); c.write(Buffer.concat([Buffer.from([0x90, 2 + f.length]), corps.subarray(0, 2), Buffer.alloc(f.length)])); for (const [sujet, x] of RETENUS) if (f.some(y => correspond(y, sujet))) c.write(trame(sujet, x)); }
      }
    });
  });
  return { serveur: s.listen(port, '127.0.0.1'), abonnements: () => [...clients.values()].flat(),
    publier: (sujet, x = '{}') => { for (const [c, f] of clients) if (f.some(y => correspond(y, sujet))) c.write(trame(sujet, x)); } };
}

export async function demarrer(nom, ports = PORTS) {
  const jeu = lireJeu(nom), debut = Date.now(), recu = [], pannes = {}, comptes = {}, mqtt = courtier(ports.mqtt), directs = new Set();
  jeu.maintenant = () => jeu.ts + Date.now() - debut;
  const veille = (() => { const d = new Date(jeu.ts); d.setHours(0, 0, 0, 0); return d.getTime() / 1000; })();
  /** Un document garde l'âge qu'il avait à l'enregistrement. */
  const rajeunir = (d, ecart = jeu.maintenant() - jeu.ts) => JSON.parse(JSON.stringify(d, (k, x) => ((k === 'timestamp' || k === 'ts') && typeof x === 'string' ? new Date(new Date(x).getTime() + ecart).toISOString() : x)));
  const frais = k => () => rajeunir(jeu.docs[k]);
  /** Passerelle qui donne signe de vie toutes les quelques secondes. */
  const vivante = k => () => { const d = jeu.docs[k]; return d?.gateway ? { ...d, gateway: { ...d.gateway, stats: { ...d.gateway.stats, at: Math.floor(jeu.maintenant() / 1000) - 4 } } } : d; };
  /** Courbes : les 48 h enregistrées au quart d'heure, répétées chaque jour ; rien avant le 22/12, 9 h (début de l'historique). */
  const courbe = q => {
    const texte = q.searchParams.get('query'); if (texte.includes('tasmota_power_w{id="6"}')) return jeu.docs.eau;
    const [a, b, pas] = ['start', 'end', 'step'].map(k => Number(q.searchParams.get(k))), p = jeu.docs.prevision.passe, n = p.ts.length, der = p.ts[n - 1];
    const lire = l => t => l[t > der && t - der < 1800 ? n - 1 : n - 1 - Math.floor((((der - t) % 86400 + 86400) % 86400) / 900)];
    const pv = lire(p.pv_reel), conso = lire(p.conso_reel), soc = lire(p.soc), champ = { 273: .32, 288: .26, 290: .14, 291: .14, 292: .14 }[texte.match(/venus_mppt_power_w\{instance="(\d+)"/)?.[1]];
    const f = champ ? t => pv(t) * champ : texte.includes('solar_total_w') ? pv : texte.includes('house_power_w') ? conso : texte.includes('soc_percent') ? soc : texte.includes('venus_shunt_power_w') ? t => pv(t) - conso(t) : texte.includes('tasmota_power_w{id="1"}') ? t => 250 + 250 * (Math.floor(t / 5400) % 2)
      : texte.includes('toshiba_ac_power{') ? t => +(texte.includes('Shorai-33') ? false : chauffe(t * 1000)) : texte.includes('toshiba_ac_current_temp_c') ? t => Math.round(piece(t * 1000)) : texte.includes('irradiance') ? t => Math.round(pv(t) / 5)
      : texte.includes('venus_temp_c') ? t => 11 + 4 * Math.sin(((enHeures(t * 1000) - 9) / 24) * 2 * Math.PI) : texte.includes('wh_target') ? () => 45 : texte.includes('wh_current') ? t => 61 - (((t * 1000 - new Date(2026, 11, 25, 14, 30)) / 3600000 % 72) + 72) % 72 / 3 : null;
    const debut = new Date(2026, 11, 22, 9).getTime() / 1000, l = [];
    if (f) for (let t = a; t <= b; t += pas) if (t >= debut && t <= jeu.maintenant() / 1000) { const x = f(t); if (x !== null && x !== undefined) l.push([t, String(x)]); }
    return { status: 'success', data: { resultType: 'matrix', result: l.length ? [{ metric: {}, values: l }] : [] } };
  };
  /** Une pièce chauffée de 5 h à 8 h et de 17 h à 22 h. */
  const enHeures = ts => (ts - new Date(ts).setHours(0, 0, 0, 0)) / 3600000, chauffe = ts => { const h = enHeures(ts); return (h > 5 && h < 8) || (h > 17 && h < 22); }, piece = ts => 15.2 + 1.6 * Math.sin(((enHeures(ts) - 14) / 24) * 2 * Math.PI) + (chauffe(ts) ? 1.1 : 0);
  const mesure = q => {
    if (/toshiba_ac_power\{|tasmota_power_w\{id="6"\}$/.test(q.searchParams.get('query'))) { const t = q.searchParams.get('time'), r = courbe({ searchParams: new URLSearchParams({ query: q.searchParams.get('query'), start: t, end: t, step: 60 }) }).data.result; return { status: 'success', data: { resultType: 'vector', result: r.map(x => ({ metric: {}, value: x.values.at(-1) })) } }; }
    const N = q.searchParams.get('query').replace(/\[\d+/g, '[N'), t = Number(q.searchParams.get('time')), lu = jeu.docs.energie[t > veille ? 'jour' : 'veille'][N], e = typeof lu === 'number' && t < veille ? lu * ALLURE[Math.round((veille - t) / 86400) % 7] : lu; return { status: 'success', data: { resultType: 'vector', result: e === null || e === undefined ? [] : [{ metric: {}, value: [t, String(e)] }] } }; };
  /** Allumages d'une lampe et puissance d'une prise : une journée type, décalée selon le numéro ; le dernier état est celui du jeu. */
  const MARCHES = [[6.7, 7.4], [12.9, 13.3], [18.1, 22.8]], PRISES = { 8: h => (h % 1 < 0.35 ? 46 + (h % 0.35) * 8 : 1.2), 25: h => (h % 1.5 < 0.6 ? 88 : 0.4), 21: h => (Math.abs(h - 7.2) < 0.04 || Math.abs(h - 13.6) < 0.04 ? 1890 : 0), 24: h => (h > 18.5 && h < 23 ? 34 : 0.3) };
  const journees = f => { const l = []; for (let d = new Date(2026, 11, 22).getTime(); d <= jeu.maintenant(); d += 86400000) l.push(...f(d)); return l; };
  const quarts = (f, cle) => journees(d => Array.from({ length: 96 }, (_, i) => ({ cle, ts: d + i * 900000, valeur: f(d + i * 900000) }))).filter(x => x.ts <= jeu.maintenant());
  const allumages = (no, cle = 'on') => { const p = jeu.docs.valeurs.valeurs.find(x => x.point === `matter:${no}/${cle}`); if (!p) return []; const j = (no % 5) * 0.17; return [...journees(d => MARCHES.flatMap(([a, b]) => [[a + j, true], [b + j * 1.6, false]].map(([h, valeur]) => ({ cle, ts: Math.round(d + h * 3600000), valeur })))).filter(x => x.ts < p.ts), { cle, ts: p.ts, valeur: p.valeur }]; };
  const watts = no => (PRISES[no] ? journees(d => Array.from({ length: 480 }, (_, i) => ({ cle: 'power_w', ts: d + i * 180000, valeur: PRISES[no](i / 20) }))).filter(x => x.ts <= jeu.maintenant()) : []);
  const historique = q => {
    const [, no] = q.searchParams.get('objet').split(':'), cle = q.searchParams.get('cle'), a = Number(q.searchParams.get('debut') ?? 0), b = Number(q.searchParams.get('fin') ?? Infinity);
    const l = cle === 'energy_kwh' ? (jeu.docs.energie.compteurs[no] ?? []).map(([ts, valeur]) => ({ cle, ts, valeur })) : no === '3' && cle === 'power_w' ? jeu.docs.linge.valeurs.map(x => ({ cle, ...x })) : cle === 'on' ? allumages(no) : cle === 'power_w' ? watts(no) : ['occupied', 'motion'].includes(cle) ? allumages(no, cle) : cle === 'temperature_c' ? quarts(t => Math.round(piece(t) * 100) / 100, cle) : cle === 'humidity_pct' ? quarts(t => Math.round(110 - piece(t) * 3), cle) : [];
    return { valeurs: l.filter(x => x.ts >= a && x.ts <= b) };
  };
  const age = d => ({ ...d, valeurs: d.valeurs.map(v => ({ ...v, age_s: v.ts ? (jeu.maintenant() - v.ts) / 1000 : null })) });
  const routes = {
    hr: { '/api/v1/socle/registre': 'registre', '/api/v1/socle/valeurs': () => age(jeu.docs.valeurs), '/api/objets': 'objets', '/api/lieux': 'lieux', '/api/automatismes': 'automatismes', '/api/v1/plan/energie': 'plan',
      '/api/v1/plan/prevision': 'prevision', '/api/v1/plan/ombre': 'ombre', '/api/v1/plan/et-si': u => (u.searchParams.get('panneaux_kwc') === '0' ? { ...jeu.docs['et-si'], essai: jeu.docs['et-si'].base } : jeu.docs['et-si']), '/api/v1/plan/qualite': 'qualite', '/api/sante': () => ({ mqtt: true }), '/musique/api/v1/musique/lecteur': 'lecteur', ...bibliotheque(jeu), '/api/historique': historique, '/api/journal': q => note.journal(q), '/api/v1/socle/traces': q => note.traces(q), '/api/v1/socle/evenements': q => note.evenements(q) },
    daly: { '/api/v1/matter': vivante('matter'), '/api/v1/alerts/etat': 'alertes', '/api/v1/alerts/rules': 'regles_alertes', '/api/v1/venus/temperatures': 'temperatures', '/api/v1/query': mesure, '/api/v1/query_range': courbe,
      ...Object.fromEntries([1, 2, 3].map(n => [`/api/v1/bms/${n}/status`, frais(`bms${n}`)])), '/api/v1/venus/mppt': frais('mppt'), '/api/v1/venus/inverter': frais('multiplus'), '/api/v1/venus/inverter-rs': frais('rs'),
      '/api/v1/ats/status': frais('ats'), '/api/v1/et112': frais('compteurs'), '/api/v1/tasmota': frais('departs'), '/api/v1/shelly': frais('shelly'), '/api/v1/toshiba': 'toshiba', '/api/v1/toshiba/rules': frais('toshiba_regles'), '/api/v1/monitor/status': frais('moniteur'), '/api/v1/ble': vivante('ble') },
    em: { '/api/rules-status': 'regles' },
  };
  /** Commandes que les vrais services acceptent : [route, points changés]. Même chemins que `commandes.rs`. */
  const ordres = [
    [/^\/api\/v1\/matter\/nodes\/(\d+)\/command$/, ([, n], { action, value, hue, saturation }) => {
      const o = `matter:${n}`, l = { on: { on: true }, off: { on: false }, brightness: { on: true, brightness_pct: value }, color_temp: { color_temp_k: value, color_mode: 'ct' }, color: { hue_deg: hue, saturation_pct: saturation, color_mode: 'hs' } }[action];
      return l && [o, () => Object.entries(l).forEach(([k, valeur]) => pilote.changer({ point: `${o}/${k}`, valeur }))];
    }],
    // Départs du tableau : relais d'un Tongou, voie du Shelly des DEYE.
    [/^\/api\/v1\/tasmota\/(\d+)\/control$/, ([, n], { state }) => [`tasmota:${n}`, () => pilote.changer({ point: `tasmota:${n}/relais`, valeur: Number(state === 'on') })]],
    [/^\/api\/v1\/shelly\/(\d+)\/channel\/([01])\/control$/, ([, n, voie], { state }) => [`shelly:${n}`, () => pilote.changer({ point: `shelly:${n}/canal${Number(voie) + 1}_relais`, valeur: Number(state === 'on') })]],
    // Mode de la maison : home-rules répond une fois le mode changé.
    [/^\/api\/maison\/mode$/, (_, { mode, par }) => ['maison:mode', () => { for (const [k, valeur] of Object.entries({ mode, par, depuis_ts: Math.round(jeu.maintenant() / 1000), occupee: mode === 'present' || mode === 'nuit' })) pilote.changer({ point: `maison:mode/${k}`, valeur }); mqtt.publier('santuario/maison/mode'); }, 0]],
    // Chauffe-eau : energy-manager répond une fois le mode posé.
    [/^\/api\/v1\/em\/water_heater\/manuel$/, (_, { mode, duree_min }) => ['lg:chauffe-eau', () => { const w = jeu.docs.regles.water_heater; w.rule.manuel = mode === 'AUTO' ? null : { mode, jusqua: new Date(jeu.ts + duree_min * 60000).toISOString(), par: 'application' }; if (mode !== 'AUTO') w.mode = mode; }, 0]],
    // Climatiseurs : une règle suspendue, puis le réglage ; le document et les points suivent ensemble.
    [/^\/api\/v1\/toshiba\/rules\/([\w-]+)\/suspend$/, ([, id], { mode }) => [`toshiba:${id}`, () => { const v = mode === 'none' ? null : mode, r = jeu.docs.toshiba_regles; r.config.units[id].suspended = v; r.status.units[id].suspended = v; pilote.changer({ point: `toshiba:${id}/regle`, valeur: { ...r.status.units[id] } }); }]],
    [/^\/api\/v1\/toshiba\/([\w-]+)\/command$/, ([, id], { power_level, ...r }) => [`toshiba:${id}`, () => {
      const l = { ...r, ...(power_level && { pwr_level: power_level }), ...(r.power === false && { mode: 'off' }) }; Object.assign(jeu.docs.toshiba.units.find(u => u.node === id).state, l);
      Object.entries(l).forEach(([k, valeur]) => pilote.changer({ point: `toshiba:${id}/${k}`, valeur })); mqtt.publier(`toshiba/${id}/state`);
    }]],
    // Enceinte : l'état part aussitôt dans le flux ouvert.
    [/^\/musique\/api\/v1\/musique\/lecteur\/(\w+)$/, ([, action], corps) => ['musique:enceinte', () => {
      const lance = { titre: { ...jeu.docs.lecteur.titre, id: 3, titre: 'Titre lancé', pochette: false }, position_ms: 0, duree_ms: 180000, etat: 'lecture' };
      const l = jeu.docs.lecteur, suite = { id: 2, titre: 'Deuxième titre', artiste: 'Artiste', album: 'Album', pochette: true, favori: false };
      Object.assign(l, { reprendre: { etat: 'lecture' }, pause: { etat: 'pause' }, volume: { volume: corps.volume }, suivant: { titre: suite, position_ms: 0, etat: 'lecture' }, precedent: { position_ms: 0 }, jouer: lance, ...effet(jeu, action, corps) }[action]);
      pilote.changer({ point: 'musique:enceinte/lecture', valeur: l.etat === 'lecture' }); pilote.changer({ point: 'musique:enceinte/volume', valeur: l.volume }); pilote.jouer();
    }, ...(['retirer', 'deplacer'].includes(action) ? [0] : [])]], // le service répond une fois la file changée
    ...rangements(jeu, () => pilote.jouer()),
    // Réglage d'un programme : la valeur vivante du bloc change, comme dans la page Automatismes.
    [/^\/api\/automatismes\/([\w-]+)\/consignes\/([\w-]+)$/, ([, id, bloc], { valeur }) => [`automatisme:${id}`, () => { jeu.docs.programmes[id].blocks[bloc].outputs.out.value = valeur; }, 0]],
    // La pièce d'un appareil : le document des lieux est rendu entier, et home-rules refuse une table vide (`null`) ou inconnue.
    [/^\/api\/lieux$/, (_, lieux) => ['lieux', () => { jeu.docs.lieux = lieux; }, 0, Object.values(lieux).includes(null) ? 'lieux : invalid type: null, expected a map' : Object.keys(lieux).find(k => !['etages', 'zones', 'affectations', 'noms', 'non_essentiels'].includes(k))]],
    // home-rules répond une fois l'état changé.
    [/^\/api\/automatismes\/([\w-]+)\/etat$/, ([, id], { etat }) => [`automatisme:${id}`, () => { jeu.docs.automatismes.automatismes.find(x => x.id === id).etat = etat; }, 0]],
  ];
  const note = vecu(jeu, { allumages, commandes: ordres });
  /** `sourds` : acceptent sans rien faire ; `refus` : message d'erreur par appareil. */
  let docile = null;
  const commander = (chemin, corps) => {
    for (const [motif, faire] of docile ? ordres : []) {
      const m = motif.exec(chemin), f = m && faire(m, JSON.parse(corps || '{}')); if (!f) continue;
      const [objet, effet, delai = docile.delai ?? 300, invalide] = f, refus = docile.refus?.[objet];
      if (invalide) return [{ erreur: invalide }, 422];
      if (refus) return [{ ok: false, error: refus }, 502];
      if (docile.sourds?.includes(objet)) return [{ ok: true }, 200];
      if (delai) setTimeout(effet, delai); else effet();
      return [{ ok: true, ...f[4] }, 200];
    }
    return [{ erreur: 'le banc ne commande rien' }, 405];
  };
  /** `genre` : muette (ne répond pas), 500, coupe (connexion fermée), lente (3 s) ; absent : fin de panne. */
  const pilote = {
    changer: c => { changer(jeu, c); if (c.reveil !== false && c.point?.startsWith('matter:')) mqtt.publier(`santuario/matter/node/${c.point.match(/\d+/)[0]}/state`); },
    /** `chemin` : une seule route, comme un service relayé qui s'arrête. */
    panne: ({ source, chemin, genre }) => { pannes[chemin ?? source] = genre; }, recu: () => recu,
    /** L'écran change avant que la requête n'arrive : on attend `n` écritures non lues, 2 s au plus. */
    arrive: async n => { for (let i = 0; i < 100 && recu.length < n; i++) await new Promise(r => setTimeout(r, 20)); },
    comptes: () => comptes, abonnements: mqtt.abonnements, publier: mqtt.publier, obeir: (o = {}) => { docile = o; }, jeu, lever: a => { note.alarme.lever(a); mqtt.publier('santuario/alerts/etat/resume'); }, baisser: c => { note.alarme.baisser(c); mqtt.publier('santuario/alerts/etat/resume'); },
    jouer: () => directs.forEach(d => d.write(`data: ${JSON.stringify(jeu.docs.lecteur)}\n\n`)),
  };
  const serveurs = Object.keys(routes).map(source => createServer((r, rep) => {
    const u = new URL(r.url, 'http://x'), rendre = (x, code = 200) => { rep.writeHead(code, { 'Content-Type': 'application/json' }); rep.end(JSON.stringify(x)); };
    let corps = ''; r.on('data', d => { corps += d; }).on('end', () => {
      if (u.pathname.startsWith('/banc/')) { const f = pilote[u.pathname.slice(6)]; return rendre(f ? f(corps ? JSON.parse(corps) : {}) ?? {} : {}, f ? 200 : 404); }
      const p = pannes[u.pathname] ?? pannes[source]; if (p === 'coupe') return r.socket.destroy(); if (p === 'muette') return undefined; if (p === '500') return rendre({ erreur: 'panne simulée' }, 500);
      comptes[u.pathname] = (comptes[u.pathname] ?? 0) + 1;
      if (r.method !== 'GET') { recu.push({ source, methode: r.method, chemin: u.pathname, corps }); return rendre(...commander(u.pathname, corps)); }
      if (u.pathname.endsWith('/lecteur/direct')) { rep.writeHead(200, { 'Content-Type': 'text/event-stream' }); directs.add(rep); r.socket.once('close', () => directs.delete(rep)); rep.write(`data: ${JSON.stringify(jeu.docs.lecteur)}\n\n`); return undefined; }
      if (/\/titres\/\d+\/pochette$/.test(u.pathname)) { const image = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#46c"/></svg>'); rep.writeHead(200, { 'Content-Type': 'image/svg+xml', 'Content-Length': image.length }); return rep.end(image); }
      const direct = source === 'hr' && /^\/api\/automatismes\/([\w-]+)\/direct$/.exec(u.pathname), f = direct ? () => jeu.docs.programmes[direct[1]] : routes[source][u.pathname], x = typeof f === 'function' ? f(u) : jeu.docs[f];
      return p === 'lente' ? setTimeout(() => rendre(x ?? {}, x ? 200 : 404), 3000) : rendre(x ?? { erreur: 'route absente du jeu' }, x ? 200 : 404);
    });
  }).listen(ports[source], '127.0.0.1'));
  await Promise.all([...serveurs, mqtt.serveur].map(s => new Promise((ok, non) => { if (s.listening) ok(); s.once('listening', ok).once('error', non); })));
  return { ...pilote, base: `http://127.0.0.1:${ports.hr}`, arreter: () => [...serveurs, mqtt.serveur].forEach(s => { s.closeAllConnections?.(); s.close(); }) };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const a = await demarrer(process.argv[2] ?? 'calme');
  console.log(`amont « ${process.argv[2] ?? 'calme'} » prêt ; SANTUARIO_HORLOGE=${a.jeu.ts}`);
}
