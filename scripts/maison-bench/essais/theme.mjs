// Clair ou sombre d'un appui, sur chaque page ; le choix vaut pour toutes, onglets ouverts compris. Musique reste sombre sans changer ce choix.
export default async ({ ouvrir, texte, assert }) => {
  const theme = p => p.evaluate(() => document.documentElement.dataset.theme), devenir = (p, t) => p.waitForFunction(x => document.documentElement.dataset.theme === x, { timeout: 2000 }, t);
  const page = await ouvrir('/'); await texte(page, 'Le ruban du jour'); await page.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'light' }]); await devenir(page, 'clair');
  const chemins = await page.$$eval('nav a[href^="/"]', l => [...new Set(l.map(a => a.getAttribute('href')))]); assert.ok(chemins.length >= 4);
  let attendu = 'clair';
  for (const c of [...chemins.filter(x => x !== '/musique'), '/automatismes', '/energie/historique', '/composants']) { await page.goto(new URL(c, page.url()).href); await page.waitForSelector('h1'); assert.equal(await theme(page), attendu, `${c} : choix gardé`); attendu = attendu === 'clair' ? 'sombre' : 'clair'; await page.click('.rail .theme'); await devenir(page, attendu); }
  if (attendu === 'sombre') { await page.click('.rail .theme'); await devenir(page, attendu = 'clair'); }
  await page.click('nav a[href="/musique"]'); await devenir(page, 'sombre'); assert.equal(await page.$('.rail button.theme'), null); await page.click('nav a[href="/lumieres"]'); await devenir(page, 'clair');
  // Sur téléphone, le bouton est dans l'en-tête ; un autre onglet suit sans rechargement.
  const tel = await ouvrir('/energie', { largeur: 390, hauteur: 844 }); await tel.waitForSelector('.theme-tel'); await tel.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'light' }]); await devenir(tel, attendu);
  await tel.click('.theme-tel'); const autre = attendu === 'clair' ? 'sombre' : 'clair'; await devenir(tel, autre); await devenir(page, autre);
  // Revenu à l'aspect de l'appareil : c'est de nouveau lui qui décide.
  if (autre === 'sombre') { await tel.click('.theme-tel'); await devenir(tel, 'clair'); }
  await tel.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: 'dark' }]); await devenir(tel, 'sombre');
};
