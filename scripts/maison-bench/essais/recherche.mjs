// Recherche : ouverture au clavier, premiers résultats, commande sur place, action, derniers choix, téléphone, aucune requête.
export const commandes = true;
export default async ({ amont, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir(); const envoyees = () => amont.recu().map(r => `${r.chemin.match(/\d+(?=\/command)/)} ${JSON.parse(r.corps).action}`).sort();
  const page = await ouvrir('/'); await texte(page, 'Le ruban du jour'); const ctrlK = async () => { await page.keyboard.down('Control'); await page.keyboard.press('k'); await page.keyboard.up('Control'); };
  await ctrlK(); await page.waitForSelector('.chercher-f input'); await ctrlK(); await page.waitForFunction(() => !document.querySelector('.chercher-f'));
  await page.keyboard.press('/'); await page.waitForSelector('.chercher-f input'); await page.waitForFunction(() => document.querySelectorAll('#trouves li').length > 5);
  const demandes = []; page.on('request', r => demandes.push(r.url()));
  const chercher = async t => { await page.$eval('.chercher-f input', e => e.select()); await page.type('.chercher-f input', t); await pause(60); return page.$$eval('#trouves li', l => l.map(x => [x.querySelector('.fort').textContent, x.textContent.slice(x.querySelector('.fort').textContent.length)])); };
  for (const [q, nom, sous] of [['lampe chambre 1', 'Chambre 1', /^Lampe/], ['sdb', /^Bain/, /^Étage/], ['clim cuisine', 'Shorai-33', /^Climatiseur/], ['tout éteindre', 'Tout éteindre', /3 lampes allumées/], ['batteries', 'Batteries', /^Écran/], ['grafana', 'Grafana', /Page existante/]]) {
    const [[n, s]] = await chercher(q); assert.match(n, nom instanceof RegExp ? nom : new RegExp(`^${nom}$`), q); assert.match(s, sous, q);
  }
  // Temps de réponse : de la frappe au rendu, sur toute la maison.
  await chercher('chambre '); const ms = await page.evaluate(async () => { const e = document.querySelector('.chercher-f input'), l = []; for (const t of ['c', 'ch', 'chambre', 'lampe', 'lampe ch', 'sdb', 'clim', 'eau']) { const d = performance.now(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, t); e.dispatchEvent(new Event('input', { bubbles: true })); l.push(performance.now() - d); await new Promise(r => setTimeout(r, 30)); } return l.sort((a, b) => a - b); });
  dire(`une lettre en ${ms[4].toFixed(1)} ms, au pire ${ms.at(-1).toFixed(1)} ms`); assert.ok(ms[4] < 16, `trop lent : ${ms.map(x => x.toFixed(0))}`);
  // La lampe se commande sans quitter la recherche.
  await chercher('lampe chambre 1'); await page.click('#trouves li [role="switch"]'); await page.waitForFunction(() => document.querySelector('#trouves li [role="switch"]').getAttribute('aria-checked') === 'false'); await pause(400); await amont.arrive(1); assert.deepEqual(envoyees(), ['2 off']); assert.ok(await page.$('.chercher-f')); amont.recu().length = 0;
  assert.deepEqual(demandes.filter(u => !/\/commande$/.test(u)), [], 'la recherche ne demande rien au réseau');
  // Flèches, Entrée : la feuille de l'automatisme ; puis la page d'une pièce.
  await chercher('veilleuse'); await page.keyboard.press('Enter'); await page.waitForSelector('.feuille'); assert.match(page.url(), /automatisme=veilleuse/); await page.keyboard.press('Escape'); await page.waitForFunction(() => !document.querySelector('.feuille'));
  await ctrlK(); await page.waitForSelector('.chercher-f input'); assert.match(await page.$eval('#trouves li .fort', e => e.textContent), /Veilleuse/, 'le dernier choix est en tête');
  await chercher('chambre'); await page.keyboard.press('ArrowDown'); await page.keyboard.press('ArrowDown'); await page.keyboard.press('ArrowUp'); assert.equal(await page.$eval('[role="combobox"]', e => e.getAttribute('aria-activedescendant')), 'trouve-1'); assert.equal(await page.$eval('#trouve-1', e => e.getAttribute('aria-selected')), 'true');
  await chercher('chambre 2'); await page.keyboard.press('Enter'); await page.waitForFunction(() => location.pathname === '/pieces/etage-3-chambre-2');
  // « Tout éteindre » d'où l'on est, et le retour en arrière.
  await page.waitForSelector('.entete .chercher'); await page.click('.entete .chercher'); await page.waitForSelector('.chercher-f input'); await chercher('tout eteindre'); await page.keyboard.press('Enter'); await texte(page, '2 lampes éteintes\\.'); await amont.arrive(2); assert.deepEqual(envoyees(), ['18 off', '26 off']); await page.click('.annonce button'); await pause(700); await amont.arrive(4); assert.deepEqual(envoyees(), ['18 off', '18 on', '26 off', '26 on']);
  const tel = await ouvrir('/energie', { largeur: 390, hauteur: 844 }); await tel.waitForSelector('.entete .chercher'); await tel.tap('.entete .chercher'); await tel.waitForSelector('.chercher-f input'); await tel.type('.chercher-f input', 'zzz'); await texte(tel, 'Rien ne correspond à « zzz »');
  assert.deepEqual(await tel.$eval('.chercher-f', e => { const b = e.getBoundingClientRect(); return [b.width, b.height]; }), [390, 844]); assert.ok(await tel.$eval('.chercher-f input', e => parseFloat(getComputedStyle(e).fontSize)) >= 16, 'pas de zoom automatique');
};
