// Maquette et plans : onglets de Pièces, niveaux isolés, noms qui mènent aux pièces, plans, et ce qui manque se dit.
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import { poser } from '../maquette.mjs';

const PAS = 96; // quarts d'heure, d'hier à maintenant
export const preparer = () => poser();
export default async ({ aide, service, ouvrir, texte, dire, assert }) => {
  const page = await ouvrir('/pieces'); await texte(page, 'Maquette 3D'); const demandes = []; page.on('request', r => demandes.push(new URL(r.url()).pathname));
  const segment = t => page.locator(`::-p-xpath(//button[@role="tab"][text()="${t}"])`).click(), prete = () => page.waitForSelector('.maquette[data-etat="prete"] canvas', { timeout: 20000 });
  const noms = () => page.$$eval('.nom-m', l => l.map(n => [n.querySelector('b').textContent, n.querySelector('a')?.getAttribute('href') ?? null, n.style.visibility])), image = async () => (await (await page.$('.maquette')).screenshot()).toString('base64');
  /** La vue ne change plus : deux images de suite identiques. */
  const posee = async () => { let a = await image(); for (let i = 0; i < 20; i++) { await new Promise(r => setTimeout(r, 120)); const b = await image(); if (a === b) return a; a = b; } throw new Error('la vue bouge sans fin'); };

  await page.locator('nav.onglets a[href="/pieces/maquette"]').click(); await prete(); await texte(page, 'Toute la maison'); await texte(page, 'Toiture : hypothèse'); assert.deepEqual(await noms(), []);
  assert.ok(demandes.includes('/api/v1/maison/plans/maquette.glb')); const entiere = await posee();
  await page.click('.pied-m [role="switch"]'); const ecartee = await posee(); assert.notEqual(ecartee, entiere, 'étages écartés');

  // Un niveau seul : ses noms, ses valeurs ; la pièce s'ouvre, et le retour rend le même niveau.
  await segment('Étage 3'); await texte(page, 'Cloison prévue'); const seul = await posee(); assert.notEqual(seul, ecartee);
  assert.deepEqual(await noms(), [['Chambre 1', '/pieces/etage-3-chambre-1', 'visible'], ['Penderie', null, 'visible']]); assert.match(await page.$eval('.nom-m a', a => a.textContent), /\d,\d°/, 'sa température');
  assert.ok(await page.$$eval('.nom-m', l => { const c = document.querySelector('.maquette').getBoundingClientRect(); return l.every(n => { const r = n.getBoundingClientRect(); return r.left >= c.left && r.right <= c.right && r.top >= c.top && r.bottom <= c.bottom; }); }), 'les noms sont dans la vue');
  await page.click('.maquette button[aria-label="Tourner vers la droite"]'); assert.notEqual(await posee(), seul, 'la maquette tourne');

  // Le temps : hier, la pièce et l'énergie de cet instant ; demain, la seule température prévue ; puis retour au direct.
  const curseur = '[role="slider"][aria-label="Instant montré"]', degres = () => page.$eval('.nom-m a .tab', e => e.textContent).catch(() => null), direct = await degres(); assert.equal(demandes.filter(d => d.endsWith('/historique')).length, 0, 'rien de lu avant le premier geste');
  await page.$eval(curseur, e => e.focus()); await page.keyboard.press('Home'); await texte(page, 'Hier à \\d\\d:\\d\\d'); await texte(page, 'Soleil .* · Maison .* · Batterie \\d'); await page.waitForFunction(d => { const e = document.querySelector('.nom-m a .tab'); return e && e.textContent !== d; }, { timeout: 5000 }, direct);
  await page.keyboard.press('End'); await texte(page, 'Demain à \\d\\d:\\d\\d, prévu'); await page.click('.temps-m .pousse'); await page.waitForFunction(d => document.querySelector('.nom-m a .tab')?.textContent === d, { timeout: 5000 }, direct);
  await page.click('[aria-label="Faire défiler d’hier à demain"]'); await texte(page, 'Hier à'); for (const vu of [-PAS, -PAS + 2]) await page.waitForFunction((c, v) => { const n = Number(document.querySelector(c).getAttribute('aria-valuenow')); return n >= v && n < 0; }, { timeout: 8000 }, curseur, vu); await page.click('.temps-m .pousse');
  await page.click('.nom-m a'); await page.waitForFunction(() => document.querySelector('h1').textContent === 'Chambre 1'); await page.goBack(); await prete(); assert.equal(await page.evaluate(() => location.search), '?niveau=etage-3'); assert.equal((await noms()).length, 2);

  // Les plans suivent le niveau choisi.
  const plan = () => page.waitForFunction(() => { const i = document.querySelector('.plan-m img'); return i?.complete && i.naturalWidth > 0 && i.getAttribute('src'); }).then(h => h.jsonValue());
  await page.locator('nav.onglets a[href="/pieces/plans?niveau=etage-3"]').click(); assert.equal(await plan(), '/api/v1/maison/plans/etage-3.svg'); await segment('Étage 2'); await page.waitForFunction(() => document.querySelector('.plan-m img')?.getAttribute('src').endsWith('etage-2.svg')); await plan();
  assert.equal((await fetch(service.base + await page.$eval('.pied-m a', a => a.getAttribute('href')))).status, 200, 'le PDF');

  // Téléphone : rien ne déborde, ni la page ni les noms.
  const tel = await ouvrir('/pieces/maquette?niveau=etage-3', { largeur: 390, hauteur: 844 }); await tel.waitForSelector('.maquette[data-etat="prete"] canvas', { timeout: 20000 }); await tel.waitForFunction(() => document.querySelector('.nom-m')?.style.visibility === 'visible');
  assert.ok(await tel.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'pas de défilement de côté');

  // Un navigateur sans 3D, un modèle absent : une phrase et les plans. L'Accueil ne charge rien de tout cela.
  const sans = await ouvrir('/'); await sans.evaluateOnNewDocument(() => { const f = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (t, ...a) { return /webgl/.test(t) ? null : f.call(this, t, ...a); }; });
  assert.ok(!(await sans.evaluate(() => performance.getEntriesByType('resource').map(r => r.name))).some(n => /scene-|maquette|\/plans/i.test(n)), 'rien sur l’Accueil');
  await sans.goto(`${service.base}/pieces/maquette?niveau=etage-2`); await texte(sans, 'ne sait pas afficher la maquette'); assert.equal(await sans.$eval('.vide a', a => a.getAttribute('href')), '/pieces/plans?niveau=etage-2');
  rmSync(join(aide.dossier, 'maquette.glb')); await page.goto(`${service.base}/pieces/maquette`); await texte(page, 'La maquette ne se charge pas'); rmSync(join(aide.dossier, 'maquette.json')); await page.goto(`${service.base}/pieces/maquette`); await texte(page, 'Il n’y a pas de maquette sur ce service');
  dire('maquette, plans et replis vérifiés');
};
