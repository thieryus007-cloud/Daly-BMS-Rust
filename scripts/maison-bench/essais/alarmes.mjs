// Alarmes : apparition, « J’ai vu », retour à la normale, sommeil et réveil, instance à caractères spéciaux, refus, 40 à la fois.
export const jeu = 'alarme', commandes = true;
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir();
  const INSTANCE = '{"é":"a:b/c \\"d\\" & %20","n":1}', corps = () => amont.recu().map(r => [r.chemin.replace('/api/v1/alerts/', ''), JSON.parse(r.corps)]), oublier = () => { amont.recu().length = 0; };
  const absent = (page, motif, ms = 9000) => page.waitForFunction(m => !new RegExp(m).test(document.body.innerText.replace(/[\u00a0\u202f]/g, ' ')), { timeout: ms, polling: 50 }, motif);
  const ligne = nom => `::-p-xpath(//div[contains(@class,"item")][.//*[contains(normalize-space(.),"${nom}")]])`, bouton = (nom, t) => `::-p-xpath(//div[contains(@class,"item")][.//*[contains(normalize-space(.),"${nom}")]]//button[text()="${t}"])`;
  const page = await ouvrir('/alarmes'); await texte(page, 'Deux points à traiter'); await texte(page, 'Batterie 360 Ah · 84 mV'); await texte(page, '18 %');
  assert.equal(await page.$eval('.rail a[href="/alarmes"] .pastille-n', e => `${e.textContent} ${e.className}`), '2 pastille-n critique');

  // Ailleurs, l'alarme critique se voit et s'annonce ; ni sur l'Accueil ni ici.
  assert.equal(await page.$('.alerte'), null); const autre = await ouvrir('/confort', { isole: true }); await autre.waitForSelector('.alerte'); assert.match(await autre.$eval('.alerte', e => e.textContent), /Batterie très basse/);
  assert.equal(await autre.$eval('#annonces', e => e.textContent), 'Alarme critique : Batterie très basse.');

  // Cycle complet d'une alarme à l'instance difficile.
  amont.lever({ regle: 'essai', instance: INSTANCE, description: 'Essai du banc', etiquettes: 'n=1' }); await texte(page, 'Trois points à traiter');
  assert.ok(await page.$(ligne('Essai du banc'))); await page.click(bouton('Essai du banc', 'J’ai vu')); await texte(page, 'Actives, déjà vues'); await texte(page, 'Deux points à traiter');
  await amont.arrive(1); assert.deepEqual(corps(), [['etat/acquitter', { regle: 'essai', instance: INSTANCE }]], 'instance rendue à l’identique'); oublier();
  amont.baisser({ regle: 'essai', instance: INSTANCE }); await absent(page, 'Actives, déjà vues'); await texte(page, 'Terminées depuis 7 jours'); await texte(page, 'Essai du banc'); 

  // Sommeil d'une heure, puis réveil.
  await page.click(bouton('Écart de cellules élevé', 'Plus tard')); await page.click(bouton('Écart de cellules élevé', '1 h')); await texte(page, 'En sommeil'); await texte(page, 'jusqu’à 15:0');
  await amont.arrive(1); assert.deepEqual(corps().map(x => [x[0], x[1].duree_s]), [['etat/sommeil', 3600]]); oublier();
  await page.click(bouton('Écart de cellules élevé', 'Réveiller')); await absent(page, 'En sommeil'); await texte(page, 'Deux points à traiter'); await amont.arrive(1); assert.deepEqual(corps(), [['silences/1/expire', {}]]); oublier();

  // Autre durée, avec un motif ; une alarme déjà vue se met aussi en sommeil.
  await page.click(bouton('Écart de cellules élevé', 'Plus tard')); await page.click(bouton('Écart de cellules élevé', 'Autre…')); await page.select('.sommeil-l select', '1800'); await page.type('.sommeil-l input', 'capteur en panne');
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/alarmes-sommeil.png` });
  await page.click(bouton('Écart de cellules élevé', 'Mettre en sommeil')); await texte(page, 'capteur en panne'); await amont.arrive(1); assert.deepEqual(corps().map(x => [x[1].duree_s, x[1].motif]), [[1800, 'capteur en panne']]); oublier();
  await page.click(bouton('Écart de cellules élevé', 'Réveiller')); await absent(page, 'En sommeil'); await amont.arrive(1); oublier();

  // Trois alarmes finies sans avoir été vues : une seule action, et les actives restent à traiter.
  for (const n of [1, 2, 3]) { amont.lever({ regle: `breve_${n}`, description: `Brève ${n}` }); amont.baisser({ regle: `breve_${n}`, instance: '{}' }); }
  await texte(page, 'Cinq points à traiter'); await page.locator('::-p-text(J’ai vu les 3 terminées)').click(); await texte(page, 'Deux points à traiter'); await amont.arrive(1); assert.deepEqual(corps(), [['etat/acquitter', { revenues: true }]]); oublier();

  // Maintenance d'une batterie : filtre, durée, motif obligatoire.
  await page.locator('::-p-xpath(//button[text()="Mettre en maintenance"])').click(); await page.waitForSelector('#m-sur'); await page.click('.formulaire button[type="submit"]'); await pause(300); assert.deepEqual(corps(), [], 'sans motif, rien ne part');
  await page.select('#m-sur', 'bms_id="0x02"'); await page.type('#m-motif', 'Cellule remplacée');
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/alarmes-maintenance.png`, fullPage: true });
  await page.click('.formulaire button[type="submit"]'); await texte(page, 'Maintenance enregistrée'); await texte(page, 'Une mise en sommeil dure encore');
  await amont.arrive(1); assert.deepEqual(corps(), [['silences', { matchers: ['bms_id="0x02"'], duration_secs: 14400, comment: 'Cellule remplacée' }]]); oublier();

  // Refus : dit sur la ligne, l'alarme reste.
  const critique = 'alarme:batterie_basse:{}'; amont.obeir({ refus: { [critique]: 'règle inconnue' } }); await page.click(bouton('Batterie très basse', 'J’ai vu')); await texte(page, '[Rr]ègle inconnue'); await texte(page, 'Deux points à traiter');
  amont.obeir(); await autre.click('.alerte button'); await autre.waitForFunction(() => !document.querySelector('.alerte'), { timeout: 9000 }); await absent(page, 'Deux points à traiter'); oublier();

  // Quarante d'un coup : l'Accueil en montre trois.
  const debut = Date.now(); for (let i = 0; i < 39; i++) amont.lever({ regle: `serie_${i}`, description: `Alarme de série ${i}` });
  await texte(page, '40 points à traiter'); assert.equal(await page.$$eval('.traiter .item', l => l.length), 41, 'quarante à traiter, une déjà vue'); dire(`40 alarmes affichées en ${Date.now() - debut} ms`);
  const image = await page.evaluate(() => new Promise(ok => { const t = performance.now(); let n = 0, pire = 0, avant = t; const f = x => { pire = Math.max(pire, x - avant); avant = x; window.scrollBy(0, 40); if (n++ < 40) requestAnimationFrame(f); else ok(pire); }; requestAnimationFrame(f); })); dire(`défilement, pire image ${Math.round(image)} ms`); assert.ok(image < 200);
  const accueil = await ouvrir('/', { isole: true }); await texte(accueil, 'Et 37 autres'); assert.equal(await accueil.$$eval('.traiter .item', l => l.length), 3);
  await pause(100); assert.deepEqual(corps(), []); assert.ok(service.base);
};
