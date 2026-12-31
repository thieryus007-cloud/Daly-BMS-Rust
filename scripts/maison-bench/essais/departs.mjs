// Départs du tableau (Tongou, voies du Shelly des DEYE) : couper demande toujours, remettre en marche part aussitôt.
export const commandes = true;
/** Comme sur le Pi5 : ces relais appartiennent à home-rules, et General y est protégé des automatismes. */
export const preparer = async (_, amont) => {
  for (const id of ['tasmota:3/relais', 'shelly:1/canal1_relais', 'shelly:1/canal2_relais']) amont.jeu.docs.registre.points.find(p => p.id === id).commande = { proprietaire: 'home-rules', actions: ['on', 'off'] };
  const o = amont.jeu.docs.objets, l = Array.isArray(o) ? o : o.objets; l.find(x => x.id === 'tasmota:3').protege = true;
  // Le départ du chauffe-eau : même relais que General, à son nom.
  const copier = (liste, cle) => liste.push(...liste.filter(x => x[cle].startsWith('tasmota:3') && !/^tasmota:3\d/.test(x[cle])).map(x => ({ ...x, [cle]: x[cle].replace('tasmota:3', 'tasmota:6'), ...(x.objet && { objet: 'tasmota:6' }) })));
  copier(amont.jeu.docs.registre.points, 'id'); copier(amont.jeu.docs.valeurs.valeurs, 'point'); copier(l, 'id');
  return { arreter: () => {} };
};
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir();
  const envoyees = () => amont.recu().map(r => `${r.source} ${r.chemin.replace('/api/v1/', '')} ${r.corps}`), oublier = () => { amont.recu().length = 0; };
  const inter = '.feuille [role="switch"]', coche = (page, i) => page.$$eval(inter, (l, n) => l[n].getAttribute('aria-checked'), i), attendre = (page, i, v) => page.waitForFunction((s, n, x) => document.querySelectorAll(s)[n]?.getAttribute('aria-checked') === x, { timeout: 4000 }, inter, i, v);

  // Un Tongou, même protégé des automatismes : la fenêtre dit la puissance et le risque ; Entrée ne coupe pas.
  const page = await ouvrir('/energie/usages?appareil=tasmota:3'); await texte(page, 'Marche'); await page.waitForSelector(`${inter}:not([aria-disabled="true"]):not([disabled])`, { timeout: 5000 });
  assert.equal(await coche(page, 0), 'true'); await page.click(inter); await texte(page, 'Couper « Général » \\?'); await texte(page, '100 W en ce moment'); await texte(page, 'au tableau');
  assert.equal(await page.evaluate(() => document.activeElement.textContent), 'Laisser en marche');
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/depart-couper.png` });
  await page.keyboard.press('Enter'); await pause(300); assert.deepEqual(envoyees(), []); assert.equal(await coche(page, 0), 'true');
  await page.click(inter); await page.waitForSelector('.fenetre .danger'); await page.click('.fenetre .danger'); await attendre(page, 0, 'false'); await amont.arrive(1);
  assert.deepEqual(envoyees(), ['daly tasmota/3/control {"state":"off"}']); oublier(); await pause(900);
  await page.click(inter); await attendre(page, 0, 'true'); await amont.arrive(1); assert.deepEqual(envoyees(), ['daly tasmota/3/control {"state":"on"}'], 'remettre en marche ne demande rien'); oublier(); await pause(900);
  await page.locator('::-p-text(Dernières commandes)').click(); await texte(page, 'Coupure'); await texte(page, 'confirmée en');

  // Le départ du chauffe-eau dit ce qu'il arrête, pas une phrase passe-partout.
  await page.goto(`${service.base}/energie/usages?appareil=tasmota:6`); await page.waitForSelector(`${inter}:not([disabled])`, { timeout: 5000 }); await texte(page, 'Départ LG'); await page.click(inter);
  await texte(page, 'Couper « Départ LG » \\?'); await texte(page, 'il ne chauffera plus l’eau'); await page.keyboard.press('Enter'); await pause(300); assert.deepEqual(envoyees(), []);

  // Un départ que home-rules ne pilote pas reste au tableau, à l'écran comme au service.
  await page.goto(`${service.base}/energie/usages?appareil=tasmota:4`); await texte(page, 'Se commande au tableau électrique'); assert.equal(await page.$(inter), null);
  const poster = corps => fetch(`${service.base}/api/v1/maison/commande`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ id_client: 'banc', ...corps }) });
  assert.equal((await poster({ objet: 'tasmota:4', cle: 'relais', valeur: false })).status, 422); assert.equal((await poster({ objet: 'tasmota:3', cle: 'relais', valeur: 'off' })).status, 422);

  // Les deux voies des DEYE, chacune pour elle ; la seconde est le canal 1 du Shelly.
  await page.goto(`${service.base}/energie/usages?appareil=shelly:1`); await texte(page, 'DEYE-1 \\(voie 2\\)'); await page.waitForFunction(s => document.querySelectorAll(s).length === 2, { timeout: 5000 }, inter);
  await (await page.$$(inter))[1].click(); await texte(page, 'Couper « DEYE-1 \\(voie 2\\) » \\?'); await texte(page, 'même quand le soleil revient'); await page.click('.fenetre .danger'); await attendre(page, 1, 'false'); await amont.arrive(1);
  assert.deepEqual(envoyees(), ['daly shelly/1/channel/1/control {"state":"off"}']); assert.equal(await coche(page, 0), 'true', 'l’autre voie ne bouge pas'); oublier(); await pause(900);
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/depart-deye.png` });

  // Règle en coupure : la voie est rendue, l'écran dit qu'elle attendra.
  amont.changer({ cle: 'regles', chemin: '/deye/on', valeur: false }); amont.obeir({ sourds: ['shelly:1'] });
  await texte(page, 'La règle tient les DEYE coupés', 30000); const debut = Date.now(); await (await page.$$(inter))[1].click(); await amont.arrive(1); assert.deepEqual(envoyees(), ['daly shelly/1/channel/1/control {"state":"on"}']);
  await attendre(page, 1, 'false').catch(async () => { throw new Error(`l'écran montre encore « marche » : ${await coche(page, 1)}`); }); assert.equal(await page.$('.feuille .echec'), null); dire(`voie rendue, règle en coupure : ${Date.now() - debut} ms`);
};
