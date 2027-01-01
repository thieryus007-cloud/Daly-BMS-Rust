// Favoris, nom court, masquer : chaque geste est gardé, l'Accueil suit, un autre écran qui a changé la liste n'est pas écrasé.
export const commandes = true; // le navigateur note le conflit 409 attendu
export default async ({ amont, service, ouvrir, texte, assert }) => {
  const api = `${service.base}/api/v1/maison/preferences`, lire = async c => (await (await fetch(api)).json())[c], ecrire = async (c, version, valeur) => fetch(`${api}/${c}`, { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ version, valeur }) });
  const page = await ouvrir('/'); await texte(page, 'Favoris'); const noms = () => page.$$eval('section .tuiles.deux .tuile .nom', l => l.map(e => e.textContent)), rangs = () => page.$$eval('.ranger li .fort', l => l.map(e => e.textContent)), depart = (await lire('favoris')).valeur;
  await page.evaluate(() => [...document.querySelectorAll('a.lien')].find(a => a.textContent === 'Modifier').click()); await page.waitForSelector('.ranger li'); const avant = await rangs(); assert.equal(avant.length, depart.length); assert.deepEqual(await noms(), avant);
  const attendre = async (f, quoi) => { const t = Date.now(); while (!(await f())) { if (Date.now() - t > 4000) throw new Error(quoi); await new Promise(r => setTimeout(r, 40)); } };
  // Deux gestes rapides se suivent sans se croiser. Clic sur l'élément, pas à une position : la ligne bouge entre les deux.
  const descendre = n => page.$eval(`[aria-label="Descendre ${n}"]`, e => e.click()); await descendre(avant[0]); await descendre(avant[0]); const deux = [avant[1], avant[2], avant[0], ...avant.slice(3)]; await attendre(async () => String(await rangs()) === String(deux), 'ordre changé deux fois'); assert.deepEqual(await noms(), deux, 'l’Accueil suit'); assert.equal((await lire('favoris')).version, 2);
  await page.click(`[aria-label="Retirer ${avant[1]}"]`); await attendre(async () => (await rangs()).length === avant.length - 1, 'retiré');
  // Recherche, puis ajout jusqu'à huit.
  await page.type('.feuille input[type="search"]', 'lampe bain 3'); await page.waitForFunction(() => document.querySelectorAll('.feuille button.rang').length === 1); await page.click('.feuille button.rang'); await attendre(async () => (await rangs()).includes('Bain 3'), 'ajouté'); await page.$eval('.feuille input[type="search"]', e => e.select()); await page.keyboard.press('Backspace');
  while ((await rangs()).length < 8) { const n = (await rangs()).length; await page.click('.feuille button.rang'); await attendre(async () => (await rangs()).length > n, 'ajouté'); }
  await texte(page, '8 favoris au plus : retirez-en un d’abord'); assert.equal(await page.$('.feuille input[type="search"]'), null);
  // Un autre écran change la liste : la sienne revient, et l'écran le dit.
  const p = await lire('favoris'); assert.equal((await ecrire('favoris', p.version, ['matter:18', 'matter:2'])).status, 200); await page.click('.ranger li:nth-child(3) [aria-label^="Retirer"]'); await texte(page, 'La liste a changé sur un autre écran'); assert.deepEqual(await rangs(), ['Bain 3', 'Chambre 1']); assert.deepEqual((await lire('favoris')).valeur, ['matter:18', 'matter:2'], 'rien d’écrasé');
  // Nom court et masquer, dans la feuille de la lampe ; le nom d'origine revient quand on vide le champ.
  await page.goto(`${service.base}/lumieres?appareil=matter:18`); await page.waitForSelector('.feuille .repli'); const ouvrirAffichage = () => page.evaluate(() => { const d = [...document.querySelectorAll('.repli')].find(x => x.querySelector('summary').textContent === 'Affichage'); if (!d.open) d.querySelector('summary').click(); });
  await ouvrirAffichage(); await page.waitForSelector('.champ-nom input:enabled'); await page.type('.champ-nom input', 'Douche du haut et plus'); assert.equal(await page.$eval('.champ-nom input', e => e.value), 'Douche du haut'); await page.keyboard.press('Enter'); await page.waitForFunction(() => document.querySelector('.titre-feuille').textContent === 'Douche du haut');
  await page.$eval('.champ-nom input', e => e.select()); await page.keyboard.press('Backspace'); await page.keyboard.press('Enter'); await page.waitForFunction(() => document.querySelector('.titre-feuille').textContent === 'Bain 3'); assert.deepEqual((await lire('courts')).valeur, {});
  const basculer = n => page.click(`.feuille [role="switch"][aria-label="${n}"]`), tuiles = () => page.$$eval('main .tuile .nom', l => l.map(e => e.textContent)); assert.ok((await tuiles()).includes('Bain 3'));
  await basculer('Masqué des écrans'); await attendre(async () => !(await tuiles()).includes('Bain 3'), 'masquée'); await basculer('Masqué des écrans'); await attendre(async () => (await tuiles()).includes('Bain 3'), 'de retour'); await basculer('Dans les favoris'); await attendre(async () => (await lire('favoris')).valeur.length === 1, 'retirée des favoris');
  // Injoignable depuis longtemps, mais c'est habituel : le réglage arrive au registre.
  await basculer('Absence habituelle'); await attendre(async () => (await lire('intermittents'))?.valeur.includes('matter:18'), 'habituelle');
  assert.deepEqual(amont.recu(), [], 'aucun appareil commandé');
};
