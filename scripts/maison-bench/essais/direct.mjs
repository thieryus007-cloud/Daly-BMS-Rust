// Flux direct : délai d'une lampe jusqu'à l'écran, coupure et reprise du service sans recharger la page.
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  const page = await ouvrir('/composants');
  await texte(page, 'États d’une tuile'); await texte(page, 'Allumée');
  assert.equal(await page.title(), 'Composants · Maison');

  // Une lampe change : le message MQTT réveille le relevé, le delta arrive à l'écran.
  const delais = [];
  for (let i = 0; i < 20; i++) {
    const allumee = i % 2 === 1, debut = performance.now();
    amont.changer({ point: 'matter:2/on', valeur: allumee });
    await page.waitForFunction(m => document.querySelector('.etats .etat')?.textContent === m, { timeout: 5000, polling: 10 }, allumee ? 'Allumée' : 'Éteinte');
    delais.push(performance.now() - debut); await pause(450 + 37 * (i % 5));
  }
  delais.sort((a, b) => a - b); dire(`lampe → écran : médiane ${Math.round(delais[9])} ms, 95ᵉ centile ${Math.round(delais[18])} ms`);
  assert.ok(delais[18] <= 700, 'lampe → écran en 700 ms');

  // Service arrêté puis relancé : bandeau, puis reprise sans recharger.
  await page.evaluate(() => { window.memePage = true; });
  await service.arreter(); await texte(page, 'Liaison coupée depuis', 9000);
  amont.changer({ point: 'matter:2/on', valeur: false });
  await service.demarrer(); await texte(page, 'Éteinte', 20000);
  await page.waitForFunction(() => !document.querySelector('.bandeau'), { timeout: 5000 });
  assert.equal(await page.evaluate(() => window.memePage), true, 'la page ne s’est pas rechargée');
};
