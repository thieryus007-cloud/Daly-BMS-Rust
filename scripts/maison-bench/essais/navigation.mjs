// Coquille : menu, thème gardé, adresse inconnue, liens vers les pages existantes.
export default async ({ ouvrir, texte, assert }) => {
  const plus = await ouvrir('/');
  await texte(plus, 'Le ruban du jour'); await plus.locator('nav a[href="/plus"]').click();
  await texte(plus, 'Pages existantes'); await texte(plus, 'directe');
  await plus.locator('[role="tab"]::-p-text(Sombre)').click();
  assert.equal(await plus.evaluate(() => document.documentElement.dataset.theme), 'sombre');
  await plus.reload(); await texte(plus, 'Pages existantes');
  assert.equal(await plus.evaluate(() => document.documentElement.dataset.theme), 'sombre');
  assert.match(await plus.$eval('a[href*="8092/#/automatismes"]', a => a.href), /^http:\/\/127\.0\.0\.1:8092\//);
  await plus.locator('nav a[href="/"]').click(); await texte(plus, 'Le ruban du jour');
  const inconnue = await ouvrir('/nulle-part'); await texte(inconnue, 'Cet écran n’existe pas');
  // Une page quittée rend sa liaison : dix chargements de suite passent, et le retour en arrière la rouvre.
  for (let i = 0; i < 10; i++) await inconnue.goto(new URL(i % 2 ? '/plus' : '/composants', inconnue.url()).href, { timeout: 5000 });
  await texte(inconnue, 'directe'); await inconnue.goBack(); await texte(inconnue, 'États d’une tuile'); await texte(inconnue, 'Allumée');
};
