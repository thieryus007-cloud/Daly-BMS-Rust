// Lance le vrai service contre le faux amont, sur un port et dans un dossier d'essai.
import { spawn } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const pause = ms => new Promise(r => setTimeout(r, ms));
const UI = resolve(fileURLToPath(import.meta.url), '../../../contrib/maison/ui/dist');
const BIN = process.env.MAISON_BIN ?? ['C:/t/maison/debug/santuario-maison.exe', 'C:/t/maison/release/santuario-maison.exe'].find(existsSync);

export async function lancer({ port, ports, horloge, commandes = false, radars = '', plus = '' }) {
  const dossier = mkdtempSync(join(tmpdir(), 'maison-banc-')), config = join(dossier, 'config.toml'), chemin = x => x.replaceAll('\\', '/');
  const amont = [ports.daly, ports.hr, ports.em].map(p => `http://127.0.0.1:${p}`);
  if (!BIN || amont.some(a => !a.startsWith('http://127.0.0.1:'))) throw new Error('binaire absent, ou amont qui n’est pas ce poste');
  writeFileSync(config, `[http]\necoute = "127.0.0.1:${port}"\nui = "${chemin(UI)}"\n[donnees]\nfichier = "${chemin(join(dossier, 'maison.db'))}"\n[amont]\ndaly = "${amont[0]}"\nhome_rules = "${amont[1]}"\nenergy_manager = "${amont[2]}"\nradars = "${radars}"\n[mqtt]\nhote = "127.0.0.1"\nport = ${ports.mqtt}\nclient_id = "maison-banc-${port}"\n${commandes ? '[commandes]\nactives = true\n' : ''}${plus.includes('[sauvegardes]') ? '' : '[sauvegardes]\ncopies = ""\n'}${plus.includes('[reseau]') ? '' : '[reseau]\netat = ""\n'}${plus}`);
  const base = `http://127.0.0.1:${port}`, s = { base, journal: '', proc: null, dossier };
  s.demarrer = async () => {
    s.proc = spawn(BIN, ['--config', config], { env: { ...process.env, SANTUARIO_HORLOGE: String(horloge()), RUST_LOG: 'info', NO_COLOR: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
    for (const f of [s.proc.stdout, s.proc.stderr]) f.on('data', d => { s.journal += d; });
    for (let i = 0; i < 100; i++) { try { if ((await fetch(`${base}/api/v1/maison/etat`)).ok) return s; } catch { /* pas encore */ } await pause(100); }
    throw new Error(`le service ne démarre pas :\n${s.journal}`);
  };
  s.arreter = async () => { const p = s.proc; if (!p || p.exitCode !== null || p.signalCode !== null) return; const fin = new Promise(r => p.once('exit', r)); p.kill(); await fin; };
  s.fermer = async () => { await s.arreter(); try { rmSync(dossier, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); } catch { /* dossier temporaire encore tenu */ } };
  return s.demarrer();
}
