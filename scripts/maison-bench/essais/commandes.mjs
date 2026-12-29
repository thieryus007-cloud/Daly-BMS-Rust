// Commandes d'une lampe et d'une prise : confirmée, refusée, muette, remplacée, protégée ; tuile, feuille, clavier.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir();
  const envoyees = () => amont.recu().map(r => `${r.chemin.replace('/api/v1/matter/nodes/', '').replace('/command', '')} ${JSON.stringify(JSON.parse(r.corps))}`), oublier = () => { amont.recu().length = 0; };
  const poster = (corps, tetes = { 'X-Santuario': '1' }) => fetch(`${service.base}/api/v1/maison/commande`, { method: 'POST', headers: { 'Content-Type': 'application/json', ...tetes }, body: JSON.stringify({ id_client: 'banc', ...corps }) });
  const page = await ouvrir('/lumieres'), tuile = nom => `::-p-xpath(//div[contains(concat(" ",@class," ")," tuile ")][.//a[text()="${nom}"]])`, inter = nom => `[role="switch"][aria-label="${nom}"]`;
  const etat = nom => page.$eval(tuile(nom), e => e.querySelector('.etat').textContent.replace(/[\u00a0\u202f]/g, ' ')), attendre = async (nom, motif, ms = 4000) => { const fin = Date.now() + ms; for (;;) { const e = await etat(nom); if (motif.test(e)) return e; if (Date.now() > fin) throw new Error(`${nom} : « ${e} », attendu ${motif}`); await pause(15); } };
  await texte(page, 'Trois lampes allumées');

  // Confirmée : l'état voulu tout de suite, puis l'état relu.
  let debut = Date.now(); await page.click(inter('Chambre 1')); await attendre('Chambre 1', /Extinction…/, 400); const vu = Date.now() - debut;
  await attendre('Chambre 1', /^Éteinte/); dire(`geste → tuile ${vu} ms, → confirmé ${Date.now() - debut} ms`);
  await amont.arrive(1); assert.deepEqual(envoyees(), ['2 {"action":"off"}']); await texte(page, 'Deux lampes allumées'); oublier();

  // Refusée, puis réessayée.
  amont.obeir({ refus: { 'matter:2': 'appareil injoignable' } });
  await page.click(inter('Chambre 1')); assert.equal(await attendre('Chambre 1', /injoignable/i), 'appareil injoignable');
  amont.obeir(); await page.click('.tuile.echec .encore'); await attendre('Chambre 1', /^82 %/); oublier();

  // Muette : dite au bout de 8 s, la tuile garde la vérité.
  amont.obeir({ sourds: ['matter:2'] }); debut = Date.now();
  await page.click(inter('Chambre 1')); await attendre('Chambre 1', /Pas de réponse/, 10500); const muette = Date.now() - debut;
  assert.ok(muette > 7000 && muette < 10000, `sans réponse après ${muette} ms`); assert.equal(await page.$eval(inter('Chambre 1'), e => e.getAttribute('aria-checked')), 'true', 'toujours allumée'); oublier();

  // Remplacée : deux gestes de suite, le dernier gagne.
  amont.obeir({ delai: 900 }); await page.focus('[role="slider"][aria-label="Chambre 1, luminosité"]');
  await page.keyboard.press('Home'); await pause(450); await page.keyboard.press('End'); await attendre('Chambre 1', /^100 % · /, 6000);
  await amont.arrive(2); assert.deepEqual(envoyees(), ['2 {"action":"brightness","value":1}', '2 {"action":"brightness","value":100}']); oublier();
  // Clavier : cinq pas de suite, une seule commande.
  amont.obeir(); for (let i = 0; i < 5; i++) await page.keyboard.press('ArrowLeft'); await attendre('Chambre 1', /^75 % · /);
  await amont.arrive(1); assert.deepEqual(envoyees(), ['2 {"action":"brightness","value":75}']);
  assert.equal(await page.$eval('[role="slider"][aria-label="Chambre 1, luminosité"]', e => e.getAttribute('aria-valuetext')), '75 pour cent'); oublier();

  // Protégées : refusées par le service, même sans passer par la page.
  for (const [objet, nom] of [['matter:8', 'Frigo 3'], ['matter:25', 'P3']]) { const r = await poster({ objet, cle: 'on', valeur: false }); assert.equal(r.status, 403); assert.match((await r.json()).erreur, /reste toujours alimenté/, nom); }
  assert.equal((await poster({ objet: 'matter:8', cle: 'on', valeur: 'toggle' })).status, 422);
  assert.equal((await poster({ objet: 'matter:1', cle: 'on', valeur: true })).status, 422, 'le garage ne se commande pas');
  assert.equal((await poster({ objet: 'matter:2', cle: 'on', valeur: false }, {})).status, 403, 'sans en-tête de page');
  assert.deepEqual(envoyees(), []);

  // Feuille d'une lampe en couleur : teinte, couleur, pause de l'automatisme, journal.
  await page.goto(`${service.base}/lumieres?appareil=matter:26`); await texte(page, 'Automatismes liés'); await texte(page, 'Historique');
  await page.click('.feuille [aria-label^="bleu, 240"]'); await texte(page, '%\\s*·\\s*bleu'); await page.click('.feuille .segments.choix button:first-child'); await page.waitForFunction(() => /2.700.K, blanc chaud/.test(document.querySelector('.feuille').innerText), { timeout: 4000 });
  await amont.arrive(2); assert.deepEqual(envoyees(), ['26 {"action":"color","hue":240,"saturation":80}', '26 {"action":"color_temp","value":2700}']); oublier();
  await page.click('.feuille .liste [role="switch"]'); await texte(page, 'En pause, '); await amont.arrive(1); assert.deepEqual(envoyees().map(x => x.split(' ')[0]), ['/api/automatismes/veilleuse-nanoleaf/etat']); await pause(400);
  await page.click('.feuille .liste [role="switch"]'); await page.waitForFunction(() => !/n’allume plus/.test(document.querySelector('.feuille').innerText), { timeout: 5000 }); oublier();
  await page.locator('::-p-text(Dernières commandes)').click(); await texte(page, 'Teinte 2 700 K'); await texte(page, 'confirmée en'); await texte(page, 'page /lumieres');
  await page.keyboard.press('Escape'); await page.waitForFunction(() => !location.search && !document.querySelector('.feuille'), { timeout: 2000 });

  // Lave-linge en plein cycle : la coupure se confirme, « Laisser tourner » ne fait rien.
  amont.changer({ point: 'matter:3/power_w', valeur: 420 }); await page.goto(`${service.base}/energie/usages?appareil=matter:3`); await page.waitForFunction(() => /420.W/.test(document.querySelector('.feuille .grand')?.textContent), { timeout: 5000 });
  await page.click('.feuille [role="switch"]'); await texte(page, 'Couper le courant l’arrête'); assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Laisser tourner');
  await page.keyboard.press('Enter'); await pause(300); assert.deepEqual(envoyees(), []);
  await page.click('.feuille [role="switch"]'); await page.click('.fenetre .danger'); await page.waitForFunction(() => document.querySelector('.feuille [role="switch"]').getAttribute('aria-checked') === 'false', { timeout: 3000 }); await amont.arrive(1); assert.deepEqual(envoyees(), ['3 {"action":"off"}']);

  // Une prise protégée n'a pas d'interrupteur.
  await page.goto(`${service.base}/energie/usages?appareil=matter:8`); await texte(page, 'Reste toujours alimenté'); assert.equal(await page.$('.feuille [role="switch"]'), null);
};
