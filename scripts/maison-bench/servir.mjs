// Vraie interface sur un jeu enregistré, sans la maison.
//
//   node servir.mjs calme                                 http://127.0.0.1:8101 jusqu'à Ctrl+C
//   node servir.mjs calme --plans                         avec une maquette inventée ; --plans=<dossier> : celle de ce dossier
//   node servir.mjs calme --captures=C:/t/cap /plus / …   captures (trois largeurs, deux thèmes), puis fin
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { demarrer, PORTS } from './amont.mjs';
import { poser } from './maquette.mjs';
import { lancer } from './service.mjs';

const args = process.argv.slice(2), opt = Object.fromEntries(args.filter(a => a.startsWith('--')).map(a => a.slice(2).split(/=(.*)/s))), [jeu = 'calme', ...chemins] = args.filter(a => !a.startsWith('--'));
const n = Number(opt.decalage ?? 0), ports = Object.fromEntries(Object.entries(PORTS).map(([k, p]) => [k, p + n])), amont = await demarrer(jeu, ports);
const maquette = !('plans' in opt) ? null : opt.plans ? { configuration: `[plans]\ndossier = "${opt.plans.replaceAll('\\', '/')}"\n`, arreter() {} } : poser();
const service = await lancer({ port: 8101 + n, ports, horloge: amont.jeu.maintenant, plus: maquette?.configuration });
if (!opt.captures) { console.log(`« ${jeu} » : ${service.base} (Ctrl+C pour finir)`); process.on('SIGINT', async () => { await service.fermer(); maquette?.arreter(); process.exit(0); }); } else {
  const outil = fileURLToPath(new URL('../../docs/dashboards/outils/captures.mjs', import.meta.url)), plus = ['largeurs', 'themes', 'hauteur', 'attendre'].filter(k => opt[k]).map(k => `--${k}=${opt[k]}`);
  const p = spawn(process.execPath, [outil, opt.captures, ...chemins.map(c => service.base + c), ...plus], { stdio: 'inherit' }), code = await new Promise(r => p.once('exit', r));
  await service.fermer(); amont.arreter(); maquette?.arreter(); process.exit(code ?? 1);
}
