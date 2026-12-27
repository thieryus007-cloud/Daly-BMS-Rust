// Coquille : menu, thème gardé, adresse inconnue, liens vers les pages existantes.
export default async ({ ouvrir, texte, assert }) => {
  const plus = await ouvrir('/');
  await texte(plus, 'Le ruban du jour'); await plus.locator('nav a[href="/plus"]').click();
  await texte(plus, 'Pages existantes'); await texte(plus, 'directe');
  await plus.locator('::-p-text(Sombre)').click();
  assert.equal(await plus.evaluate(() => document.documentElement.dataset.theme), 'sombre');
  await plus.reload(); await texte(plus, 'Pages existantes');
  assert.equal(await plus.evaluate(() => document.documentElement.dataset.theme), 'sombre');
  assert.match(await plus.$eval('a[href*="8092/#/automatismes"]', a => a.href), /^http:\/\/127\.0\.0\.1:8092\//);
  await plus.locator('nav a[href="/"]').click(); await texte(plus, 'Le ruban du jour');
  const inconnue = await ouvrir('/nulle-part'); await texte(inconnue, 'Cet écran n’existe pas');
};
