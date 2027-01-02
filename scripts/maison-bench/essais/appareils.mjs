// Appareils : tout s'ouvre, la recherche ignore accents et abréviations, l'adresse garde les filtres, « habituel » se retire.
export default async ({ amont, service, ouvrir, texte, dire, assert }) => {
  const mettre = (version, valeur) => fetch(`${service.base}/api/v1/maison/preferences/intermittents`, { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ version, valeur }) });
  amont.changer({ point: 'matter:26/on', disponible: false }); assert.equal((await mettre(0, ['matter:26'])).status, 200);
  const page = await ouvrir('/appareils'); await texte(page, '\\d+ appareils, .*répond'); const lignes = () => page.$$eval('.appareils th[scope="row"] a', l => l.map(a => a.textContent)), nombre = (await lignes()).length;
  const attendre = n => page.waitForFunction(x => document.querySelectorAll('.appareils th[scope="row"] a').length === x, { timeout: 3000 }, n);

  // « sdb » et « salle de bain » trouvent les mêmes ; l'adresse suffit à retrouver la liste.
  await page.type('.recherche input', 'sdb'); await page.waitForFunction(n => document.querySelectorAll('.appareils th[scope="row"]').length < n, {}, nombre); const abrege = await lignes(); assert.ok(abrege.length >= 6, abrege.join());
  await page.goto(`${service.base}/appareils?q=${encodeURIComponent('Salle de BAIN')}`); await texte(page, 'appareils,'); assert.deepEqual(await lignes(), abrege); await page.goto(`${service.base}/appareils?q=presence+etage+2`); await texte(page, 'Quelqu’un|Personne'); assert.deepEqual((await lignes()).sort(), ['Bain 2', 'Chambre ét. 2', 'Cuisine 2', 'Escalier 2']);

  // Injoignables : la lampe habituelle y est, puis n'est plus habituelle.
  await page.goto(`${service.base}/appareils?vue=injoignables`); await texte(page, 'Habituel'); await page.locator('::-p-text(Ne plus considérer comme habituel)').click(); await page.waitForFunction(() => !/Ne plus considérer/.test(document.body.innerText), { timeout: 8000 });
  assert.deepEqual((await (await fetch(`${service.base}/api/v1/maison/preferences`)).json()).intermittents.valeur, []); await texte(page, 'Injoignable depuis', 12000);

  // Piles : de la plus basse à la plus haute.
  await page.goto(`${service.base}/appareils?vue=piles`); await texte(page, '%'); const piles = await page.$$eval('.appareils .pile-c .tab', l => l.map(x => parseInt(x.textContent, 10))); assert.ok(piles.length >= 5); assert.deepEqual(piles, [...piles].sort((a, b) => a - b));

  // Chaque feuille s'ouvre et dit quelque chose.
  const objets = amont.jeu.docs.objets.filter(o => o.genre !== 'mode').map(o => o.id), debut = Date.now(); let vues = 0;
  await page.goto(`${service.base}/appareils`); await attendre(nombre);
  for (const id of objets) {
    await page.evaluate(i => { history.replaceState(history.state, '', `/appareils?appareil=${encodeURIComponent(i)}`); dispatchEvent(new PopStateEvent('popstate')); }, id);
    await page.waitForFunction(() => { const f = document.querySelector('.feuille'); return f && !/n’est plus dans la maison/.test(f.innerText) && !f.querySelector('.barriere') && f.innerText.length > 40; }, { timeout: 5000 }).catch(() => { throw new Error(`feuille de ${id}`); }); vues++;
  }
  dire(`${vues} feuilles ouvertes en ${Date.now() - debut} ms`);

  // Téléphone : des rangs, sans défilement de côté.
  const tel = await ouvrir('/appareils', { largeur: 360, hauteur: 780 }); await texte(tel, 'Étage 3'); assert.ok(await tel.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
};
