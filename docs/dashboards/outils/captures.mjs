// Captures d'écran à largeur exacte, sans dépendance : pilote Edge ou Chrome par son port de mise au point.
//
//   node docs/dashboards/outils/captures.mjs <dossier> <url> [<url> …] [options]
//     --largeurs=390,820,1440   largeurs en pixels CSS (défaut)
//     --themes=clair,sombre     ajoute ?theme=… à l'adresse
//     --hauteur=page|<n>        page entière (défaut) ou hauteur fixe
//     --attendre=1200           attente après chargement, en ms
//     --format=png|jpeg         jpeg (qualité 84) pour des références légères
//     --navigateur=<chemin>     sinon Edge puis Chrome aux emplacements habituels
//
// Nom des fichiers : <écran>-<largeur>-<thème>.png (ou .jpg). Code de sortie 1 si une page écrit une erreur dans la console
// ou si elle déborde en largeur : la capture sert aussi de contrôle.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const args = process.argv.slice(2), opt = Object.fromEntries(args.filter(a => a.startsWith('--')).map(a => a.slice(2).split(/=(.*)/s)));
const [dossier, ...urls] = args.filter(a => !a.startsWith('--'));
if (!dossier || !urls.length) { console.error('usage : captures.mjs <dossier> <url> [<url> …]'); process.exit(2); }
const largeurs = (opt.largeurs ?? '390,820,1440').split(',').map(Number), themes = (opt.themes ?? 'clair,sombre').split(','), attendre = Number(opt.attendre ?? 1200), jpeg = opt.format === 'jpeg';
const navigateur = [opt.navigateur, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/chromium', '/usr/bin/google-chrome'].find(c => c && existsSync(c));
if (!navigateur) { console.error('aucun navigateur trouvé : --navigateur=<chemin>'); process.exit(2); }

const profil = mkdtempSync(join(tmpdir(), 'captures-')), pause = ms => new Promise(r => setTimeout(r, ms));
const proc = spawn(navigateur, ['--headless=new', '--disable-gpu', '--enable-unsafe-swiftshader', '--no-first-run', '--hide-scrollbars', '--allow-file-access-from-files', '--remote-debugging-port=0', `--user-data-dir=${profil}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
const adresse = await new Promise((ok, non) => {
  let t = ''; const fin = setTimeout(() => non(new Error('le navigateur ne répond pas')), 20000);
  proc.stderr.on('data', d => { t += d; const m = t.match(/ws:\/\/\S+/); if (m) { clearTimeout(fin); ok(m[0]); } });
});
const ws = new WebSocket(adresse); await new Promise(r => { ws.onopen = r; });
let n = 0; const attente = new Map(), evenements = [];
ws.onmessage = m => { const d = JSON.parse(m.data); if (d.id) { const [ok, non] = attente.get(d.id); attente.delete(d.id); d.error ? non(new Error(d.error.message)) : ok(d.result); } else evenements.push(d); };
const cdp = (method, params = {}, sessionId) => new Promise((ok, non) => { const id = ++n; attente.set(id, [ok, non]); ws.send(JSON.stringify({ id, method, params, sessionId })); });

mkdirSync(dossier, { recursive: true });
let fautes = 0;
try {
  for (const url of urls) for (const largeur of largeurs) for (const theme of themes) {
    const { targetId } = await cdp('Target.createTarget', { url: 'about:blank' }), { sessionId: s } = await cdp('Target.attachToTarget', { targetId, flatten: true });
    await cdp('Page.enable', {}, s); await cdp('Runtime.enable', {}, s);
    const hauteur = opt.hauteur && opt.hauteur !== 'page' ? Number(opt.hauteur) : largeur < 768 ? 844 : largeur < 1200 ? 1180 : 900;
    await cdp('Emulation.setDeviceMetricsOverride', { width: largeur, height: hauteur, deviceScaleFactor: 1, mobile: largeur < 768 }, s);
    const u = new URL(url); u.searchParams.set('theme', theme); evenements.length = 0;
    await cdp('Page.navigate', { url: u.href }, s); await pause(attendre);
    const val = async e => (await cdp('Runtime.evaluate', { expression: e, returnByValue: true }, s)).result.value;
    const [page, large] = await val('[document.documentElement.scrollHeight, document.documentElement.scrollWidth]');
    if (!opt.hauteur || opt.hauteur === 'page') { await cdp('Emulation.setDeviceMetricsOverride', { width: largeur, height: Math.min(page, 6000), deviceScaleFactor: 1, mobile: largeur < 768 }, s); await pause(350); }
    const { data } = await cdp('Page.captureScreenshot', jpeg ? { format: 'jpeg', quality: 84 } : { format: 'png' }, s);
    const nom = `${(u.hash.replace(/^#\/?/, '') || u.pathname.split('/').filter(Boolean).pop() || 'accueil').replace(/[^\w-]+/g, '-')}-${largeur}-${theme}.${jpeg ? 'jpg' : 'png'}`;
    writeFileSync(join(dossier, nom), Buffer.from(data, 'base64'));
    const erreurs = evenements.filter(e => e.sessionId === s && (e.method === 'Runtime.exceptionThrown' || (e.method === 'Runtime.consoleAPICalled' && e.params.type === 'error')));
    const deborde = large > largeur; if (erreurs.length || deborde) fautes++;
    console.log(`${nom}  ${largeur}×${Math.min(page, 6000)}${deborde ? `  DÉBORDE (${large} px)` : ''}${erreurs.length ? `  ${erreurs.length} ERREUR(S) : ${JSON.stringify(erreurs[0].params).slice(0, 200)}` : ''}`);
    await cdp('Target.closeTarget', { targetId });
  }
} finally {
  await cdp('Browser.close').catch(() => {}); await pause(500);
  try { rmSync(profil, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { /* profil temporaire encore verrouillé */ }
}
process.exit(fautes ? 1 : 0);
