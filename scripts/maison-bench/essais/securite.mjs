// Sécurité : passages comparés à un calcul fait ici, présence en cours, garage sans commande, journal, 7 jours.
export default async ({ amont, service, ouvrir, texte, dire, assert }) => {
  const page = await ouvrir('/securite'), lisible = t => t.replace(/[\u00a0\u202f]/g, ' '), minuit = new Date(amont.jeu.ts).setHours(0, 0, 0, 0);
  await texte(page, 'Rien à signaler'); await page.waitForSelector('.bande .nb-b');

  // Calcul de référence, d'après les changements bruts : une absence de moins de 2 min ne sépare pas deux passages.
  const attendus = {};
  for (const no of [4, 9, 10, 11, 12, 13, 14, 15, 16, 17]) {
    const { valeurs } = await (await fetch(`${amont.base}/api/historique?objet=matter:${no}&cle=occupied`)).json(); assert.ok(valeurs.length);
    let n = 0, vu = false, fin = -Infinity; for (const { ts, valeur } of valeurs) { if (valeur && !vu) { if (ts >= minuit && ts - fin >= 120000) n++; vu = true; } else if (!valeur && vu) { vu = false; fin = ts; } }
    attendus[no] = n;
  }
  const sujet = async s => (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=${s}`)).json())[s], registre = await sujet('registre'), nom = no => { const o = registre.objets.find(x => x.id === `matter:${no}`); return registre.zones.find(z => z.id === o.lieu)?.court ?? o.court; };
  const lus = await page.$$eval('.bande.bout', l => l.filter(e => e.querySelector('.nb-b')).map(e => [e.firstChild.textContent, parseInt(e.querySelector('.nb-b').textContent) || 0]));
  assert.equal(lus.length, 10); assert.deepEqual(Object.fromEntries(lus), Object.fromEntries(Object.entries(attendus).map(([no, n]) => [nom(no), n]))); dire(`passages : ${lus.map(x => x.join(' ')).join(', ')}`);

  // Présence en cours : la bande touche « maintenant ».
  amont.changer({ point: 'matter:15/occupied', valeur: true }); await texte(page, 'Quelqu’un en cuisine 3'); await page.waitForSelector('.bandeau-jour i.en-cours');
  amont.changer({ point: 'matter:15/occupied', valeur: false }); await texte(page, 'Dernier passage à \\d\\d:\\d\\d, cuisine 3');

  // Garage : injoignable, sans commande ; jamais « ouverte » ni « fermée » d'une porte.
  await texte(page, 'Boîtier injoignable depuis le 15/07'); const acces = await sujet('acces'); assert.equal(acces.commande, false); assert.deepEqual([acces.porte.etat, acces.gache.etat], ['injoignable', 'injoignable']);
  const tout = lisible(await page.evaluate(() => document.body.innerText)); assert.doesNotMatch(tout.replace('si une porte est ouverte', ''), /ouverte|fermée/i); assert.equal(await page.$$eval('main button', l => l.filter(b => /ouvrir|fermer|garage|gâche/i.test(b.textContent + b.ariaLabel)).length), 0);
  await texte(page, 'Dernier démarrage'); assert.equal(await page.$$eval('.froid svg[role="img"]', l => l.length), 2);

  // Sept jours d'un capteur, puis le journal d'une autre journée.
  await page.locator('::-p-xpath(//button[text()="7 jours"])').click(); await page.waitForFunction(() => document.querySelectorAll('.bande.bout .nb-b').length === 7, { timeout: 5000 }); assert.equal(await page.$eval('main select', e => e.selectedOptions[0].textContent), 'Escalier 1');
  await page.locator('::-p-text(Voir tout)').click(); await texte(page, 'Journal de la maison'); await texte(page, 'Réglage changé : Shorai-33'); await texte(page, 'programme \\(node\\)'); await texte(page, 'Alarme vue : Chauffe-eau sous 30 °C');
  await page.locator('::-p-xpath(//button[text()="Alarmes"])').click(); await page.waitForFunction(() => !/Quelqu’un/.test(document.querySelector('.journal').innerText)); assert.equal(await page.$$eval('.journal .rang', l => l.length), 3);
  await page.locator('::-p-xpath(//button[text()="Tout"])').click(); await page.locator('[aria-label="Jour précédent"]').click(); await texte(page, 'Samedi 26 décembre'); await texte(page, 'Quelqu’un'); assert.match(page.url(), /jour=2026-12-26$/);
  for (const n of [5, 20]) { const r = await page.goto(`${service.base}/securite/journal?jour=2026-12-${String(n).padStart(2, '0')}`); assert.ok(r.ok()); await texte(page, 'Journal de la maison'); await texte(page, n === 5 ? 'Les passages sont gardés 14 jours' : 'Rien ce jour-là'); }
  assert.doesNotMatch(await page.evaluate(() => document.body.innerText), /\d+\.\d+\.\d+\.\d+/, 'aucune adresse à l’écran');
};
