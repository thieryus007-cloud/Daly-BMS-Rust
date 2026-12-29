// Écran mural, la nuit : pénombre à l'heure dite, toucher, alarme critique, liaison coupée puis rétablie, deux heures accélérées sans fuite.
export const jeu = 'calme', duree = 80000;
const accelerer = (x, avance) => { const D = Date.now.bind(Date), d0 = D(), t = setTimeout, i = setInterval; window.avance = avance; Date.now = () => d0 + (D() - d0) * x + window.avance; window.setTimeout = (f, ms, ...a) => t(f, (ms ?? 0) / x, ...a); window.setInterval = (f, ms, ...a) => i(f, Math.max(4, ms / x), ...a); };
/** Luminance moyenne de l'image, de 0 à 1. */
const luminance = async p => { const b = await p.screenshot({ encoding: 'base64' }); return p.evaluate(async d => { const i = new Image(); i.src = `data:image/png;base64,${d}`; await i.decode(); const c = document.createElement('canvas'); c.width = 320; c.height = 200; const g = c.getContext('2d'); g.drawImage(i, 0, 0, 320, 200); const l = g.getImageData(0, 0, 320, 200).data, f = v => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; let s = 0; for (let k = 0; k < l.length; k += 4) s += 0.2126 * f(l[k]) + 0.7152 * f(l[k + 1]) + 0.0722 * f(l[k + 2]); return s / (l.length / 4); }, b); };
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  const page = async (nom, x, avance = 0) => { const p = await ouvrir('/composants', { largeur: 1280, hauteur: 800, isole: true }); await p.evaluateOnNewDocument(accelerer, x, avance); await p.goto(`${service.base}/kiosque/${nom}`); await p.waitForSelector('.kiosque .heure'); return p; }, sombre = p => p.$('.penombre').then(Boolean);
  const nuit = async () => {
    // Il est 14:00 dans le jeu : la pénombre est réglée à 14:01 pour la voir venir.
    await fetch(`${service.base}/api/v1/maison/preferences/kiosque`, { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ version: 0, valeur: { salon: { penombre: { de: '14:01', a: '06:30' } } } }) });
    const p = await page('salon', 10); await p.waitForSelector('.kiosque .case'); assert.equal(await sombre(p), false); const clair = await luminance(p); await p.waitForSelector('.penombre', { timeout: 12000 }); assert.match(await p.$eval('.heure', e => e.textContent), /^14:0[12]$/);
    const l = await luminance(p); dire(`luminance ${(l * 100).toFixed(2)} % la nuit, ${(clair * 100).toFixed(1)} % le jour`); assert.ok(l < 0.03); assert.match(await p.$eval('.sous', e => e.textContent), /dehors · batterie/); assert.equal(await p.$('.pied'), null);
    await p.mouse.click(300, 640); await p.waitForSelector('.kiosque .case'); assert.ok(p.url().endsWith('/kiosque/salon'), 'le toucher réveille sans ouvrir une case'); const t = Date.now(); await p.waitForSelector('.penombre', { timeout: 9000 }); assert.ok((Date.now() - t) * 10 > 24000, 'trente secondes');
    // Une alarme critique se voit même la nuit.
    amont.lever({ regle: 'batterie_basse', description: 'Batterie très basse', severite: 'critical', valeur: 18.4 }); await p.waitForSelector('.penombre .alerte', { timeout: 9000 }); assert.equal(await p.$eval('.penombre .alerte', e => getComputedStyle(e).opacity), '0.6'); assert.ok(await luminance(p) < 0.03); await p.close();
  };
  const longue = async () => {
    // Deux heures en une trentaine de secondes : mémoire et page stables, contenu décalé sans déborder.
    const p = await page('entree', 240), c = await p.createCDPSession(); await p.waitForSelector('.kiosque .case'); await pause(2500);
    const etat = async () => { await c.send('HeapProfiler.collectGarbage'); const { metrics: m } = await c.send('Performance.getMetrics'), n = k => m.find(x => x.name === k).value; return { mo: n('JSHeapUsedSize') / 1e6, noeuds: n('Nodes'), ecoutes: n('JSEventListeners') }; }; await c.send('Performance.enable');
    const debut = await etat(), h0 = await p.evaluate(() => Date.now()), places = new Set(); let max = 0;
    while (await p.evaluate(h => Date.now() - h, h0) < 7200000) { const [x, y] = await p.$eval('.bouge', e => { const m = /translate\(([-\d.]+)px, ([-\d.]+)px\)/.exec(e.style.transform); return [+m[1], +m[2]]; }); places.add(`${x} ${y}`); max = Math.max(max, Math.hypot(x, y)); assert.equal(await p.evaluate(() => document.documentElement.scrollWidth > innerWidth || document.documentElement.scrollHeight > innerHeight), false); await pause(700); }
    const fin = await etat(); dire(`2 h : ${debut.mo.toFixed(1)} → ${fin.mo.toFixed(1)} Mo, ${debut.noeuds} → ${fin.noeuds} nœuds, ${places.size} positions`); assert.ok(places.size >= 10 && max <= 6); assert.ok(fin.mo - debut.mo < 3 && fin.noeuds < debut.noeuds * 1.3 && fin.ecoutes < debut.ecoutes * 1.3, 'mémoire stable'); await p.close();
  };
  await Promise.all([nuit(), longue()]);
  // Dix minutes sans service (accélérées), puis retour : l'écran se rétablit seul.
  const p = await page('chambre', 40); await texte(p, 'Réveil demain'); await service.arreter(); await texte(p, 'Liaison coupée depuis 1\\d:\\d\\d', 6000); await p.waitForSelector('.kiosque.vieux', { timeout: 9000 }); const t = Date.now(); while ((Date.now() - t) * 40 < 600000) await pause(500);
  await service.demarrer(); await p.waitForFunction(() => !document.querySelector('.vieux') && !document.body.innerText.includes('Liaison coupée'), { timeout: 9000 }); assert.ok(await p.$('.kiosque .case'));
};
