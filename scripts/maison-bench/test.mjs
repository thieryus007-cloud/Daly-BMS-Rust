// Parcours réels dans Edge : vrai service, vraie interface, faux amont (docs/dashboards/07-recette.md).
//
//   node test.mjs                 tous les essais
//   node test.mjs direct sources  certains seulement
//
// Avant : `cargo build` (contrib/maison) et `npm run build` (contrib/maison/ui).
import { strict as assert } from 'node:assert';
import { existsSync, readdirSync } from 'node:fs';
import puppeteer from 'puppeteer-core';
import { demarrer } from './amont.mjs';
import { demarrer as poserCameras } from './cameras.mjs';
import { lancer, pause } from './service.mjs';

const EDGE = [process.env.NAVIGATEUR, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/chromium'].find(c => c && existsSync(c));
const voulus = process.argv.slice(2), tous = readdirSync(new URL('essais/', import.meta.url)).map(f => f.replace('.mjs', '')).filter(n => !voulus.length || voulus.includes(n));
/** Un essai qui exporte `commandes = true` a un service où elles sont en service ; il vérifie lui-même ce qui part. `cameras = 4` : autant de caméras dessinées.
 *  `preparer(port)` : ce qu'il lui faut avant le service, avec sa `configuration`. */
const navigateur = await puppeteer.launch({ executablePath: EDGE, headless: true, args: ['--no-first-run', '--disable-gpu', '--enable-unsafe-swiftshader'] });
let port = 18101, echecs = 0;
/** Rien n'attend sans fin : ce qui dure est dit, et la suite continue. */
const borner = (ms, quoi, p) => { let m; return Promise.race([p, new Promise((_, non) => { m = setTimeout(() => non(new Error(`${quoi} : plus de ${ms / 1000} s`)), ms); })]).finally(() => clearTimeout(m)); };

/** Un essai a son amont, son service et ses ports : ils tournent en parallèle. */
async function essai(nom) {
  const n = port++, ports = { daly: 18200 + n * 5 % 1000, hr: 18201 + n * 5 % 1000, em: 18202 + n * 5 % 1000, mqtt: 18203 + n * 5 % 1000 }, lignes = [], nettoyer = [];
  const { default: jouer, jeu = 'calme', commandes = false, cameras = 0, preparer, duree = 60000 } = await import(`./essais/${nom}.mjs`), debut = Date.now();
  try {
    const amont = await demarrer(jeu, ports); nettoyer.push(() => amont.arreter());
    const cam = cameras ? await poserCameras(navigateur, 18204 + n * 5 % 1000, cameras) : null; if (cam) nettoyer.push(() => cam.arreter());
    const aide = preparer ? await preparer(18204 + n * 5 % 1000, amont) : null; if (aide) nettoyer.push(() => aide.arreter());
    const service = await lancer({ port: n, ports, horloge: amont.jeu.maintenant, commandes, radars: aide?.radars, plus: (cam ?? aide)?.configuration }); nettoyer.push(() => service.fermer());
    const contexte = await navigateur.createBrowserContext(), erreurs = []; nettoyer.push(() => contexte.close());
    /** `isole` : la page a son propre navigateur ; à six pages ouvertes, le direct de chacune prendrait toutes les connexions permises vers un serveur. */
    const ouvrir = async (chemin, { largeur = 1440, hauteur = 900, isole = false } = {}) => {
      const page = await (isole ? await navigateur.createBrowserContext().then(c => (nettoyer.push(() => c.close()), c)) : contexte).newPage(); await page.setViewport({ width: largeur, height: hauteur, isMobile: largeur < 768, hasTouch: largeur < 768 });
      page.on('pageerror', e => erreurs.push(e.message)); page.on('console', m => { if (m.type() === 'error' && !(commandes || cameras || preparer ? /ERR_CONNECTION|ERR_INCOMPLETE_CHUNKED|net::ERR|fetching the script|status of (4|50[23])/ : /ERR_CONNECTION|ERR_INCOMPLETE_CHUNKED|net::ERR/).test(m.text())) erreurs.push(m.text()); });
      await page.goto(service.base + chemin, { waitUntil: 'load' }); return page;
    };
    const texte = async (page, motif, ms = 8000) => { try { await page.waitForFunction(m => new RegExp(m).test(document.body.innerText.replace(/[\u00a0\u202f]/g, ' ')), { timeout: ms, polling: 20 }, motif); } catch { throw new Error(`« ${motif} » absent de l’écran :\n${(await page.evaluate(() => document.body.innerText)).slice(0, 900)}`); } };
    await borner(duree, 'essai', jouer({ amont, cam, aide, service, ouvrir, texte, dire: t => lignes.push(`   ${t}`), assert, pause }));
    assert.deepEqual(erreurs, [], 'console du navigateur');
    if (!commandes) assert.deepEqual(amont.recu(), [], 'aucune écriture vers l’amont');
    console.log(`✓ ${nom} (${((Date.now() - debut) / 1000).toFixed(1)} s)`);
  } catch (e) { echecs++; console.log(`✗ ${nom} : ${e.stack ?? e}`); }
  for (const f of nettoyer.reverse()) await borner(5000, 'fermeture', f()).catch(e => lignes.push(`   ${e.message} : ${f}`));
  lignes.forEach(l => console.log(l));
}
// Huit à la fois : au-delà, le navigateur ralentit et les délais mesurés ne disent plus rien.
// `direct` mesure des dixièmes de seconde : il passe après les autres, sans voisin.
// Ceux-là attendent près d'une minute : ils partent les premiers.
const longs = ['systeme-coupure', 'kiosque-nuit', 'cameras'], file = [...tous.filter(n => longs.includes(n)), ...tous.filter(n => n !== 'direct' && !longs.includes(n))]; await Promise.all(Array.from({ length: 8 }, async () => { while (file.length) await essai(file.shift()); }));
if (tous.includes('direct')) await essai('direct');
// Edge met parfois plus d'une minute à se fermer : les essais sont finis, on n'attend pas.
await Promise.race([navigateur.close().catch(() => {}), pause(3000)]); navigateur.process()?.kill();
process.exit(echecs ? 1 : 0);
