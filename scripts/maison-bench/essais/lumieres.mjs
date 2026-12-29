// Écran Lumières : tout éteindre avec une lampe muette, annuler, geste vertical sur un curseur, étage, liaison coupée.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, assert, pause }) => {
  const envoyees = () => amont.recu().map(r => `${r.chemin.match(/\d+(?=\/command)/)} ${JSON.parse(r.corps).action}`).sort(), oublier = () => { amont.recu().length = 0; };
  amont.obeir({ sourds: ['matter:2'] });
  const page = await ouvrir('/lumieres', { largeur: 390, hauteur: 844 }); await texte(page, 'Trois lampes allumées');
  await page.locator('::-p-text(Tout éteindre)').click(); await texte(page, 'Extinction de 3 lampes');
  await texte(page, '2 lampes éteintes, Chambre 1 ne répond pas', 11000); await amont.arrive(3); assert.deepEqual(envoyees(), ['18 off', '2 off', '26 off']); oublier();
  await page.locator('.annonce button').click(); await texte(page, 'Trois lampes allumées'); await amont.arrive(2); assert.deepEqual(envoyees(), ['18 on', '26 on'], 'seules les lampes éteintes par le geste'); oublier();
  await pause(500); assert.equal(await page.$('.annonce'), null);

  // Un geste vertical sur un curseur fait défiler la page ; un geste horizontal règle.
  amont.obeir(); const c = await page.createCDPSession(), glisser = async (x, y, dx, dy) => { const t = (type, i) => c.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: x + (dx * i) / 12, y: y + (dy * i) / 12 }] }); await t('touchStart', 0); for (let i = 1; i <= 12; i++) { await t('touchMove', i); await pause(12); } await t('touchEnd'); };
  const boite = async nom => { const e = await page.$(`[role="slider"][aria-label="${nom}, luminosité"]`); await e.scrollIntoView(); await pause(150); const b = await e.boundingBox(), h = await page.evaluate(() => window.scrollY); return { x: b.x, y: b.y - 0 * h, l: b.width, h: b.height }; };
  let b = await boite('Chambre 1'); const avant = await page.evaluate(() => window.scrollY); await glisser(b.x + b.l / 2, b.y + b.h / 2, 0, -160); await pause(500);
  assert.ok((await page.evaluate(() => window.scrollY)) > avant + 40, 'la page défile'); assert.deepEqual(envoyees(), [], 'la lampe ne change pas');
  b = await boite('Chambre 1'); await glisser(b.x + b.l * 0.8, b.y + b.h / 2, -b.l * 0.4, 0); await pause(700); await amont.arrive(1); assert.deepEqual(envoyees(), ['2 brightness']); const v = JSON.parse(amont.recu()[0].corps).value; assert.ok(Math.abs(v - 40) <= 2, `réglée à ${v} %`); oublier();
  await page.close();

  // Étage : seulement s'il a deux lampes allumées ; une lampe allumée au mur arrive seule.
  const large = await ouvrir('/lumieres'); await texte(large, 'Trois lampes allumées'); amont.changer({ point: 'matter:7/on', valeur: true }); await texte(large, 'Quatre lampes allumées', 1500);
  const etages = await large.$$eval('section', l => l.map(s => [s.getAttribute('aria-label'), s.querySelectorAll('.tuile.marche').length, !!s.querySelector('.titre button')])); assert.ok(etages.every(([, n, bouton]) => bouton === n >= 2) && etages.some(([, , bouton]) => bouton), JSON.stringify(etages));
  const [nom, n] = etages.find(([, , bouton]) => bouton); await large.click(`section[aria-label="${nom}"] .titre button`); await texte(large, `${n} lampes éteintes\\.`); assert.equal(envoyees().length, n);

  // Liaison coupée : tout est grisé, rien ne part.
  oublier(); await service.arreter(); await texte(large, 'Liaison coupée depuis', 9000); assert.ok(await large.$$eval('.tuile [role="switch"]', l => l.length > 0 && l.every(x => x.disabled))); assert.deepEqual(envoyees(), []);
};
