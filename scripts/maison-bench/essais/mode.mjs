// Mode de la maison : la carte de l'Accueil, un changement, un refus ; rien quand aucun service ne le publie.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, dire, assert }) => {
  amont.obeir();
  const page = await ouvrir('/'), bouton = t => page.locator(`[role=group][aria-label="Mode de la maison"] ::-p-xpath(.//button[text()="${t}"])`).click();
  const choisi = () => page.$eval('[role=group][aria-label="Mode de la maison"] [aria-pressed="true"]', e => e.textContent);
  await texte(page, 'La maison suit ses réglages habituels'); assert.equal(await choisi(), 'Présent'); await texte(page, 'il y a 2 h · application');

  const debut = Date.now(); await bouton('Absent'); await texte(page, 'chauffage réduit');
  await amont.arrive(1); assert.deepEqual(amont.recu().map(r => [r.chemin, JSON.parse(r.corps)]), [['/api/maison/mode', { mode: 'absent', par: 'application' }]]);
  await page.waitForFunction(() => !document.querySelector('[aria-label="Mode de la maison"] button:disabled'), { timeout: 8000 }); dire(`mode confirmé en ${Date.now() - debut} ms`);
  assert.equal(await choisi(), 'Absent');

  // Refusé : dit, et l'ancien mode revient.
  amont.obeir({ refus: { 'maison:mode': 'service arrêté' } }); await bouton('Nuit'); await texte(page, 'service arrêté'); assert.equal(await choisi(), 'Absent');
  // Ce n'est pas un appareil : sa feuille n'existe pas.
  await page.goto(`${service.base}/appareils?appareil=maison:mode`); await texte(page, 'n’est plus dans la maison');
};
