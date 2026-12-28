// Accueil : une alarme arrive seule, ordre des blocs, largeurs, vues, états dégradés (ecrans/01-accueil.md § 11).
export const jeu = 'nuit';
const LARGEURS = [360, 390, 768, 820, 1200, 1440, 1920];
const boite = (page, sel) => page.$eval(sel, e => { const r = e.getBoundingClientRect(); return { haut: r.top + scrollY, bas: r.bottom + scrollY }; });
const titres = page => page.$$eval('main h2', l => l.map(e => ({ t: e.innerText.replace(/[\u00a0\u202f]/g, ' '), y: e.getBoundingClientRect().top + scrollY })).sort((a, b) => a.y - b.y).map(x => x.t));
const cliquer = (page, t) => page.locator(`main [role=tab] ::-p-text(${t}), main [role=tab]::-p-text(${t})`).click();

export default async ({ amont, ouvrir, texte, assert, dire, pause }) => {
  const page = await ouvrir('/');
  await texte(page, 'Un point à regarder'); await texte(page, 'Lampe Bain 3 ne répond plus'); await texte(page, 'kWh aujourd’hui'); await texte(page, 'Ch.*Chauffe · 20 °C|Chauffe · \\d\\d °C');
  await texte(page, 'Lave-linge : attendez demain');

  // Une alarme critique : titre, carte et pastille en moins de 7 s.
  const alarme = { regle: 'batterie_basse', description: 'Batterie très basse', severite: 'critical', origine: 'promql', instance: '{}', etiquettes: '', etat: 'active_non_acquittee', active: true, acquittee: false, non_acquittes: 1, depuis_ms: amont.jeu.maintenant() - 60000, valeur: 18, sommeil: null, masquee_par: null };
  const debut = Date.now();
  amont.changer({ cle: 'alertes', chemin: '/resume/a_traiter', valeur: 1 }); amont.changer({ cle: 'alertes', chemin: '/alarmes/-', valeur: alarme });
  await texte(page, 'Une alarme critique', 7000);
  assert.equal(await page.$eval('.rail .pastille-n', e => e.textContent), '1');
  dire(`alarme → écran : ${((Date.now() - debut) / 1000).toFixed(1)} s`);
  assert.equal(await page.$eval('.traiter .item .fort', e => e.textContent), 'Critique : Batterie très basse');

  // Tout l'essentiel tient à 1 440 × 900.
  for (const s of ['.ruban', '.chiffres', '.traiter', '.tuiles']) assert.ok((await boite(page, s)).bas <= 900, `${s} dépasse 900 px`);
  const connexions = await page.evaluate(() => performance.getEntriesByType('resource').filter(r => r.name.includes('/direct')).length);
  assert.ok(connexions <= 2, `une seule connexion au flux (${connexions})`);

  // Ordre des blocs sur téléphone, et aucun débordement de 360 à 1 920 px.
  await Promise.all(LARGEURS.map(async largeur => {
    const p = await ouvrir('/', { largeur, isole: true }); await texte(p, 'Une alarme critique'); await p.waitForSelector('.coupe'); await pause(200);
    const trop = await p.evaluate(() => [document.documentElement.scrollWidth - innerWidth, ...[...document.querySelectorAll('.chiffre .val')].map(e => e.offsetParent ? e.scrollWidth - e.clientWidth : 0)]);
    assert.ok(trop.every(x => x <= 0), `débordement à ${largeur} px : ${trop}`);
    const coupes = await p.$$eval('.piece .nom', l => l.filter(e => e.offsetParent && e.scrollWidth > e.clientWidth).map(e => e.textContent)); assert.deepEqual(coupes, [], `noms de pièces coupés à ${largeur} px`);
    if (largeur === 390) {
      assert.deepEqual(await titres(p), ['À traiter', 'Favoris', 'Lave-linge : attendez demain 10:15', 'Le ruban du jour', 'La maison']);
      // La pastille se pose sur l'icône sans déformer la barre du bas.
      const [avec, sans] = await p.$$eval('.bas a svg', l => l.map(e => e.getBoundingClientRect().top)); assert.ok(Math.abs(avec - sans) < 1, `barre du bas déformée (${avec}, ${sans})`);
      assert.equal(await p.$eval('.bas .pastille-n', e => e.textContent), '1');
      assert.ok((await boite(p, '.traiter')).bas <= (await boite(p, '.chiffres')).haut, 'À traiter avant les chiffres');
    }
    await p.close();
  }));

  // 48 h : le lendemain et ses blocs ; choix gardé.
  await cliquer(page, '48 h'); await page.waitForFunction(() => /demain/.test(document.querySelector('.ruban svg').textContent));
  await page.waitForFunction(() => /Lave-linge/.test(document.querySelector('.ruban svg').textContent) && /Préchauffage|Chauffer|Clim/.test(document.querySelector('.ruban svg').textContent));
  await page.$eval('.ruban svg', e => e.focus()); await page.keyboard.press('ArrowRight'); await texte(page, 'Prévu\\s+Soleil');
  await cliquer(page, 'Température'); await page.waitForFunction(() => /15,6°/.test(document.querySelector('.coupe').textContent));
  await cliquer(page, 'Lumières'); await page.waitForFunction(() => /Allumée/.test(document.querySelector('.coupe').textContent));
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/accueil-48h.png`, fullPage: true });
  await page.reload(); await page.waitForFunction(() => /demain/.test(document.querySelector('.ruban svg')?.textContent ?? ''));

  // Conseil : pourquoi, puis fermé jusqu'à la fin de sa fenêtre.
  await page.locator('.conseil button.lien').click(); await texte(page, 'Calculé par le plan d’énergie');
  await page.locator('.fermer').click(); await page.waitForFunction(() => !document.querySelector('.conseil'));
  await page.reload(); await texte(page, 'Une alarme critique'); assert.equal(await page.$('.conseil'), null);

  // daly-bms-server muet : l'écran le dit et garde le reste.
  amont.changer({ point: 'energie:bilan/maison_w', qualite: 'perimee', ts: amont.jeu.maintenant() - 300000 });
  await texte(page, 'il y a 5 min'); await page.waitForSelector('.chiffre.perime');
};
