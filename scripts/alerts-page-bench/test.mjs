// Parcours complet de la page Alertes dans Chrome sans écran (banc local server.mjs).
import puppeteer from 'puppeteer-core';

const BASE = 'http://127.0.0.1:' + (process.env.PORT || 8099);
const SHOTS = process.argv[2] || '.';
let pass = 0, fail = 0;
const ok = (cond, what) => { if (cond) { pass++; console.log('  OK  ', what); } else { fail++; console.log('  ÉCHEC', what); } };
const sleep = ms => new Promise(r => setTimeout(r, ms));

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless: true, args: ['--no-first-run', '--no-default-browser-check'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1440, height: 1100 });
const consoleErrors = [];
const dialogs = [];
page.on('console', m => { if (m.type() === 'error') consoleErrors.push(m.text()); });
page.on('pageerror', e => consoleErrors.push('pageerror: ' + e.message));
page.on('dialog', async d => { dialogs.push(d.message()); await d.accept(); });

const text = sel => page.$eval(sel, el => el.textContent).catch(() => '');
async function waitText(sel, needle, timeout = 6000) {
  try {
    await page.waitForFunction((s, n) => [...document.querySelectorAll(s)].some(e => e.textContent.includes(n)), { timeout }, sel, needle);
    return true;
  } catch (e) { return false; }
}
// Centre l'élément avant chaque clic : la barre du haut (position fixe) masquerait un
// élément que Puppeteer amène tout en haut de la fenêtre.
// base.html : scroll-behavior smooth → défilement instantané, sinon le clic tombe en plein défilement.
const center = el => el.evaluate(e => e.scrollIntoView({ block: 'center', behavior: 'instant' }));
const rawClick = page.click.bind(page);
page.click = async (sel, opts) => { const el = await page.$(sel); if (el) await center(el); return rawClick(sel, opts); };
async function clickText(sel, needle) {
  const els = await page.$$(sel);
  for (const el of els) {
    const t = await el.evaluate(e => e.textContent);
    if (t.includes(needle)) { await center(el); await el.click(); return true; }
  }
  throw new Error('introuvable : ' + sel + ' « ' + needle + ' »');
}
async function clickRow(id) {
  for (const el of await page.$$('.al-row')) {
    if ((await el.$eval('.al-id', e => e.textContent)) === id) { await center(el); await el.click(); return; }
  }
  throw new Error('règle introuvable : ' + id);
}
async function setInput(sel, value) {
  await page.click(sel, { clickCount: 3 });
  await page.$eval(sel, el => el.select && el.select());
  await page.keyboard.press('Backspace');
  if (value) await page.type(sel, value);
}
async function flowNodes() {
  return page.$$eval('.react-flow__node', ns => ns.map(n => ({ id: n.dataset.id, w: n.getBoundingClientRect().width, cls: n.querySelector('.al-node').className, t: n.textContent })));
}
async function nodeClick(id) { await page.click('.react-flow__node[data-id="' + id + '"]'); await sleep(150); }

await fetch(BASE + '/__reset');
console.log('1. Lecture');
await page.goto(BASE + '/dashboard/alerts', { waitUntil: 'domcontentloaded' });
ok(await waitText('.al-group', 'Règles PromQL'), 'liste des règles affichée');
const rows = await page.$$eval('.al-row', r => r.map(x => x.textContent));
ok(rows.length >= 20, 'nombre de règles : ' + rows.length);
ok((await text('#tab-graphe')).includes('Graphe') && (await page.$eval('#panel-journal', e => e.hidden)), 'onglet Graphe actif, Journal masqué');
await sleep(800);
let nodes = await flowNodes();
ok(nodes.length >= 4 && nodes.every(n => n.w > 50), 'graphe ReactFlow : ' + nodes.map(n => n.id).join(' → '));
ok(await page.$('.react-flow__edge') != null, 'arêtes dessinées');
ok((await text('#alert-status-badge')).length > 0 && !(await text('#alert-status-badge')).includes('Chargement'), 'badge en-tête : ' + await text('#alert-status-badge'));
ok((await text('.al-toolbar')).includes('version n°1'), 'version en vigueur affichée');
await clickText('.al-row', 'pq_cell_ovp');
await sleep(500);
ok((await page.evaluate(() => location.hash)) === '#promql:pq_cell_ovp', 'lien de la règle dans l\'adresse : ' + await page.evaluate(() => location.hash));
await nodeClick('alerte');
ok((await text('.al-card .al-dl')).includes('Identifiant'), 'clic sur le nœud Alerte → propriétés');
ok(await waitText('.al-table td', 'bms_id'), 'valeurs en direct par série');
await page.screenshot({ path: SHOTS + '/01-lecture.png', fullPage: true });
// Garde-fou de mise en page : chaque bouton de l'éditeur est cliquable en son centre.
async function hitTest(label) {
  const bad = await page.$$eval('#al-editor button, #al-editor input, #al-editor select', els => els.filter(e => {
    e.scrollIntoView({ block: 'center', behavior: 'instant' });
    const b = e.getBoundingClientRect();
    if (!b.width || !b.height) return true;
    const t = document.elementFromPoint(b.x + b.width / 2, b.y + b.height / 2);
    return !(t === e || e.contains(t) || (t && t.htmlFor === e.id));
  }).map(e => e.tagName + ' «' + (e.textContent || e.id).slice(0, 25) + '»'));
  ok(bad.length === 0, label + ' : commandes cliquables' + (bad.length ? ' — masquées : ' + bad.join(', ') : ''));
}
await hitTest('lecture');

