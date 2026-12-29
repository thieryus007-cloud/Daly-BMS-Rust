// Caméras (05-cameras-portier.md § 10) : images, directs partagés et bornés, coupure, écran mural, pièce.
export const cameras = 4, duree = 90000;
export default async ({ cam, service, ouvrir, texte, assert, dire, pause }) => {
  const sujet = async () => (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=cameras`)).json()).cameras;
  const tenir = async (quoi, f, ms = 5000) => { const t = Date.now(); while (!(await f())) { if (Date.now() - t > ms) throw new Error(`${quoi} : pas en ${ms} ms`); await pause(50); } return Date.now() - t; };
  const page = await ouvrir('/securite', { isole: true }); await texte(page, 'Caméras'); await texte(page, 'Aucun enregistrement');
  await page.waitForFunction(() => document.querySelectorAll('.cameras img').length === 4 && [...document.querySelectorAll('.cameras img')].every(i => i.naturalWidth === 800)); await texte(page, 'Caméra 1\\s+il y a \\d+ s');
  assert.ok(!/127\.0\.0\.1|http/.test(JSON.stringify(await sujet())), 'aucune adresse vers les pages');
  const avant = await page.$eval('.cameras img', i => i.src); await page.waitForFunction(a => document.querySelector('.cameras img').src !== a, { timeout: 13000 }, avant);

  // Une caméra se tait : trois demandes manquées, et l'écran dit depuis quand.
  cam.taire(4); const muette = texte(page, 'Caméra 4\\s+Pas d’image depuis \\d\\d:\\d\\d', 45000).then(() => page.$$eval('.camera.muette img', l => l.length));

  // Trois écrans, une seule caméra ouverte chez go2rtc par écran servi, et chacun voit le direct bouger.
  const vues = await Promise.all([1, 2, 3].map(() => ouvrir('/securite?camera=cam-1', { isole: true }))); await Promise.all(vues.map(v => texte(v, 'En direct · 3 écrans')));
  await Promise.all(vues.map(async v => { const lire = () => v.evaluate(() => { const i = document.querySelector('.feuille .vif'), c = document.createElement('canvas'); c.width = 80; c.height = 60; const x = c.getContext('2d'); x.drawImage(i, 0, 0, 80, 60); return [...x.getImageData(0, 40, 80, 10).data].reduce((a, b, k) => (a * 31 + b * (k + 1)) % 1e9, 7); }); const a = await lire(); let n = 0; while ((await lire()) === a && n++ < 40) await pause(50); assert.ok(n < 40, 'le direct ne bouge pas'); }));
  assert.equal(cam.directs(1), 3); assert.equal((await sujet())[0].ecrans, 3);
  // Fermer la feuille, fermer l'onglet, cacher la page, changer d'écran : la connexion se ferme.
  await vues[0].keyboard.press('Escape'); const a = await tenir('feuille fermée', () => cam.directs(1) === 2);
  await vues[1].close(); const b = await tenir('onglet fermé', () => cam.directs(1) === 1);
  const cacher = v => vues[2].evaluate(v => { Object.defineProperty(document, 'hidden', { configurable: true, get: () => v }); document.dispatchEvent(new Event('visibilitychange')); }, v);
  await cacher(true); const c = await tenir('page cachée', () => cam.directs(1) === 0); await cacher(false); await tenir('page revue', () => cam.directs(1) === 1);
  await vues[2].evaluate(() => { history.pushState({}, '', '/energie'); dispatchEvent(new PopStateEvent('popstate')); }); const d = await tenir('écran changé', () => cam.directs(1) === 0);
  dire(`connexion fermée : feuille ${a} ms, onglet ${b} ms, page cachée ${c} ms, écran changé ${d} ms`); assert.equal((await sujet())[0].ecrans, 0);

  // Deux caméras en direct au plus ; la troisième dit pourquoi, et repart quand une place se libère.
  const deux = await Promise.all([1, 2].map(n => ouvrir(`/securite?camera=cam-${n}`, { isole: true }))); await Promise.all(deux.map(v => texte(v, 'En direct')));
  await vues[2].goto(`${service.base}/securite?camera=cam-3`); await texte(vues[2], 'Deux directs sont déjà ouverts'); await deux[0].close(); await tenir('place rendue', () => cam.directs(1) === 0);
  await vues[2].evaluate(() => [...document.querySelectorAll('.feuille .btn')].find(x => /Réessayer/.test(x.textContent)).click()); await tenir('direct repris', () => cam.directs(3) === 1);

  // Cinq minutes, ramenées à une seconde et demie : « Toujours là ? ».
  const lente = deux[1]; await lente.evaluateOnNewDocument(() => { const s = window.setTimeout; window.setTimeout = (f, ms, ...x) => s(f, ms === 300000 ? 1500 : ms, ...x); });
  await lente.reload(); await texte(lente, 'Toujours là'); await tenir('direct arrêté', () => cam.directs(2) === 0); await lente.evaluate(() => [...document.querySelectorAll('.feuille .btn')].find(x => x.textContent === 'Continuer').click()); await tenir('direct continué', () => cam.directs(2) === 1); await lente.close();

  // Orientation : réglée sur un écran, vue sur les autres sans recharger, et l'image tient toujours dans son cadre.
  const fiche = await ouvrir('/securite?camera=cam-2', { isole: true, largeur: 390 }); await texte(fiche, 'Orientation'); await page.evaluate(() => { window.__meme = 1; });
  const tenue = p => p.$$eval('.camera', l => l.filter(f => f.querySelector('img')).map(f => { const a = f.getBoundingClientRect(), b = f.querySelector('img').getBoundingClientRect(); return Math.max(a.left - b.left, b.right - a.right, a.top - b.top, b.bottom - a.bottom); }).reduce((x, y) => Math.max(x, y), -1e9));
  const vers = (p, a) => p.waitForFunction(a => [...document.querySelectorAll('.camera')].some(f => f.style.getPropertyValue('--r') === a), { timeout: 5000 }, a), droite = '[aria-label="Tourner de 45° vers la droite"]';
  await fiche.click(droite); const t0 = Date.now(); await vers(page, '45deg'); dire(`orientation vue sur l'autre écran en ${Date.now() - t0} ms`); assert.ok(await tenue(page) < 1 && await tenue(fiche) < 1, 'image tournée hors de son cadre');
  await fiche.evaluate(s => { const b = document.querySelector(s); b.click(); b.click(); }, droite); await vers(page, '135deg'); await texte(fiche, '135°'); assert.ok(await tenue(page) < 1 && await tenue(fiche) < 1);
  await fiche.click('[aria-label="Tourner de 45° vers la gauche"]'); await vers(page, '90deg'); assert.ok(await tenue(fiche) < 1); assert.equal(await page.evaluate(() => window.__meme), 1, 'page rechargée');
  assert.deepEqual((await sujet()).map(c => c.angle), [0, 90, 0, 0]); assert.equal(await fiche.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true); await fiche.close();

  // Mur d'images, pièce, écran de l'entrée.
  await page.evaluate(() => [...document.querySelectorAll('button')].find(x => /Mur d’images/.test(x.textContent)).click()); await page.waitForFunction(() => document.querySelectorAll('.mur-c .camera').length === 4); await page.keyboard.press('Escape'); await page.waitForFunction(() => !document.querySelector('.mur-c'));
  const piece = await ouvrir('/pieces/jardin-4', { isole: true }); await texte(piece, 'Caméra 1'); await piece.goto(`${service.base}/kiosque/entree`); await piece.waitForFunction(() => document.querySelector('.camera-k img')?.naturalWidth === 800); assert.equal(cam.directs(1), 0, 'jamais de direct sur un écran mural'); await piece.close();
  assert.equal(await muette, 1); dire('caméra muette dite et atténuée');

  // Couper : plus une demande, plus une image, sur tous les écrans ; puis rétablir.
  await page.click('[role=switch][aria-label="Couper les caméras"]'); await texte(page, 'aucune image n’est prise'); await texte(vues[2], 'Les caméras sont coupées'); await tenir('directs coupés', () => cam.directs(3) === 0); await pause(700);
  const n = [1, 2, 3].map(cam.demandes); await pause(11500); assert.deepEqual([1, 2, 3].map(cam.demandes), n, 'aucune demande une fois coupées'); assert.equal((await fetch(`${service.base}/api/v1/maison/cameras/cam-1/image`)).status, 503);
  await page.click('[role=switch][aria-label="Couper les caméras"]'); await page.waitForFunction(() => document.querySelectorAll('.cameras img').length >= 3);
  assert.equal((await sujet())[1].angle, 90, 'la coupure garde les orientations');
};
