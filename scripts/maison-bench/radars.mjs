// Fausses cartes des deux modèles de radar, et le vrai relais (contrib/radars) devant elles : tout reste sur ce poste.
//
//   node radars.mjs    les deux cartes et le relais sur 8102, jusqu'à Ctrl+C ; leurs adresses s'affichent
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const BIN = process.env.RADARS_BIN ?? ['C:/t/radars/debug/santuario-radars.exe', 'C:/t/radars/release/santuario-radars.exe'].find(existsSync), pause = ms => new Promise(r => setTimeout(r, ms));
const modele = (m, quoi) => JSON.parse(readFileSync(new URL(`../../contrib/radars/essais/ld6001${m}-${quoi}.json`, import.meta.url), 'utf8')), r2 = x => Math.round(x * 100) / 100;

/** Une personne qui marche en rond, en 12 s ; les autres sont assises. */
const marcheur = t => { const a = (t / 12000) * 2 * Math.PI, v = (2 * Math.PI) / 12; return { id: 3, x: r2(1.3 * Math.cos(a)), y: r2(1.1 * Math.sin(a)), z: 1.4, vx: r2(-1.3 * v * Math.sin(a)), vy: r2(1.1 * v * Math.cos(a)), vz: 0 }; };
const assis = (id, x, y, z = 1.6) => ({ id, x, y, z, vx: 0, vy: 0, vz: 0 });

/** Une carte : mêmes pages, mêmes noms que la vraie. `etat` : muette, figee, personnes(t). */
export async function carte(m, personnes) {
  const c = { etat: { muette: false, figee: false, personnes }, reglages: modele(m, 'reglages'), piece: modele(m, 'piece'), recu: [], demandes: 0 }, base = modele(m, 'cibles'), debut = Date.now(); let trames = 1000, fige = null;
  const lus = { range_cm: 'rangeCm', heartbeat_s: 'heartbeatS', sens_far: 'sensFar', sens_near: 'sensNear', height_cm: 'heightCm', hrange_cm: 'hrangeCm', sensitivity: 'sensitivity', scan_ms: 'scanMs', monitor_s: 'monitorS' }, zone = { zone_x_neg: 'xNeg', zone_y_neg: 'yNeg', zone_x_pos: 'xPos', zone_y_pos: 'yPos' };
  const releve = () => {
    if (c.etat.figee) return fige; const l = c.etat.personnes(Date.now() - debut); trames += 3;
    const points = l.flatMap(p => Array.from({ length: 6 }, (_, i) => ({ x: r2(p.x + 0.25 * Math.cos(i * 1.7)), y: r2(p.y + 0.25 * Math.sin(i * 2.3)), z: r2(p.z - 0.3 + i * 0.16), d: 2.1 })));
    return (fige = { ...base, count: l.length, ...(m === 'a' ? { targets: l } : { targets: l.map(({ x, y, z }) => ({ x, y, z })), debug2Count: l.length, debug2Targets: l }), points, frameCount: trames, uptimeS: 1600 + Math.floor((Date.now() - debut) / 1000) });
  };
  const s = createServer((r, rep) => {
    let corps = ''; r.on('data', d => { corps += d; }).on('end', () => {
      c.demandes++; if (c.etat.muette) return undefined;
      const f = Object.fromEntries(new URLSearchParams(corps)), rendre = x => { rep.writeHead(200, { 'Content-Type': 'application/json' }); rep.end(JSON.stringify(x)); };
      if (r.method === 'POST') c.recu.push(`${r.url} ${corps}`.trim());
      if (r.url === '/hlk_targets.json') return rendre(releve());
      if (r.url === '/radar_restart') return rendre({ queued: true });
      if (r.url === '/room_config') { const n = { radar_height: 'radarHeight', wall_offset_m: 'wallOffsetM' }; for (const [k, v] of Object.entries(f)) c.piece[n[k] ?? k] = Number(v); return rendre(c.piece); }
      if (r.url === '/radar_settings') {
        for (const [k, v] of Object.entries(f)) {
          if (lus[k] in c.reglages) c.reglages[lus[k]] = c.reglages.live[lus[k]] = Number(v);
          else if (k === 'zone_en') c.reglages.zone.enabled = v === '1'; else if (zone[k]) c.reglages.zone[zone[k]] = Number(v);
          else { const z = /^z(\d)_(\w+)$/.exec(k); if (z) c.reglages.zones[z[1]][z[2] === 'en' ? 'enabled' : z[2]] = z[2] === 'en' ? v === '1' : Number(v); }
        }
        return rendre(c.reglages);
      }
      rep.writeHead(404); return rep.end();
    });
  });
  await new Promise(ok => s.listen(0, '127.0.0.1', ok));
  return Object.assign(c, { adresse: `127.0.0.1:${s.address().port}`, arreter: () => { s.closeAllConnections?.(); s.close(); } });
}

/** Deux cartes et le relais sur `port`. `horloge` : heure du service, pour que les phrases tombent juste. */
export async function demarrer(port, { horloge, muet = 2 } = {}) {
  if (!BIN) throw new Error('santuario-radars absent : cargo build dans contrib/radars');
  const a = await carte('a', t => [marcheur(t)]), b = await carte('b', () => [assis(1, -0.9, -0.6), assis(6, 0.8, 1.1), assis(9, 2.75, -1.2)]), dossier = mkdtempSync(join(tmpdir(), 'radars-banc-')), config = join(dossier, 'config.toml'), adresse = `http://127.0.0.1:${port}`;
  writeFileSync(config, `[http]\necoute = "127.0.0.1:${port}"\n[donnees]\nfichier = "${join(dossier, 'radars.db').replaceAll('\\', '/')}"\n[mqtt]\nactif = false\n[radars]\nperiode_ms = 500\ndelai_ms = 1000\nmuet_s = ${muet}\nfige_s = ${muet}\nlocales = true\n`);
  const p = spawn(BIN, ['--config', config], { env: { ...process.env, ...(horloge && { SANTUARIO_HORLOGE: String(horloge()) }), RUST_LOG: 'info', NO_COLOR: '1' }, stdio: ['ignore', 'ignore', 'pipe'] }); let journal = ''; p.stderr.on('data', d => { journal += d; });
  for (let i = 0; ; i++) { try { if ((await fetch(`${adresse}/api/sante`)).ok) break; } catch { /* pas encore */ } if (i > 100) throw new Error(`le relais ne démarre pas :\n${journal}`); await pause(50); }
  return { a, b, radars: adresse, configuration: '', arreter: async () => { a.arreter(); b.arreter(); if (p.exitCode === null) { const fin = new Promise(r => p.once('exit', r)); p.kill(); await fin; } try { rmSync(dossier, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); } catch { /* dossier temporaire encore tenu */ } } };
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) { const r = await demarrer(8102, { muet: 20 }); console.log(`relais ${r.radars} ; cartes : ${r.a.adresse} (6001A), ${r.b.adresse} (6001B)`); process.on('SIGINT', () => void r.arreter().then(() => process.exit())); }
