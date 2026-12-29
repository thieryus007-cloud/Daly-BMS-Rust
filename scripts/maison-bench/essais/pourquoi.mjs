// « Pourquoi ? » : un climatiseur qui chauffe, en manuel, en attente ; l'eau ; les quatre origines d'une lampe ; un moment passé.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, dire, assert }) => {
  amont.obeir();
  const demander = async (objet, instant) => { const r = await fetch(`${service.base}/api/v1/maison/pourquoi?objet=${encodeURIComponent(objet)}${instant ? `&instant=${instant}` : ''}`), d = await r.json(); return r.ok ? { ...d, question: d.question.replace(/[\u00a0\u202f]/g, ' '), dits: d.etapes.map(e => e.texte.replace(/[\u00a0\u202f]/g, ' ')) } : r.status; };
  const debut = Date.now(), un = await demander('toshiba:Shorai-32'); dire(`une réponse en ${Date.now() - debut} ms`);
  assert.equal(un.question, 'Pourquoi chauffe-t-elle ?'); assert.deepEqual(un.dits.slice(0, 1), ['La pièce était à 15,0 °C.']); assert.ok(un.dits.includes('L’automatisme a décidé : créneau de 00:00, relance sous 16 °C, jusqu’à 18 °C.')); assert.ok(un.etapes.every((e, i, l) => !i || e.ts >= l[i - 1].ts), 'dans l’ordre du temps');
  assert.ok((await demander('toshiba:Shorai-33')).dits.includes('Réglage manuel en cours, jusqu’au créneau de 00:00.')); assert.ok((await demander('toshiba:Shorai-31')).dits.includes('Mise en attente : le budget était atteint.'));
  const eau = await demander('lg:chauffe-eau'); assert.equal(eau.question, 'Pourquoi l’eau ne chauffe-t-elle pas ?'); assert.equal(eau.dits[0], 'Attend que la batterie atteigne 95 %.');
  const micro = await demander('deye:relais'); assert.equal(micro.question, 'Pourquoi sont-ils en marche ?'); assert.match(micro.dits[0], /^En marche : fréquence normale/);
  // Un moment d'avant les traces : rien ne se devine.
  const trois = new Date(amont.jeu.ts).setHours(3, 0, 0, 0), avant = await demander('toshiba:Shorai-33', trois); assert.equal(avant.question, 'Pourquoi était-elle arrêtée à 03:00 ?'); assert.equal(avant.dits[0], 'L’automatisme a décidé : arrêt prévu par le créneau de 00:00.');
  const vieux = trois - 4 * 86400000, rien = await demander('toshiba:Shorai-33', vieux); assert.equal(rien.question, 'Pourquoi était-elle arrêtée à 03:00 le 23/12 ?'); assert.deepEqual([rien.etapes.length, rien.note], [0, 'La maison n’a pas gardé de trace pour ce moment.']);
  assert.deepEqual([await demander('matter:999'), await demander('matter:15'), await demander('bms:1')], [404, 422, 422]);

  // Quatre origines : un bouton, une présence, un écran, la main.
  const net = async o => (await demander(o)).dits;
  assert.deepEqual((await net('matter:2')).slice(0, 2), ['Bouton ch. 1 : un appui.', 'L’automatisme « Bouton double de la chambre » l’a demandé.']); assert.match((await net('matter:18'))[0], /^(Quelqu’un est entré|Plus personne) : Bain 3\.$/);
  const main = await demander('matter:6'); assert.match(main.note, /à la main ou par un appareil Matter/); assert.equal(main.etapes.length, 1);
  const page = await ouvrir('/lumieres?appareil=matter:26'); await texte(page, 'Pourquoi est-elle allumée \\?'); await page.click('.feuille [role="switch"]');
  await texte(page, 'Pourquoi est-elle éteinte \\?'); await texte(page, 'Éteinte depuis l’écran Lumières\\.'); await texte(page, 'La lampe a répondu en \\d,\\d s\\.');

  // À l'écran : la chaîne, un autre moment, le lien vers la trace.
  await page.goto(`${service.base}/confort?appareil=toshiba:Shorai-32`); await texte(page, 'Pourquoi chauffe-t-elle \\?'); await texte(page, 'pour 900 W permis'); assert.equal(await page.$$eval('.pourquoi li', l => l.length), un.etapes.length); assert.match(await page.$eval('.pourquoi .pied a', a => a.href), /:809\d|:8080/);
  await page.locator('::-p-text(À un autre moment)').click(); await page.$eval('.pourquoi input', (e, t) => { const d = new Date(t), x = n => String(n).padStart(2, '0'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, `${d.getFullYear()}-${x(d.getMonth() + 1)}-${x(d.getDate())}T03:00`); e.dispatchEvent(new Event('input', { bubbles: true })); }, vieux);
  await texte(page, 'à 03:00 le 23/12 \\?'); await texte(page, 'n’a pas gardé de trace'); await page.locator('.pourquoi ::-p-text(Maintenant)').click(); await texte(page, 'Pourquoi chauffe-t-elle \\?');
};