console.log('2. Règle native');
await clickRow('cell_ovp');
await sleep(400);
const nat = await page.evaluate(() => [...document.querySelectorAll('.al-row')].find(r => r.classList.contains('sel')).textContent);
ok(nat.includes('cell_ovp') && !nat.includes('pq_'), 'règle native sélectionnée : ' + nat);
nodes = await flowNodes();
ok(nodes.some(n => n.t.includes('CONDITION (RUST)')), 'nœud condition Rust');

console.log('3. Édition : erreur puis correction');
await clickText('.al-row', 'pq_cell_ovp');
await clickText('button', 'Modifier les règles');
if (!(await waitText('.al-toolbar', 'Enregistrer et appliquer'))) {
  console.log('DIAG toolbar:', await text('.al-toolbar'), '| sel:', await text('.al-row.sel'), '| dialogs:', dialogs);
  await page.screenshot({ path: SHOTS + '/diag-edition.png', fullPage: true });
}
ok(await waitText('.al-toolbar', 'Enregistrer et appliquer'), 'mode édition');
await nodeClick('seuil');
ok(await page.$('#al-f-clear') != null, 'formulaire du seuil');
await setInput('#al-f-clear', '3.7');
ok(await waitText('.al-errlist li', 'doit être ≤ above'), 'erreur serveur rattachée à la règle : ' + (await text('.al-errlist')));
nodes = await flowNodes();
ok(nodes.find(n => n.id === 'seuil').cls.includes('err'), 'nœud Seuil marqué en erreur');
ok(await page.$eval('.al-toolbar .al-btn.primary', b => b.disabled), 'enregistrement bloqué');
await setInput('#al-f-thr', 'abc');
ok(await waitText('.al-errlist li', 'seuil : nombre attendu'), 'erreur de saisie côté navigateur');
await setInput('#al-f-thr', '3,6');
await setInput('#al-f-clear', '3.52');
ok(await waitText('.al-valid', 'Brouillon valide'), 'brouillon valide (virgule décimale acceptée)');
ok((await text('.al-toolbar')).includes('1 modifiée(s)'), 'résumé des changements : 1 modifiée');
ok(await waitText('.al-row.sel', 'modifiée'), 'badge « modifiée » dans la liste');
ok(await waitText('.al-table th', 'Brouillon'), 'colonne Brouillon des valeurs');
await clickText('.al-seg button', 'Définition TOML');
ok(await waitText('.al-pre', 'clear = 3.52'), 'aperçu TOML du brouillon');
await page.screenshot({ path: SHOTS + '/02-edition.png', fullPage: true });
await hitTest('édition (nœud Seuil)');
await nodeClick('data');
await hitTest('édition (nœud Métrique)');
await nodeClick('alerte');
await hitTest('édition (nœud Alerte)');
await nodeClick('seuil');

console.log('4. Enregistrement');
await page.type('#al-note', 'test banc : retour 3,52 V');
await clickText('.al-toolbar .al-btn', 'Enregistrer et appliquer');
ok(await waitText('.al-msg.ok', 'Version n°2 enregistrée'), 'version n°2 enregistrée : ' + await text('.al-msg'));
ok(!(await text('.al-toolbar')).includes('Enregistrer'), 'retour en lecture');
ok((await page.evaluate(() => location.hash)) === '#promql:pq_cell_ovp', 'règle toujours sélectionnée');
await nodeClick('seuil');
ok((await text('.al-card .al-dl')).includes('3,52'), 'seuil de retour appliqué (3,52)');
const posts = await (await fetch(BASE + '/__posts')).json();
const saved = JSON.parse(posts.filter(p => p.path === '/api/v1/alerts/rules').pop().body);
ok(saved.note === 'test banc : retour 3,52 V' && saved.rules.find(r => r.id === 'pq_cell_ovp').clear === 3.52 && saved.rules.find(r => r.id === 'pq_cell_ovp').above === 3.6, 'corps envoyé : note, above 3.6, clear 3.52');

