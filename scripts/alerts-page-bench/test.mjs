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
// Un nœud masqué par ReactFlow (visibility: hidden, non mesuré) compte comme largeur 0.
async function flowNodes() {
  return page.$$eval('.react-flow__node', ns => ns.map(n => ({ id: n.dataset.id, w: getComputedStyle(n).visibility === 'hidden' ? 0 : n.getBoundingClientRect().width, cls: n.querySelector('.al-node').className, t: n.textContent })));
}
async function nodeClick(id) { await page.click('.react-flow__node[data-id="' + id + '"]'); await sleep(150); }

await fetch(BASE + '/__reset');
console.log('1. Lecture');
await page.goto(BASE + '/dashboard/alerts', { waitUntil: 'domcontentloaded' });
ok(await waitText('.al-group', 'Règles PromQL'), 'liste des règles affichée');
const rows = await page.$$eval('.al-row', r => r.map(x => x.textContent));
ok(rows.length >= 20, 'nombre de règles : ' + rows.length);
ok(!(await page.$eval('#panel-graphe', e => e.hidden)) && (await page.$eval('#panel-journal', e => e.hidden)), 'règles affichées, journal masqué');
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

console.log('8. Journal et indicateurs, par le menu');
const vue = v => page.waitForFunction(x => ['graphe', 'indicateurs', 'journal'].every(p => document.getElementById('panel-' + p).hidden === (p !== x)), { timeout: 4000 }, v).then(() => true, () => false);
// Le menu commun vise le port 8080 : ses liens sont reproduits ici sur l'adresse du banc.
await page.evaluate(() => { window.__sansRecharge = 1; document.body.insertAdjacentHTML('beforeend', ['', '#indicateurs', '#journal'].map((h, i) => `<a id="lien-${i}" href="/dashboard/alerts${h}" style="position:fixed;z-index:9999;background:#fff;bottom:${i * 22 + 4}px;left:45%">lien ${i}</a>`).join('')); });
await page.click('#lien-2');
ok(await vue('journal') && await page.evaluate(() => location.hash) === '#journal', '#journal → journal seul');
ok(await waitText('#alert-count-label', 'événement'), 'journal chargé : ' + await text('#alert-count-label'));
await page.click('#lien-1');
ok(await vue('indicateurs') && await page.waitForSelector('#isa-kpi .isa-compte', { timeout: 4000 }).then(() => true, () => false), '#indicateurs → indicateurs seuls, chargés');
await page.click('#lien-0');
ok(await vue('graphe') && await page.evaluate(() => !/indicateurs|journal/.test(location.hash) && window.__sansRecharge === 1), 'Règles d\'alerte depuis une autre vue : sans rechargement');
await page.goBack();
ok(await vue('indicateurs'), 'précédent → indicateurs');
await page.click('#lien-0');
await vue('graphe');
await sleep(500);
nodes = await flowNodes();
ok(nodes.length >= 4 && nodes.every(n => n.w > 50), 'graphe visible après retour');

console.log('9. Ouverture directe sur #journal, puis Graphe');
// about:blank d'abord : sinon seul le fragment change et la page n'est pas rechargée.
await page.goto('about:blank');
await page.goto(BASE + '/dashboard/alerts#journal', { waitUntil: 'domcontentloaded' });
ok(await waitText('#alert-count-label', 'événement') && !(await page.$eval('#panel-journal', e => e.hidden)), 'journal affiché d\'emblée');
// L'API est en UTC, la page en heure locale : même instant, sans la mention UTC.
const premier = (await (await fetch(BASE + '/api/v1/alerts/list?limit=1&offset=0')).json()).events[0];
const attendue = await page.evaluate(t => new Date(Date.UTC(...t.match(/\d+/g).map((n, i) => i === 1 ? n - 1 : +n))).toLocaleString('fr-FR'), premier.timestamp);
ok(await waitText('#alerts-list', attendue) && !(await text('#alerts-list')).includes('UTC'), 'heure du dernier événement en heure locale : ' + premier.timestamp + ' UTC → ' + attendue);
await sleep(800);
await page.evaluate(() => { location.hash = '#graphe'; });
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

