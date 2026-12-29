// Climatiseurs : règle suspendue avant le réglage, gestes regroupés, mention, reprise de l'automatique, refus, unité arrêtée.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir();
  const envoyees = () => amont.recu().map(r => `${r.chemin.replace('/api/v1/toshiba/', '')} ${r.corps}`), oublier = () => { amont.recu().length = 0; };
  const page = await ouvrir('/pieces/etage-3-chambre-1'), poignee = '[role="slider"][aria-label="Climatisation, consigne"]', viser = () => page.$eval(poignee, e => e.focus());
  await texte(page, 'Chauffage en marche\\. La règle relance sous 16 °C et s’arrête à 18 °C'); await texte(page, 'Chauffe · Éco 50 %');

  // Trois pas de suite : un seul réglage, la règle suspendue avant.
  let debut = Date.now(); await viser(); for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowLeft');
  await texte(page, 'Ce réglage tient jusqu’à 00:00 \\(prochain créneau\\)', 500); assert.equal(await page.$eval(poignee, e => e.getAttribute('aria-valuenow')), '19', 'la consigne choisie tout de suite');
  await texte(page, 'Manuel jusqu’à 00:00'); dire(`trois pas → règle relue suspendue ${Date.now() - debut} ms`);
  await amont.arrive(2); assert.deepEqual(envoyees(), ['rules/Shorai-31/suspend {"mode":"next_slot"}', 'Shorai-31/command {"target_temp":19}']);
  await texte(page, 'Chauffage en marche\\. Réglage manuel jusqu’à 00:00'); assert.equal(await page.$eval(poignee, e => e.getAttribute('aria-valuenow')), '19'); oublier();

  // Déjà en manuel : la suspension ne repart pas. Puis l'automatique revient.
  await viser(); await page.keyboard.press('ArrowLeft'); await pause(1500); await amont.arrive(1); assert.deepEqual(envoyees(), ['Shorai-31/command {"target_temp":18}']); oublier();
  await page.locator('::-p-text(Reprendre l’automatique)').click(); await texte(page, 'La règle relance sous'); await amont.arrive(1); assert.deepEqual(envoyees(), ['rules/Shorai-31/suspend {"mode":"none"}']); oublier();

  // Feuille : mode, préréglage et ventilation ensemble ; ce qu'ils deviennent est écrit avant.
  await page.goto(`${service.base}/pieces?appareil=toshiba:Shorai-31`); await texte(page, 'L’automatique reprend ensuite'); const bouton = t => page.locator(`.feuille ::-p-xpath(.//button[text()="${t}" or .="${t}"])`).click();
  // Les trois clics partent de la page : commandés d'ici, ils s'étaleraient au-delà des 700 ms du regroupement quand la machine est chargée.
  await page.evaluate(async () => { for (const t of ['Fort', '75 %', '3']) { [...document.querySelectorAll('.feuille button')].find(b => b.textContent === t).click(); await new Promise(f => setTimeout(f, 60)); } });
  await texte(page, 'En manuel jusqu’à 00:00');
  assert.equal(envoyees().length, 2); assert.deepEqual(JSON.parse(envoyees()[1].split(' ')[1]), { fan: 'medium', power_level: 75, preset: 'hi_power' }); oublier();
  await page.locator('::-p-text(Dernières commandes)').click(); await texte(page, 'Fort, 75 %, ventilation 3\\s+confirmée en');

  // Refusé : dit, avec un nouvel essai.
  amont.obeir({ refus: { 'toshiba:Shorai-31': 'unité hors ligne' } }); await bouton('Éco'); await texte(page, 'unité hors ligne'); amont.obeir(); oublier(); await bouton('Réessayer'); await page.waitForFunction(() => !document.querySelector('.feuille .echec-ligne'), { timeout: 5000 });
  await amont.arrive(1); assert.deepEqual(envoyees(), ['Shorai-31/command {"preset":"eco"}']); oublier();

  // Arrêtée : la consigne attend, le mode l'emporte avec lui.
  await page.goto(`${service.base}/pieces?appareil=toshiba:Shorai-33`); await texte(page, 'à la mise en marche'); await page.click('.feuille [aria-label="Un degré de plus"]'); await pause(900); assert.deepEqual(envoyees(), [], 'rien ne part');
  await bouton('Chaud'); await texte(page, 'En manuel jusqu’à 00:00'); assert.deepEqual(JSON.parse(envoyees()[1].split(' ')[1]), { mode: 'heat', power: true, target_temp: 18 }); oublier();
  // Ventilation : pas de consigne à régler.
  await bouton('Ventilation'); await page.waitForFunction(() => document.querySelector('.feuille [aria-label="Un degré de plus"]').disabled, { timeout: 5000 });
};
