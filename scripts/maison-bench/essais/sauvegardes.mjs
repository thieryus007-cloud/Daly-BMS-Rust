// Écran Système, sauvegardes : dates, demande suivie jusqu'à sa fin, échec, rotation. Le banc tient le rôle de systemd.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const H = 3600000;
export const commandes = true;
export const preparer = async (_, amont) => {
  const d = mkdtempSync(join(tmpdir(), 'maison-sauv-')).replaceAll('\\', '/');
  for (const x of ['copies/config', 'copies/sdcard', 'etats/historique', 'etats/reglages', 'etats/systeme', 'run', 'demandes']) mkdirSync(join(d, x), { recursive: true });
  const poser = (nom, mo, il_y_a_h) => { const t = (amont.jeu.maintenant() - il_y_a_h * H) / 1000; writeFileSync(join(d, 'copies', nom), Buffer.alloc(mo * 1e6)); utimesSync(join(d, 'copies', nom), t, t); };
  poser('config/config-20261227-0349.tar.zst', 3, 9); poser('config/config-20261226-0351.tar.zst', 3, 33);
  poser('metrics.redb.20261227_042200', 9, 8.6); poser('metrics.redb.20261226_042100', 8, 32.6); poser('metrics.redb.20261225_042100', 7, 56.6); poser('sdcard/pi5-sdcard-20261220_030000.img.zst', 5, 7.4 * 24);
  return { d, poser, configuration: `[sauvegardes]\ncopies = "${d}/copies"\netats = "${d}/etats"\nen_cours = "${d}/run"\ndemandes = "${d}/demandes"\n`, arreter: async () => rmSync(d, { recursive: true, force: true }) };
};
export default async ({ aide: { d, poser }, service, ouvrir, texte, assert, pause }) => {
  const page = await ouvrir('/systeme'), photo = async n => { if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/${n}.png`, fullPage: true }); };
  const api = `${service.base}/api/v1/maison/sauvegardes/`, S = n => `.sauvegarde[aria-label="${n}"] `, b = n => `button[aria-label="Sauvegarder maintenant : ${n}"]`, lire = n => page.$eval(S(n), e => e.innerText.replace(/[\s\u00a0\u202f]+/g, ' ').trim()), REG = 'Réglages et programmes', HIS = 'Historique des mesures';
  const attendre = (n, motif, ms = 5000) => page.waitForFunction((s, m) => new RegExp(m).test(document.querySelector(s)?.innerText.replace(/[\s\u00a0\u202f]+/g, ' ')), { timeout: ms }, S(n), motif);
  /** Ce que font les unités du Pi5 : suivre la demande, travailler, noter le résultat. */
  const debut = (cle, reel) => { mkdirSync(join(d, 'run', `santuario-sauvegarde-${cle}`)); writeFileSync(join(d, 'etats', cle, 'etat.json'), JSON.stringify({ debut: Math.floor(reel / 1000), fin: null, ok: null, message: '' })); };
  const fin = (cle, reel, ok, message = '') => { writeFileSync(join(d, 'etats', cle, 'etat.json'), JSON.stringify({ debut: Math.floor(reel / 1000), fin: Math.floor(reel / 1000) + 1, ok, message })); rmSync(join(d, 'run', `santuario-sauvegarde-${cle}`), { recursive: true }); };

  await texte(page, 'Tout fonctionne\\.'); await attendre(HIS, '\\d\\d:\\d\\d · 9 Mo'); await attendre('Image du système', '\\d\\d:\\d\\d|\\d\\d/12'); await texte(page, '35 Mo de copies, 115 Go libres'); await photo('sauvegardes');
  assert.ok(!(await lire(HIS)).includes('26')); await page.click(`${S(HIS)}.derniere`); await attendre(HIS, 'hier \\d\\d:\\d\\d 8 Mo'); assert.equal(await page.$$eval(`${S(HIS)}.copies li`, l => l.length), 3);

  // « Sauvegarder » : en cours tout de suite, les deux autres attendent, puis la nouvelle copie paraît seule.
  await page.click(b(HIS)); await attendre(HIS, 'En cours…'); const demande = statSync(join(d, 'demandes/historique.demande')).mtimeMs; assert.equal(await page.$eval(b(REG), e => e.disabled), true);
  const deuxieme = await fetch(`${api}reglages`, { method: 'POST', headers: { 'X-Santuario': '1' } }); assert.equal(deuxieme.status, 409); assert.match((await deuxieme.json()).erreur, /« Historique des mesures » est en cours/); assert.ok(!existsSync(join(d, 'demandes/reglages.demande')));
  debut('historique', demande); await pause(2500); assert.match(await lire(HIS), /En cours…/); await photo('sauvegardes-en-cours');
  poser('metrics.redb.20261227_130000', 10, 0); fin('historique', demande, true); await attendre(HIS, 'Sauvegarder Dernière \\d\\d:\\d\\d · 10 Mo'); await texte(page, 'Tout fonctionne\\.');

  // Échec : la raison, la phrase de l'écran ; la demande suivante l'efface.
  await page.click(b(REG)); await attendre(REG, 'En cours…'); const d2 = statSync(join(d, 'demandes/reglages.demande')).mtimeMs; debut('reglages', d2); await pause(300); fin('reglages', d2, false, 'moins de 1 Go libre'); await attendre(REG, 'La dernière a échoué : moins de 1 Go libre\\.'); await texte(page, 'La sauvegarde « Réglages et programmes » a échoué\\.'); await photo('sauvegardes-echec');

  // Rotation : le nombre part au lanceur, avec ses bornes, et ce qui sera effacé est dit avant.
  const garde = () => readFileSync(join(d, 'demandes/historique.garder'), 'utf8'), pas = async (n, sens, voulu) => { await page.click(`${S(n)}button[aria-label="Une copie de ${sens}"]`); await page.waitForFunction((s, v) => document.querySelector(`${s}.garder .fort`)?.textContent === v, { timeout: 4000 }, S(n), voulu); };
  await pas(HIS, 'plus', '4'); assert.equal(garde(), '4'); assert.ok(!/effacées/.test(await lire(HIS))); await pas(HIS, 'moins', '3'); await pas(HIS, 'moins', '2'); assert.equal(garde(), '2'); await attendre(HIS, 'Les 3 plus anciennes seront effacées à la prochaine sauvegarde');
  for (const [cle, corps, code] of [['historique', { garder: 8 }, 422], ['historique', { garder: 0 }, 422], ['autre', { garder: 2 }, 404]]) assert.equal((await fetch(api + cle, { method: 'PUT', headers: { 'X-Santuario': '1', 'Content-Type': 'application/json' }, body: JSON.stringify(corps) })).status, code);
  assert.equal((await fetch(`${api}historique`, { method: 'POST' })).status, 403, 'sans l’en-tête des écrans');

  await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true }); await pause(400); await photo('sauvegardes-390'); assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'débordement');
  // NVMe absent : rien à lancer.
  rmSync(join(d, 'copies'), { recursive: true }); await texte(page, 'aucune sauvegarde possible'); assert.equal(await page.$('.sauvegarde'), null); assert.equal((await fetch(`${api}systeme`, { method: 'POST', headers: { 'X-Santuario': '1' } })).status, 409);
};
