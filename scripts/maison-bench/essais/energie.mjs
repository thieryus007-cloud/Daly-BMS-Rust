// Énergie : flux dans ses quatre états, plan, jour passé, historique et CSV, cellules, synoptique (ecrans/02-energie.md § 9).
const propre = t => t.replace(/[\u00a0\u202f]/g, ' ');
export default async ({ amont, service, ouvrir, texte, assert, dire, pause }) => {
  const poser = (point, valeur, plus = {}) => amont.changer({ point, valeur, ...plus }), synthese = async () => (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=synthese`)).json()).synthese.energie;
  const etat = (soleil, maison, batterie, bridees = 0) => { poser('energie:bilan/solaire_w', soleil); poser('energie:bilan/maison_w', maison); poser('victron:smartshunt/power_w', batterie); poser('victron:mppt/bridees', bridees); };
  const grains = p => p.$$eval('.flux .grain', l => l.length / 3), charges = p => p.evaluate(() => performance.getEntriesByType('resource').map(r => r.name).filter(n => /echarts-/.test(n)).length);

  // Accueil : ECharts reste au serveur, et les chiffres mènent à l'énergie.
  const page = await ouvrir('/'); await texte(page, 'Soleil'); await pause(300);
  assert.equal(await charges(page), 0, 'ECharts chargé par l’Accueil');
  await page.locator('a.chiffre[href="/energie/batteries"]').click(); await texte(page, 'Partage du courant'); assert.deepEqual(await page.$$eval('.tensions', l => l.map(o => [o.children.length, o.querySelectorAll('.c-max').length, o.querySelectorAll('.c-min').length])), [[16, 1, 1], [16, 1, 1], [16, 1, 1]], 'seize tensions par pack, la plus haute et la plus basse marquées'); await texte(page, 'Charge et décharge'); await texte(page, 'Permises');
  if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/batteries.png`, fullPage: true });
  await page.close();

  // Le flux : plein soleil, nuit, bridé, mesure absente.
  const p = await ouvrir('/energie'); await texte(p, 'Le soleil couvre toute la maison et remplit la batterie');
  assert.equal(await charges(p), 0, 'ECharts chargé sans graphique');
  assert.equal(await p.$$eval('.flux a', l => l.length), 5);
  const e = await synthese(); assert.ok(Math.abs(e.usages.reduce((s, u) => s + u.w, 0) - e.maison_w) <= 1, `usages ${JSON.stringify(e.usages)} contre maison ${e.maison_w}`);
  etat(0, 706, -706); await texte(p, 'La maison vit sur la batterie : 710 W'); await p.waitForFunction(() => /Le soleil donne 0.W/.test(document.querySelector('.flux').getAttribute('aria-label')));
  // Un seul lien de source actif, de la batterie vers la maison, plus les usages qui consomment.
  const nuit = await synthese(); assert.equal(await grains(p), 1 + nuit.usages.filter(u => u.w >= 15).length);
  etat(3000, 900, 50, 2); await texte(p, 'une partie du soleil reste sans emploi');
  poser('energie:bilan/maison_w', null, { qualite: 'absente' }); await texte(p, 'Une mesure manque'); await p.waitForFunction(() => document.querySelectorAll('.flux .grain').length === 0 || !/kW|\d W/.test(document.querySelector('.flux').getAttribute('aria-label')));
  assert.match(await p.$eval('.flux', x => x.textContent), /—\s*Maison/);
  poser('energie:bilan/maison_w', 900, { qualite: 'mesuree' }); await texte(p, 'une partie du soleil reste sans emploi');

  // Feuille du plan : adresse, Échap, focus rendu.
  await p.evaluate(() => [...document.querySelectorAll('a.lien')].find(a => /Plan complet/.test(a.textContent)).focus()); await p.keyboard.press('Enter');
  await texte(p, 'Calculé à \\d\\d:\\d\\d'); assert.match(p.url(), /feuille=plan/); assert.ok(await p.$$eval('.feuille tbody tr', l => l.length) >= 47);
  await p.keyboard.press('Escape'); await p.waitForFunction(() => !document.querySelector('.feuille') && !location.search); await p.close();

  // Les autres onglets, ensemble, chacun dans son navigateur.
  const jour = async () => {
    const q = await ouvrir('/energie/jour', { isole: true }), t = Date.now(); await q.waitForSelector('.ruban svg'); dire(`ruban du jour : ${Date.now() - t} ms après la page`);
    await texte(q, 'La comparaison sera prête après minuit'); await q.locator('a[aria-label="Jour précédent"]').click();
    await texte(q, 'Samedi 26 décembre'); await texte(q, 'Batterie pleine'); await texte(q, 'Eau chaude, 1 h 45'); await texte(q, '15,9 kWh produits, 19,4 annoncés'); assert.match(q.url(), /jour=2026-12-26/);
    await q.goto(`${service.base}/energie/jour?jour=2026-12-01`); await texte(q, 'Au-delà, l’historique garde les totaux'); await q.close();
  };
  const historique = async () => {
    const q = await ouvrir('/energie/historique', { isole: true }); await texte(q, '21 – 27 décembre'); await q.waitForSelector('[data-etat=pret]'); await texte(q, 'Équivalent sur le réseau'); await texte(q, 'Pas encore de période à comparer');
    assert.equal(await q.$eval('button[aria-label="Semaine suivante"]', b => b.disabled), true);
    const r = await fetch(service.base + await q.$eval('a[download]', a => a.getAttribute('href'))), brut = new Uint8Array(await r.arrayBuffer()), l = new TextDecoder().decode(brut).replace('\ufeff', '').trim().split('\r\n').map(x => x.split(';'));
    assert.deepEqual([...brut.slice(0, 3)], [0xef, 0xbb, 0xbf], 'BOM'); assert.ok(l.length >= 7 && l.every(x => x.length === l[0].length), 'colonnes du CSV'); assert.match(l[1].join(';'), /;\d+,\d+;/); assert.match(r.headers.get('content-disposition'), /energie-2026-12\.csv/);
    await q.locator('[role=tab] ::-p-text(Tableau), [role=tab]::-p-text(Tableau)').click(); await q.waitForSelector('tfoot');
    const total = await q.$$eval('tbody tr', t => t.reduce((s, x) => s + (parseFloat(x.children[1].textContent.replace(',', '.')) || 0), 0)), ecrit = parseFloat((await q.$eval('tfoot td', x => x.textContent)).replace(',', '.'));
    assert.ok(Math.abs(total - ecrit) < 0.4, `total ${ecrit}, somme ${total}`);
    // Un appui sur une barre ouvre ce jour.
    await q.locator('[role=tab] ::-p-text(Graphique), [role=tab]::-p-text(Graphique)').click(); await q.waitForSelector('.g-8 [data-etat=pret]'); await pause(150);
    const b = await (await q.$('.g-8 .graphique')).boundingBox(); await q.mouse.click(b.x + b.width * 0.5, b.y + b.height * 0.7); await texte(q, 'Jeudi 24 décembre'); await q.close();
  };
  // Le mois a son meilleur jour ; l'année additionne les mois, et dit ce qui lui manque (lot 12).
  const annee = async () => {
    const lire = async c => (await (await fetch(`${service.base}/api/v1/maison/energie/${c}`)).json()), jours = await lire('jours?debut=2026-12-01&fin=2026-12-31'), an = await lire('mois?debut=2026-01&fin=2026-12');
    for (const cle of ['pv_kwh', 'maison_kwh', 'eau_kwh', 'perdu_kwh']) { const [x, y] = [jours.jours, an.mois].map(l => l.reduce((s, j) => s + (j.valeurs[cle] ?? 0), 0)); assert.ok(Math.abs(x - y) < 0.1, `${cle} : ${x} par jours, ${y} par mois`); }
    const n = an.mois[0].jours, q = await ouvrir('/energie/historique?periode=mois', { isole: true }); await texte(q, 'Le meilleur jour'); await texte(q, 'Le jour le plus gourmand'); await texte(q, `${n} jours sur 31`);
    await q.locator('nav[aria-label="Durée"] a[href*="annee"]').click(); await texte(q, 'L’année'); await texte(q, `${n} jours sur 365`); await texte(q, 'Pas encore de période à comparer'); await texte(q, 'L’historique commence le');
    assert.equal(await q.$eval('button[aria-label="Année suivante"]', b => b.disabled), true); assert.match(await (await fetch(service.base + await q.$eval('a[download]', a => a.getAttribute('href')))).text(), new RegExp(`2026-12;${n};31;`));
    await q.locator('[role=tab] ::-p-text(Tableau), [role=tab]::-p-text(Tableau)').click(); await q.waitForSelector('tfoot'); assert.equal(await q.$$eval('tbody tr', l => l.length), 12); await texte(q, `${n} sur 31`);
    // Un appui sur décembre ouvre ce mois.
    await q.locator('[role=tab] ::-p-text(Graphique), [role=tab]::-p-text(Graphique)').click(); await q.waitForSelector('.g-8 [data-etat=pret]'); await pause(150);
    const b = await (await q.$('.g-8 .graphique')).boundingBox(); await q.mouse.click(b.x + b.width * 0.97, b.y + b.height * 0.7); await texte(q, 'Décembre 2026'); assert.match(q.url(), /periode=mois&debut=2026-12-01/); await q.close();
  };
  const batteries = async () => {
    const q = await ouvrir('/energie/batteries', { isole: true }); await texte(q, '358 Ah sur 360'); await texte(q, 'Le BMS charge plus doucement');
    const c = await q.$$eval('.cellules', l => l.map(x => [...x.children].map(i => i.title))); assert.equal(c.length, 3);
    const doc = (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=batteries`)).json()).batteries;
    c.forEach((t, k) => assert.deepEqual(t.map(propre), doc.packs[k].cellules_v.map((v, i) => `C${i + 1} ${v.toFixed(3).replace('.', ',')} V`)));
    assert.ok(!/bloquée/.test(await q.$eval('main', x => x.textContent))); amont.changer({ cle: 'bms2', chemin: '/Io/AllowToCharge', valeur: 0 }); await texte(q, 'Charge bloquée par le BMS', 9000); await q.close();
  };
  const solaire = async () => {
    const q = await ouvrir('/energie/solaire', { isole: true }); await texte(q, 'Deux chargeurs se retiennent'); await texte(q, 'Est-sud-est'); await q.locator('a[href="/energie/solaire?champ=273"]').click(); await texte(q, 'Détails techniques'); await q.waitForSelector('.feuille [data-etat=pret]'); await q.close();
  };
  const usages = async () => {
    const q = await ouvrir('/energie/usages', { isole: true }); await texte(q, 'Non mesuré'); await texte(q, 'source : MultiPlus \\(AC-1\\)'); await texte(q, 'en permanence hier'); await texte(q, 'Cuisine 3');
    amont.changer({ cle: 'rs', chemin: '/inverter_rs/alarms/Overload', valeur: 2 }); await texte(q, 'Défaut : Surcharge', 9000); await q.close();
  };
  const synoptique = async () => {
    const [g, t] = await Promise.all([ouvrir('/energie/synoptique', { isole: true }), ouvrir('/energie/synoptique', { largeur: 820, isole: true })]);
    await g.waitForSelector('iframe.synoptique'); assert.match(await g.$eval('iframe', i => i.src), /^http:\/\/127\.0\.0\.1:8080\/dashboard\/visualization$/); assert.ok((await (await g.$('iframe')).boundingBox()).height > 480);
    await texte(t, 'Le synoptique demande un grand écran'); assert.equal(await t.$('iframe'), null); await Promise.all([g.close(), t.close()]);
  };
  const etSi = async () => {
    const q = await ouvrir('/energie/et-si', { isole: true }); await texte(q, '20 jours de l’année manquent d’énergie'); await texte(q, 'plus aucun'); await q.waitForSelector('[data-etat=pret]');
    await q.locator('[role=tab] ::-p-text(Aucun), [role=tab]::-p-text(Aucun)').click(); await texte(q, 'Changez un réglage pour comparer'); await q.close();
  };
  await Promise.all([jour(), historique(), annee(), batteries(), solaire(), usages(), synoptique(), etSi()]);
};