console.log('11. Routage : lecture');
await page.setViewport({ width: 1440, height: 1100 });
await fetch(BASE + '/__reset');
await page.goto('about:blank');
await page.goto(BASE + '/dashboard/alerts#routage', { waitUntil: 'domcontentloaded' });
ok(await waitText('.al-rule-hdr h2', 'routage'), 'ouverture sur #routage → vue du routage');
ok(await waitText('.al-group', 'Notifications'), 'groupe Notifications dans la liste');
await sleep(800);
nodes = await flowNodes();
ok(['src', 'sil', 'inh', 'def', 'rx:telegram', 'rx:mqtt'].every(k => nodes.some(n => n.id === k)) && nodes.every(n => n.w > 50), 'graphe du routage : ' + nodes.map(n => n.id).join(', '));
ok(await waitText('.al-table td', 'cell_imbalance (bms_id=0x02)'), 'alerte déclenchée (simulée) et son chemin');
ok(await waitText('.al-summary', 'Par défaut'), 'essai : route par défaut → ' + await page.$$eval('.al-summary', e => e.map(x => x.textContent).join(' | ')));
ok(await page.$$eval('.react-flow__node .al-node.hl', ns => ns.length) >= 4, 'chemin surligné dans le graphe');
await nodeClick('rx:mqtt');
ok((await text('.al-card .al-dl')).includes('santuario/alerts'), 'nœud MQTT → topic');
await page.screenshot({ path: SHOTS + '/05-routage.png', fullPage: true });
await hitTest('routage (lecture)');
// Adresse changée sans rechargement (lien interne, précédent/suivant).
await page.evaluate(() => { window.__sansRecharge = 1; location.hash = '#bms:cell_ovp'; });
ok(await waitText('.al-rule-hdr h2', 'cell_ovp'), '#bms:cell_ovp sans rechargement → règle native');
await page.evaluate(() => { location.hash = '#journal'; });
ok(await page.waitForFunction(() => !document.getElementById('panel-journal').hidden, { timeout: 4000 }).then(() => true, () => false), '#journal sans rechargement → journal');
await page.goBack();
ok(await page.waitForFunction(() => !document.getElementById('panel-graphe').hidden && location.hash === '#bms:cell_ovp', { timeout: 4000 }).then(() => true, () => false), 'précédent → règles, #bms:cell_ovp');
await page.evaluate(() => { location.hash = '#routage'; });
ok(await waitText('.al-rule-hdr h2', 'routage') && await page.evaluate(() => window.__sansRecharge === 1), '#routage sans rechargement → vue du routage');
await sleep(600);

console.log('12. Silences');
await clickText('.al-table .al-btn', 'Silence 2 h');
ok(await waitText('.al-msg.ok', 'Silence n°1 créé'), 'silence rapide créé : ' + await text('.al-msg'));
ok(dialogs.some(d => d.includes('Créer un silence de 2 h') && d.includes('rule="cell_imbalance"') && d.includes('bms_id="0x02"')), 'confirmation avec les filtres de l\'alerte');
ok(await waitText('.al-table td', 'cell_imbalance bms_id=0x02'), 'le silence couvre l\'alerte');
ok(await waitText('.al-chip', 'silence n°1'), 'chemin de l\'alerte : silence n°1');
ok(await waitText('.al-row', '1 silence(s)'), 'compteur de silences dans la liste');
ok(await waitText('.al-summary', 'silence n°1'), 'essai : notification retenue par le silence');
nodes = await flowNodes();
ok(nodes.find(n => n.id === 'sil').cls.includes('stop'), 'nœud Silences marqué comme arrêt du chemin');
ok(await page.evaluate(() => [...document.querySelectorAll('.al-btn')].find(b => b.textContent === 'Créer le silence').disabled), 'création impossible sans filtre');
await page.type('#al-s-extra', 'bms_id!="0x02"');
await clickText('.al-btn', 'Créer le silence');
ok(await waitText('.al-errlist li', 'exiger une valeur'), 'silence trop large refusé par le serveur');
await setInput('#al-s-extra', '');
await page.select('#al-s-bms', '0x03');
await page.select('#al-s-dur', '3600');
await page.type('#al-s-comment', 'maintenance pack 0x03');
ok(await waitText('.al-summary', 'bms_id="0x03"'), 'filtres du formulaire affichés');
await clickText('.al-btn', 'Créer le silence');
ok(await waitText('.al-msg.ok', 'Silence n°2 créé'), 'silence du formulaire créé : ' + await text('.al-msg'));
ok(await waitText('.al-table td', 'maintenance pack 0x03'), 'commentaire affiché');
await clickText('.al-table .al-btn', 'Lever');
ok(await waitText('.al-msg.ok', 'Silence n°2 levé'), 'silence levé : ' + await text('.al-msg'));
ok(await waitText('.al-chip', 'terminé'), 'silence levé marqué terminé');
await page.screenshot({ path: SHOTS + '/06-silences.png', fullPage: true });