console.log('5. Versions et restauration');
await clickText('.al-seg button', 'Versions');
ok(await waitText('.al-table td', 'test banc'), 'historique : note visible');
await clickText('.al-table .al-btn', 'Restaurer');
ok(await waitText('.al-msg.ok', 'restaurée'), 'restauration : ' + await text('.al-msg'));
ok(dialogs.some(d => d.includes('Restaurer la version n°1')), 'confirmation demandée avant restauration');
ok(await waitText('.al-toolbar', 'version n°3') && (await text('.al-toolbar')).includes('restauration'), 'version n°3 (restauration) en vigueur : ' + (await text('.al-toolbar')).slice(0, 120));
await clickText('.al-table .al-btn', 'Voir');
ok(await waitText('.al-side-hdr', 'Version n°'), 'affichage d\'une version');
await clickText('.al-side-hdr .al-btn', 'Fermer');
await clickText('button', 'Relire le fichier');
ok(await waitText('.al-msg.ok', 'rien de changé') || await waitText('.al-msg.ok', 'Fichier importé'), 'relecture du fichier : ' + await text('.al-msg'));

console.log('6. Nouvelle règle, constructeur, duplication, suppression, notify');
await clickText('button', 'Modifier les règles');
await clickText('.al-btn', '+ Nouvelle règle PromQL');
ok(await waitText('.al-row.sel', 'pq_nouvelle_1'), 'nouvelle règle sélectionnée');
await setInput('#al-f-metric', 'bms_temp_max');
await setInput('#al-f-filter', 'bms_id="0x01"');
ok(await waitText('.al-fhint', 'bms_temp_max{bms_id="0x01"}'), 'expression construite');
ok(await waitText('.al-table td', 'bms_id="0x01"'), 'valeurs en direct de l\'expression du brouillon (1 série)');
await page.click('#al-f-neg');
nodes = await flowNodes();
ok(nodes.some(n => n.id === 'op'), 'nœud Opération ajouté par −x');
await page.click('#al-f-neg');
await nodeClick('seuil');
await page.select('#al-f-cmp', 'above');
await setInput('#al-f-thr', '40');
await setInput('#al-f-clear', '38');
await setInput('#al-f-for', '120');
ok((await text('.al-summary')).includes('pendant 2 min'), 'phrase de synthèse : ' + await text('.al-summary'));
await nodeClick('alerte');
await setInput('#al-f-id', 'pq_test_temp');
await setInput('#al-f-desc', 'Température BMS 1');
await page.select('#al-f-sev', 'critical');
ok(await waitText('.al-valid', 'Brouillon valide'), 'nouvelle règle valide');
await clickText('.al-hdr-actions .al-btn', 'Dupliquer');
ok(await waitText('.al-row.sel', 'pq_test_temp_copie'), 'duplication');
await setInput('#al-f-id', 'pq_cell_ovp');
ok(await waitText('.al-errlist li', 'identifiant en double'), 'identifiant en double signalé');
await clickText('.al-hdr-actions .al-btn', 'Supprimer');
ok(!(await page.$$eval('.al-row', r => r.map(x => x.textContent))).some(t => t.includes('pq_test_temp_copie') || t.startsWith('pq_cell_ovpnouvelle')), 'copie supprimée');
ok(await waitText('.al-valid', 'Brouillon valide'), 'brouillon de nouveau valide');
await clickRow('pq_test_temp');
await setInput('#al-interval', '2');
ok(await waitText('.al-msg.err', 'intervalle'), 'intervalle hors limites signalé');
await setInput('#al-interval', '20');
await page.click('#al-notify');
ok(await waitText('.al-valid', 'Brouillon valide'), 'valide avec notify');
ok((await text('.al-toolbar')).includes('1 nouvelle(s)') && (await text('.al-toolbar')).includes('réglages globaux'), 'résumé : ' + (await text('.al-toolbar .al-muted')));
await clickText('.al-toolbar .al-btn', 'Enregistrer et appliquer');
ok(await waitText('.al-msg.ok', 'enregistrée'), 'enregistrement : ' + await text('.al-msg'));
ok(dialogs.some(d => d.includes('notifications Telegram')), 'confirmation avant activation de notify');
ok((await text('#al-mode')).includes('Notifications PromQL actives'), 'en-tête : ' + await text('#al-mode'));
ok((await page.evaluate(() => location.hash)) === '#promql:pq_test_temp', 'nouvelle règle sélectionnée après enregistrement');

