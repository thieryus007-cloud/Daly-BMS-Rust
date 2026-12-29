// Écran Automatismes : thèmes, feuille, journal, pause visible partout, commande forgée refusée, pause faite ailleurs.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, assert, pause }) => {
  amont.obeir(); const envoyees = () => amont.recu().map(r => `${r.chemin} ${r.corps}`), oublier = () => { amont.recu().length = 0; };
  const page = await ouvrir('/automatismes'), rangs = '.autos .rang'; await texte(page, '24 en service\\. Prochain : ');
  const compter = s => page.$$eval(s, l => l.length), vue = async (t, n) => { await page.locator(`.filtres button ::-p-text(${t})`).click(); await page.waitForFunction((s, x) => document.querySelectorAll(s).length === x, { timeout: 2000 }, rangs, n); };
  assert.equal(await compter(rangs), 24); await vue('À l’arrêt', 11); await vue('Tous', 35); await vue('En service', 24);
  // Treize interrupteurs, jamais sur un prioritaire ; aucun identifiant à l'écran.
  assert.equal(await compter(`${rangs} [role="switch"]`), 13); assert.equal(await page.$$eval(rangs, l => l.filter(e => /Prioritaire/.test(e.textContent) && e.querySelector('[role="switch"]')).length), 0);
  assert.deepEqual(await page.$$eval(rangs, l => l.map(e => e.textContent).filter(t => /-programme|-canal\d|toshiba:|matter:|lg:/.test(t))), []);

  assert.deepEqual(await page.$$eval('.theme-a', l => l.map(e => `${e.querySelector('h2').textContent} ${e.querySelectorAll('.rang').length}`)), ['Lumières 7', 'Climatisation 5', 'Eau chaude 1', 'Musique et annonces 4', 'Appareils 4', 'Énergie 1', 'Surveillance 2']);

  // Feuille d'un programme prioritaire : journal en phrases, sans adresse réseau, sans interrupteur.
  await page.goto(`${service.base}/automatismes?automatisme=chauffe-eau-programme`); await texte(page, 'Derniers déclenchements'); await texte(page, '12 évaluations sans effet');
  const feuille = await page.$eval('.feuille', e => e.innerText); assert.ok(!/192\.|API/.test(feuille), 'aucune adresse'); assert.match(feuille, /Prioritaire/); assert.match(feuille, /minimum pour chauffer/);
  // Commande forgée vers un prioritaire ou une sécurité : refusée, rien ne part.
  const forger = id => fetch(`${service.base}/api/v1/maison/commande`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ objet: `automatisme:${id}`, cle: 'etat', valeur: 'inactif', id_client: 'x' }) }).then(r => r.status);
  assert.deepEqual([await forger('chauffe-eau-programme'), await forger('bouilloire-programme'), await forger('surveillance-froid')], [422, 422, 422]); assert.deepEqual(envoyees(), []);

  // Une pause : dite dans la liste, dans la phrase et dans la feuille de l'appareil ; puis remise.
  await page.goto(`${service.base}/automatismes`); await texte(page, '24 en service'); const nano = '[role="switch"][aria-label^="Veilleuse"]';
  await page.click(nano); await texte(page, '23 en service\\. Un en pause\\.', 5000); await amont.arrive(1); assert.deepEqual(envoyees(), ['/api/automatismes/veilleuse-nanoleaf/etat {"etat":"inactif"}']); oublier();
  assert.equal(await compter(rangs), 24, 'il reste dans « En service »'); await texte(page, 'En pause, ');
  await page.goto(`${service.base}/lumieres?appareil=matter:26`); await texte(page, 'Automatismes liés'); await texte(page, 'En pause, '); await page.locator('.feuille .autos a.etire').click(); await texte(page, 'Ce qu’il fait'); await texte(page, 'jusqu’à ce qu’il soit remis en service');
  await page.click(`.feuille ${nano}`); await pause(900); await amont.arrive(1); assert.deepEqual(envoyees(), ['/api/automatismes/veilleuse-nanoleaf/etat {"etat":"actif"}']); assert.equal(await page.$eval(`.feuille ${nano}`, e => e.getAttribute('aria-checked')), 'true'); oublier();
  // Une pause faite dans la page existante se voit ici sans recharger.
  await page.goto(`${service.base}/automatismes`); await texte(page, '24 en service'); amont.jeu.docs.automatismes.automatismes.find(a => a.id === 'presence-sdb2').etat = 'inactif'; await texte(page, '23 en service\\. Un en pause\\.', 25000);
};