console.log('13. Routage : édition');
await clickText('button', 'Modifier les règles');
ok(await waitText('.al-toolbar', 'Enregistrer et appliquer') && await waitText('.al-rule-hdr h2', 'routage'), 'édition, vue du routage gardée');
await clickText('.al-hdr-actions .al-btn', '+ Route');
ok(await page.$('#al-r-name') != null, 'formulaire de la nouvelle route');
await setInput('#al-r-name', 'critique');
await page.click('#al-r-rx-mqtt');
await setInput('#al-r-gw', '30');
await setInput('#al-r-rep', '100');
ok(await waitText('.al-errlist li', 'repeat_secs = 100'), 'erreur serveur rattachée à la route : ' + await text('.al-errlist'));
nodes = await flowNodes();
ok((nodes.find(n => n.t.includes('critique')) || { cls: '' }).cls.includes('err'), 'nœud de la route marqué en erreur');
ok(await waitText('.al-row', 'erreur'), 'badge « erreur » sur l\'entrée routage');
await hitTest('routage (édition d\'une route)');
await setInput('#al-r-rep', '14400');
ok(await waitText('.al-valid', 'Brouillon valide'), 'brouillon valide');
ok((await text('.al-toolbar')).includes('routage modifié'), 'résumé : ' + (await text('.al-toolbar .al-muted')));
await page.select('#al-t-rule', 'cell_ovp');
ok(await waitText('.al-summary', 'Route critique'), 'essai sur le brouillon : route critique');
nodes = await flowNodes();
ok((nodes.find(n => n.t.includes('critique')) || { cls: '' }).cls.includes('hl'), 'route critique surlignée');
await clickText('.al-hdr-actions .al-btn', '+ Inhibition');
ok(await page.$('#al-i-src-0') != null, 'formulaire d\'inhibition');
await setInput('#al-i-src-0', 'rule=soc_critical');
ok(await waitText('.al-errlist li', 'inhibition n°1'), 'erreur de filtre d\'inhibition : ' + await text('.al-errlist'));
nodes = await flowNodes();
ok(nodes.find(n => n.id === 'inh').cls.includes('err'), 'nœud Inhibitions en erreur');
await hitTest('routage (édition des inhibitions)');
await setInput('#al-i-src-0', 'rule="soc_critical"');
ok(await waitText('.al-valid', 'Brouillon valide'), 'brouillon de nouveau valide');
await clickText('.al-seg button', 'Définition TOML');
ok(await waitText('.al-pre', '[[routing.route]]') && await waitText('.al-pre', '[[routing.inhibit]]'), 'TOML du brouillon avec [routing]');
await page.screenshot({ path: SHOTS + '/07-routage-edition.png', fullPage: true });
await page.type('#al-note', 'test banc : routage');
await clickText('.al-toolbar .al-btn', 'Enregistrer et appliquer');
ok(await waitText('.al-msg.ok', 'enregistrée'), 'enregistrement : ' + await text('.al-msg'));
ok(dialogs.some(d => d.includes('Le routage des notifications change : 1 route(s), 1 inhibition(s)')), 'confirmation avant changement de routage');
{
  const ps = await (await fetch(BASE + '/__posts')).json();
  const body = JSON.parse(ps.filter(x => x.path === '/api/v1/alerts/rules').pop().body);
  const r = body.routing.route[0];
  ok(r.name === 'critique' && r.repeat_secs === 14400 && r.group_wait_secs === 30 && r.receivers.join() === 'telegram,mqtt' && body.routing.inhibit[0].equal.join() === 'bms_id', 'corps envoyé : ' + JSON.stringify(body.routing));
}
ok((await page.evaluate(() => location.hash)) === '#routage', 'vue du routage gardée après enregistrement');
await sleep(500);
nodes = await flowNodes();
ok(nodes.some(n => n.id === 'r:rt0' && n.t.includes('critique')), 'route en vigueur dans le graphe');
ok(await waitText('.al-pre', '[[routing.route]]'), 'version en vigueur avec [routing]');

console.log('14. Enregistrement des seules règles : routage conservé');
await clickText('button', 'Modifier les règles');
await clickRow('pq_cell_ovp');
await nodeClick('alerte');
await setInput('#al-f-desc', 'Cellule haute (banc)');
ok(await waitText('.al-valid', 'Brouillon valide') && !(await text('.al-toolbar')).includes('routage modifié'), 'routage inchangé dans le résumé');
const nDialogs = dialogs.length;
await clickText('.al-toolbar .al-btn', 'Enregistrer et appliquer');
ok(await waitText('.al-msg.ok', 'enregistrée'), 'enregistrement : ' + await text('.al-msg'));
ok(!dialogs.slice(nDialogs).some(d => d.includes('routage')), 'aucune confirmation de routage');
{
  const ps = await (await fetch(BASE + '/__posts')).json();
  const body = JSON.parse(ps.filter(x => x.path === '/api/v1/alerts/rules').pop().body);
  ok(body.routing.route.length === 1 && body.routing.route[0].name === 'critique' && body.routing.inhibit.length === 1, 'routage renvoyé tel quel');
}
const writes = (await (await fetch(BASE + '/__posts')).json()).map(x => x.path);
ok(writes.every(w => w.startsWith('/api/v1/alerts/')), 'écritures limitées aux points simulés : ' + [...new Set(writes)].join(', '));

// En dernier : la page quitte le banc.
{
  const partie = page.waitForRequest(r => r.isNavigationRequest() && new URL(r.url()).port === '8100', { timeout: 5000 }).then(r => new URL(r.url()).pathname, () => 'aucune');
  await page.evaluate(() => { location.hash = '#encours'; });
  ok(await partie === '/alarmes', '#encours → écran Alarmes de l\'application');
}

const realErrors = consoleErrors.filter(e => !/fonts\.g|jsdelivr|ERR_|Failed to load resource|ws\/bms\/stream/.test(e));
ok(realErrors.length === 0, 'aucune erreur JavaScript' + (realErrors.length ? ' : ' + realErrors.join(' | ') : ''));
console.log(`\n${pass} OK, ${fail} échec(s). Dialogues : ${dialogs.length}`);
await browser.close();
process.exit(fail ? 1 : 0);
