// Confort en été : deux unités rafraîchissent, la troisième ne répond plus, l'unité extérieure dépasse son budget.
export const jeu = 'ete', commandes = true;
export default async ({ amont, service, ouvrir, texte, assert }) => {
  amont.obeir();
  const p = await ouvrir('/confort'), carte = n => p.evaluate(n => [...document.querySelectorAll('.carte')].find(c => c.innerText.includes(n)).innerText.replace(/[\u00a0\u202f]/g, ' '), n);
  await texte(p, 'Deux pièces sont rafraîchies\\. L’unité extérieure dépasse son budget'); await texte(p, 'Hors saison : les règles d’hiver sont en pause');
  assert.ok(!/chauff/i.test(await carte('Shorai-31')), await carte('Shorai-31')); assert.ok(!(await p.evaluate(() => document.body.innerText)).includes('Aérer assécherait'), 'l’air du dehors est plus humide');
  // Injoignable : dernière valeur gardée et dite, rien à commander.
  const muette = await carte('Shorai-33'); assert.match(muette, /Injoignable/); assert.match(muette, /27,0°/);
  await p.goto(`${service.base}/confort?appareil=toshiba:Shorai-33`); await texte(p, 'Injoignable'); await texte(p, 'Cette unité n’est pas pilotée : le réglage reste');
  assert.ok(await p.evaluate(() => [...document.querySelectorAll('.feuille [aria-pressed], .feuille [aria-label="Un degré de plus"]')].every(b => b.disabled)), 'boutons grisés');
  assert.deepEqual(amont.recu(), []);
};
