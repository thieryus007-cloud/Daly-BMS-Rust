// Écran Système : tout va bien, un service relayé se tait, un relais tombe ; aucune action possible.
export default async ({ amont, ouvrir, texte, dire, assert }) => {
  const page = await ouvrir('/systeme'); await texte(page, 'Tout fonctionne\\.'); await texte(page, 'otbr-1 · RDC'); await texte(page, '25 appareils sur 30'); await texte(page, 'En marche depuis 5 j');
  const lignes = () => page.$$eval('.vie', l => l.map(e => e.innerText.replace(/\s+/g, ' ').trim()));
  const l = await lignes(); assert.equal(l.length, 26); assert.ok(l.every(t => /vu il y a/.test(t)), l.join('\n')); assert.ok(l.some(t => /^Relais 1 Signal bon/.test(t)) && l.some(t => /^Relais 4 Signal faible/.test(t)));
  // Des liens et le thème, rien d'autre : ni interrupteur, ni curseur, ni bouton d'action.
  assert.deepEqual(await page.$$eval('main button, main [role="switch"], main [role="slider"], main input', b => b.map(e => e.className).filter(c => !/theme|chercher/.test(c))), []);
  assert.ok(!/([0-9a-f]{2}:){5}[0-9a-f]{2}|\d+\.\d+\.\d+\.\d+/i.test(await page.$eval('main', e => e.innerText)), 'aucune adresse');

  // Un service relayé par home-rules s'arrête, puis un relais Bluetooth ; un service entier : systeme-coupure.mjs.
  const t = Date.now(), LECTEUR = '/musique/api/v1/musique/lecteur'; amont.panne({ chemin: LECTEUR, genre: '500' }); await texte(page, '« Musique » ne répond plus\\.', 30000); dire(`service relayé : vu en ${((Date.now() - t) / 1000).toFixed(1)} s`);
  amont.panne({ chemin: LECTEUR }); await texte(page, 'Tout fonctionne\\.', 15000);
  amont.jeu.docs.ble.relays[1].status = 'offline'; await texte(page, 'Un relais Bluetooth ne répond plus\\.', 15000); assert.ok((await lignes()).some(x => /^Relais 2 Muet depuis /.test(x)));
};