console.log('7. Expression libre, annulation');
await clickText('button', 'Modifier les règles');
await nodeClick('data');
await clickText('.al-seg button', 'Expression libre');
await setInput('#al-f-expr', 'max by (bms_id) (bms_temp_max)');
await sleep(300);
nodes = await flowNodes();
ok(nodes.some(n => n.t.includes('EXPRESSION PROMQL')), 'nœud expression libre');
ok(await page.evaluate(() => [...document.querySelectorAll('.al-seg button')].find(b => b.textContent === 'Constructeur').disabled), 'constructeur désactivé pour une expression complexe');
await setInput('#al-f-expr', 'max by (bms_id (bms_temp_max)');
ok(await waitText('.al-errlist li', 'expr invalide'), 'expression invalide signalée');
nodes = await flowNodes();
ok(nodes.find(n => n.id === 'data').cls.includes('err'), 'nœud Métrique en erreur');
await clickText('.al-toolbar .al-btn', 'Annuler les modifications');
ok(dialogs.some(d => d.includes('Abandonner')), 'confirmation avant abandon');
ok(!(await text('.al-toolbar')).includes('Enregistrer'), 'brouillon abandonné');

console.log('8. Onglet Journal');
await page.click('#tab-journal');
ok(await page.evaluate(() => location.hash) === '#journal', 'adresse #journal');
ok(await waitText('#alert-count-label', 'événement'), 'journal chargé : ' + await text('#alert-count-label'));
ok(await page.$eval('#panel-graphe', e => e.hidden), 'graphe masqué');
await page.focus('#tab-journal');
await page.keyboard.press('ArrowLeft');
ok(await page.evaluate(() => document.activeElement.id) === 'tab-graphe' && !(await page.$eval('#panel-graphe', e => e.hidden)), 'flèche gauche → onglet Graphe');
await sleep(500);
nodes = await flowNodes();
ok(nodes.length >= 4 && nodes.every(n => n.w > 50), 'graphe visible après retour');

console.log('9. Ouverture directe sur #journal, puis Graphe');
await page.goto(BASE + '/dashboard/alerts#journal', { waitUntil: 'domcontentloaded' });
ok(await waitText('#alert-count-label', 'événement'), 'journal affiché d\'emblée');
await sleep(800);
await page.click('#tab-graphe');
await sleep(800);
nodes = await flowNodes();
ok(nodes.length >= 4 && nodes.every(n => n.w > 50), 'graphe correctement dimensionné après ouverture sur Journal');
const box = await page.$eval('.react-flow__node[data-id="data"]', n => n.getBoundingClientRect());
const canvas = await page.$eval('.al-canvas', n => { const b = n.getBoundingClientRect(); return { left: b.left, right: b.right }; });
const all = await page.$$eval('.react-flow__node', ns => ns.map(n => { const b = n.getBoundingClientRect(); return [n.dataset.id, Math.round(b.left), Math.round(b.right)]; }));
ok(all.every(([, l, r]) => l >= canvas.left - 1 && r <= canvas.right + 1), 'nœuds dans le cadre du graphe [' + Math.round(canvas.left) + '–' + Math.round(canvas.right) + '] : ' + JSON.stringify(all));

console.log('10. Thème sombre');
await page.evaluate(() => document.documentElement.classList.add('dark'));
await sleep(300);
await page.screenshot({ path: SHOTS + '/03-sombre.png', fullPage: true });
await page.setViewport({ width: 420, height: 900 });
await page.evaluate(() => document.documentElement.classList.remove('dark'));
await sleep(400);
await page.screenshot({ path: SHOTS + '/04-mobile.png', fullPage: true });
{
  const c = await page.$eval('.al-canvas', n => { const b = n.getBoundingClientRect(); return { left: b.left, right: b.right }; });
  const ns = await page.$$eval('.react-flow__node', a => a.map(n => { const b = n.getBoundingClientRect(); return [Math.round(b.left), Math.round(b.right)]; }));
  ok(ns.length >= 4 && ns.every(([l, r]) => l >= c.left - 1 && r <= c.right + 1), 'recadrage après passage à 420 px : ' + JSON.stringify(ns) + ' dans [' + Math.round(c.left) + '–' + Math.round(c.right) + ']');
}

const realErrors = consoleErrors.filter(e => !/fonts\.g|jsdelivr|ERR_|Failed to load resource|ws\/bms\/stream/.test(e));
ok(realErrors.length === 0, 'aucune erreur JavaScript' + (realErrors.length ? ' : ' + realErrors.join(' | ') : ''));
console.log(`\n${pass} OK, ${fail} échec(s). Dialogues : ${dialogs.length}`);
await browser.close();
process.exit(fail ? 1 : 0);
