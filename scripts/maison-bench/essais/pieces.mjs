// Pièces : la coupe mène à chaque pièce, l'ampoule commande, la composition suit le registre, une pièce vide le dit.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, assert }) => {
  amont.obeir();
  const page = await ouvrir('/pieces'); await texte(page, 'Quelqu’un|Personne en ce moment'); const titres = () => page.$$eval('main section h2, main .carte h2', l => l.map(x => x.textContent));
  const zones = await page.$$eval('.coupe a.etire', l => l.map(a => a.getAttribute('href'))); assert.ok(zones.length >= 20, `${zones.length} pièces`); assert.equal(await page.$('nav.onglets'), null, 'sans maquette sur le service, pas d’onglet'); assert.ok(await page.$$eval('.coupe .piece', l => l.every(p => p.scrollWidth <= p.clientWidth + 1)), 'rien ne déborde');

  // L'ampoule de la vue « Lumières » commande sans ouvrir la pièce.
  await page.locator('::-p-xpath(//button[@role="tab"][text()="Lumières"])').click(); await page.click('.ampoule[aria-label="Éteindre, Chambre 1"]'); await page.waitForSelector('.ampoule[aria-label="Allumer, Chambre 1"]', { timeout: 3000 });
  await amont.arrive(1); assert.deepEqual(amont.recu().map(r => `${r.chemin} ${r.corps}`), ['/api/v1/matter/nodes/2/command {"action":"off"}']); assert.equal(await page.evaluate(() => location.pathname), '/pieces');
  await page.click('.ampoule[aria-label="Allumer, Chambre 1"]'); await page.waitForSelector('.ampoule[aria-label="Éteindre, Chambre 1"]', { timeout: 3000 });

  // Une pièce : ses cartes, ses noms courts, ses voisines.
  await page.locator('.coupe a[href="/pieces/etage-3-chambre-1"]').click(); await texte(page, 'Étage 3'); assert.equal(await page.$eval('h1', e => e.textContent), 'Chambre 1'); await texte(page, 'relance sous 16');
  assert.deepEqual(await titres(), ['Climatisation', 'Température', 'Lumière', 'Capteurs']); assert.equal(await page.$eval('.tuile .nom', e => e.textContent), 'Lampe');
  await page.locator('nav.onglets a[href="/pieces/etage-3-salle-de-bain"]').click(); await page.waitForFunction(() => document.querySelector('h1').textContent === 'Salle de bain', { timeout: 3000 }); assert.deepEqual(await titres(), ['Lumière', 'Capteurs']);

  // Les 23 zones s'ouvrent ; la technique résume, une pièce vide le dit, une adresse inconnue aussi.
  for (const z of zones) { await page.goto(service.base + z); await page.waitForFunction(() => document.querySelector('.entete p')?.textContent.trim().length > 0 || document.querySelector('main section h2'), { timeout: 5000 }); assert.equal(await page.$('.barriere'), null, z); }
  await page.goto(`${service.base}/pieces/etage-4-technique`); await texte(page, 'Source du commutateur'); assert.deepEqual((await titres()).slice(0, 2), ['Batteries', 'Énergie']);
  await page.goto(`${service.base}/pieces/etage-4-cuisine`); await texte(page, 'Aucun appareil dans cette pièce'); await page.goto(`${service.base}/pieces/inconnue`); await texte(page, 'Cette pièce n’existe pas');

  // Téléphone : la lumière d'abord, puis la climatisation.
  const tel = await ouvrir('/pieces/etage-3-chambre-1', { largeur: 390, hauteur: 844 }); await texte(tel, 'relance sous 16');
  assert.deepEqual(await tel.$$eval('main .pile > section', l => l.map(c => [c.getBoundingClientRect().top, c.querySelector('h2')?.textContent]).sort((a, b) => a[0] - b[0]).map(x => x[1])), ['Lumière', 'Climatisation', 'Température', 'Capteurs']);
  assert.ok(await tel.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'pas de défilement de côté');
};
