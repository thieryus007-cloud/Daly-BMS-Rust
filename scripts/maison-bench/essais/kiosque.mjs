// Écrans muraux : cinq tailles sans débordement, cases et feuilles, retour après une minute, écran de consultation, réglages.
export const commandes = true;
/** Fait passer le temps `x` fois plus vite dans la page. */
const accelerer = x => { const D = Date.now.bind(Date), d0 = D(), t = setTimeout, i = setInterval; Date.now = () => d0 + (D() - d0) * x; window.setTimeout = (f, ms, ...a) => t(f, (ms ?? 0) / x, ...a); window.setInterval = (f, ms, ...a) => i(f, Math.max(4, ms / x), ...a); };
export default async ({ amont, service, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir(); const tailles = [[800, 480], [1280, 800], [1920, 1080], [2560, 1600], [800, 1280]], mesures = [];
  const depasse = p => p.evaluate(() => [...document.querySelectorAll('.kiosque .bouge > *, .kiosque .case, .kiosque .v, .kiosque .n, .ajuste > div')].filter(e => { const b = e.getBoundingClientRect(); return b.right > innerWidth || b.bottom > innerHeight || b.left < 0 || b.top < 0 || (e.matches('.v, .n') && e.scrollWidth > e.clientWidth + 1); }).map(e => `${e.className} ${e.textContent.slice(0, 30)}`));
  const vue = async (nom, [largeur, hauteur]) => {
    const p = await ouvrir(`/kiosque/${nom}`, { largeur, hauteur, isole: true }); await p.waitForSelector('.kiosque .case'); if (nom === 'salon') await p.waitForSelector('.journee svg path');
    await p.waitForFunction(() => { const h = document.querySelector('.centre').getBoundingClientRect(); return h.height > 60; }); await pause(250);
    assert.deepEqual(await depasse(p), [], `${nom} ${largeur} × ${hauteur}`); assert.ok(await p.evaluate(() => document.documentElement.scrollHeight <= innerHeight && document.documentElement.dataset.theme === 'sombre' && !document.querySelector('nav')));
    const px = await p.$eval('.heure', e => parseFloat(getComputedStyle(e).fontSize)); if (largeur >= 1280) assert.ok(px >= 60, `heure ${px}`); mesures.push(Math.round(px)); await p.close();
  };
  for (const t of tailles) await Promise.all(['salon', 'entree', 'chambre'].map(n => vue(n, t))); dire(`heure : ${Math.min(...mesures)} à ${Math.max(...mesures)} px`);

  // Une case ouvre une feuille ou un écran ; une minute sans geste, et l'écran mural revient.
  const page = await ouvrir('/', { largeur: 1280, hauteur: 800 }); await page.evaluateOnNewDocument(accelerer, 20); await page.goto(`${service.base}/kiosque/chambre`); await texte(page, 'Réveil demain 07:00');
  // L'heure de la page court vingt fois plus vite : le compte part d'avant le geste.
  let t = Date.now(); await page.click('.case a'); await page.waitForSelector('.feuille'); assert.match(page.url(), /kiosque\/chambre\?appareil=matter%3A2|kiosque\/chambre\?appareil=matter:2/); await page.waitForFunction(() => !document.querySelector('.feuille'), { timeout: 9000 }); dire(`feuille refermée après ${Math.round((Date.now() - t) * 20 / 1000)} s sans geste`); assert.ok((Date.now() - t) * 20 > 50000);
  t = Date.now(); await page.click('.case:nth-child(3) a'); await page.waitForFunction(() => location.pathname === '/confort'); await page.waitForFunction(() => location.pathname === '/kiosque/chambre', { timeout: 9000 }); assert.ok((Date.now() - t) * 20 > 50000);
  // La lampe s'éteint sur la case ; depuis l'entrée, « Tout éteindre ».
  await page.click('.case .inter'); await page.waitForFunction(() => document.querySelector('.case .v').textContent === 'Éteinte'); assert.deepEqual(amont.recu().map(r => JSON.parse(r.corps).action), ['off']); amont.recu().length = 0;
  await page.goto(`${service.base}/kiosque/entree`); await texte(page, '2 allumées'); await page.click('.case .btn'); await texte(page, '2 lampes éteintes'); await texte(page, 'Éteintes'); amont.recu().length = 0;

  // Réglages : une case, les heures, sans commandes ; l'écran suit.
  await page.goto(`${service.base}/kiosque`); await page.waitForSelector('.champs-k select'); await page.evaluate(() => { const s = document.querySelectorAll('.g-4')[1].querySelectorAll('select')[0]; Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(s, 'musique'); s.dispatchEvent(new Event('change', { bubbles: true })); });
  await page.waitForFunction(() => document.querySelectorAll('.g-4')[1].querySelectorAll('select')[0].value === 'musique'); await page.click('[aria-label="Commandes, Entrée"]'); await page.waitForFunction(() => document.querySelector('[aria-label="Commandes, Entrée"]').getAttribute('aria-checked') === 'false');
  await page.goto(`${service.base}/kiosque/entree`); await texte(page, 'Musique'); assert.ok(await page.$('.kiosque.consultation')); assert.deepEqual(await page.$$eval('.pied a, .pied button', l => l.length), 0, 'rien à toucher'); assert.deepEqual(amont.recu(), []);
  const garde = (await (await fetch(`${service.base}/api/v1/maison/preferences`)).json()).kiosque.valeur; assert.deepEqual([garde.entree.pied, garde.entree.commandes], [['musique', 'passage', 'lumieres', 'garage'], false]);
};
