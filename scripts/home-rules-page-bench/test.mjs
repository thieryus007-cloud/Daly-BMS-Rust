// Parcours de l'éditeur home-rules dans Chrome sans écran, contre une INSTANCE D'ESSAI du
// service (vrai moteur, vraies valeurs MQTT), configurée pour ne rien pouvoir commander :
// `proprietaire = []` et passerelle Matter injoignable (voir README.md). Le banc refuse le
// port 8092 du service en place.
import puppeteer from 'puppeteer-core';

const BASE = process.env.BASE || 'http://192.168.1.141:8093';
if (/:8092\b/.test(BASE)) {
  console.error('Refus : 8092 est le service en place. Le banc écrit (automatismes banc-*, lieux) : instance d’essai seulement.');
  process.exit(2);
}
const SHOTS = process.argv[2] || '.';
let pass = 0, fail = 0;
const ok = (cond, what) => { if (cond) { pass++; console.log('  OK  ', what); } else { fail++; console.log('  ÉCHEC', what); } };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const api = async (path, method = 'GET', body) => {
  const r = await fetch(BASE + path, { method, headers: body ? { 'content-type': 'application/json' } : {}, body: body ? JSON.stringify(body) : undefined });
  const t = await r.text();
  return { status: r.status, json: t ? JSON.parse(t) : null };
};

// ── Remise à zéro de l'instance d'essai ─────────────────────────────────────────────
const LIEUX_VIDES = { etages: [], zones: [], affectations: {} };
async function nettoyer() {
  const l = await api('/api/automatismes');
  for (const a of l.json.automatismes) if (a.id.startsWith('banc-')) await api(`/api/automatismes/${a.id}`, 'DELETE');
  await api('/api/lieux', 'PUT', LIEUX_VIDES);
}
await nettoyer();
const sante = await api('/api/sante');
if (!sante.json?.arme) { console.error('instance d’essai non armée'); process.exit(2); }
const objets = (await api('/api/objets')).json;
// Lampes et prises Matter : commandables d'après la page Matter, même avec `proprietaire = []`. Leurs
// commandes ne partent que par `[matter] passerelle` ; PASSERELLE_INJOIGNABLE=1 dit que cette adresse
// a été contrôlée (voir README.md). Tout autre objet commandable : refus.
const commandables = objets.filter(o => o.commandable).map(o => o.id);
if (commandables.some(id => !id.startsWith('matter:'))) { console.error('Refus : objets commandables hors Matter (proprietaire non vide).'); process.exit(2); }
if (commandables.length && process.env.PASSERELLE_INJOIGNABLE !== '1') { console.error('Refus : contrôler que la passerelle de l’instance est injoignable, puis PASSERELLE_INJOIGNABLE=1.'); process.exit(2); }

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless: true, args: ['--no-first-run', '--no-default-browser-check'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1500, height: 950 });
const erreurs = [];
// COOP ignoré en http:// (origine non sécurisée) : avertissement de Chrome, attendu.
page.on('console', m => { if (m.type() === 'error' && !/Cross-Origin-Opener-Policy|Failed to load resource/.test(m.text())) erreurs.push(m.text().slice(0, 300)); });
page.on('pageerror', e => erreurs.push('pageerror: ' + e.message));
page.on('dialog', async d => { await d.accept(); });

async function attendre(fn, what, timeout = 8000, ...args) {
  try { await page.waitForFunction(fn, { timeout }, ...args); return true; } catch { console.log('     (attente expirée : ' + what + ')'); return false; }
}
const texte = () => page.evaluate(() => document.body.innerText);
/** Clique le premier élément `sel` dont le texte contient `t` (visible). */
async function cliquerTexte(sel, t, idx = 0) {
  const fait = await page.evaluate((sel, t, idx) => {
    const l = [...document.querySelectorAll(sel)].filter(e => e.offsetParent !== null && e.textContent.includes(t));
    const e = l[idx]; if (!e) return false;
    e.scrollIntoView({ block: 'center' }); e.click(); return true;
  }, sel, t, idx);
  if (!fait) throw new Error(`introuvable : ${sel} « ${t} »`);
  await sleep(250);
}
/** Choisit une option dans la liste déroulante antd ouverte. */
async function choisirOption(t) {
  await attendre((t) => [...document.querySelectorAll('.ant-select-dropdown:not(.ant-select-dropdown-hidden) .ant-select-item-option')].some(e => e.textContent.includes(t)), 'option ' + t, 5000, t);
  await cliquerTexte('.ant-select-dropdown:not(.ant-select-dropdown-hidden) .ant-select-item-option', t);
}
async function saisir(sel, valeur) {
  const el = await page.$(sel); if (!el) throw new Error('introuvable : ' + sel);
  await el.click({ clickCount: 3 }); await page.keyboard.press('Backspace'); await el.type(valeur); await sleep(150);
}
const boutonActif = (t) => page.evaluate((t) => { const b = [...document.querySelectorAll('button')].find(e => e.offsetParent !== null && e.textContent.trim().includes(t)); return b ? !b.disabled : null; }, t);
async function panneau(icone) {
  await page.evaluate((i) => document.querySelector(`.grl-dg__aside span[aria-label="${i}"]`).closest('button').click(), icone);
  await sleep(600);
}
/** Relie la poignée droite du nœud `a` à la poignée gauche du nœud `b` (noms affichés). */
async function relier(a, b) {
  const pos = await page.evaluate((a, b) => {
    const noeud = n => [...document.querySelectorAll('.react-flow__node')].find(e => e.textContent.includes(n));
    const r = (e) => { const x = e.getBoundingClientRect(); return { x: x.x + x.width / 2, y: x.y + x.height / 2 }; };
    const s = noeud(a)?.querySelector('.react-flow__handle-right'), t = noeud(b)?.querySelector('.react-flow__handle-left');
    return s && t ? [r(s), r(t)] : null;
  }, a, b);
  if (!pos) throw new Error(`poignées introuvables : ${a} → ${b}`);
  await page.mouse.move(pos[0].x, pos[0].y); await page.mouse.down();
  await page.mouse.move((pos[0].x + pos[1].x) / 2, (pos[0].y + pos[1].y) / 2, { steps: 8 });
  await page.mouse.move(pos[1].x, pos[1].y, { steps: 8 }); await page.mouse.up(); await sleep(400);
}

// ── 1. Liste ────────────────────────────────────────────────────────────────────────
console.log('— Liste des automatismes');
await page.goto(BASE + '/#/automatismes', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelectorAll('.ant-table-row').length >= 2, 'lignes');
ok((await page.$$('.ant-table-row')).length >= 2, 'au moins 2 automatismes listés');
const onglets = await page.$$eval('.hr-onglets-automatismes .ant-tabs-tab', (t) => t.map((x) => x.textContent));
ok((await page.title()) === 'Automatismes' && onglets.length === 2 && onglets[0].startsWith('Graphes et tables de décision') && onglets[1].startsWith('Programmes Logic-Mesh'),
  `page « Automatismes », ouverte sur deux onglets (${onglets.join(' | ')})`);
ok((await texte()).includes('armé'), 'en-tête : service armé');
ok((await texte()).includes('appui sur molette (canal 1)'), 'déclencheur de la molette résumé');
const ligneMolette = await page.evaluateHandle(() => [...document.querySelectorAll('.ant-table-row')].find(r => r.textContent.includes('molette-b1-canal1')));
await (await ligneMolette.$$('.ant-segmented-item'))[2].click();
await attendre(() => document.querySelector('.ant-modal-confirm'), 'confirmation actif');
ok((await texte()).includes('réellement envoyées'), 'passage en actif : confirmation affichée');
await cliquerTexte('.ant-modal-confirm button', 'Annuler');
await sleep(500);
ok((await api('/api/automatismes/molette-b1-canal1')).json.santuario.etat === 'observation', 'confirmation refusée : reste en observation');
// Recherche et filtres de la liste (onglet des graphes ; sur le modèle de la page Appareils).
const lignesListe = () => page.$$eval('.ant-table-row', (l) => l.length);
const total = await lignesListe();
ok(!!(await page.$('.hr-recherche-automatismes input')), 'barre de recherche présente');
await saisir('.hr-recherche-automatismes input', 'MOLETTE canal');
await attendre((n) => document.querySelectorAll('.ant-table-row').length < n, 'filtrage', 5000, total);
ok((await lignesListe()) === 1 && (await texte()).includes(`1 graphe(s) sur ${total}`), 'recherche « MOLETTE canal » : une ligne, compteur « 1 sur N »');
await saisir('.hr-recherche-automatismes input', 'aucun-automatisme-ainsi');
await sleep(300);
ok((await texte()).includes('Aucun automatisme ne correspond'), 'recherche sans résultat : message dédié');
await cliquerTexte('.hr-recherche-automatismes button', 'Tout afficher');
ok((await lignesListe()) === total, '« Tout afficher » rend toute la liste');
await page.click('.hr-recherche-automatismes .ant-select');
await choisirOption('actif');
await page.keyboard.press('Escape');
await sleep(300);
const enActif = (await api('/api/automatismes')).json.automatismes.filter((a) => a.etat === 'actif' && a.genre !== 'programme').length;
ok((await lignesListe()) === enActif && enActif < total, `filtre « actif » : ${enActif} ligne(s) sur ${total}`);
await page.reload({ waitUntil: 'networkidle2' });
await sleep(1500);
ok((await lignesListe()) === enActif && (await texte()).includes(`${enActif} graphe(s) sur ${total}`), 'filtre gardé après rechargement de la page');
await cliquerTexte('.hr-recherche-automatismes button', 'Tout afficher');
await page.screenshot({ path: `${SHOTS}/01-liste.png` });

// ── 2. Éditeur : chargement sans modification ───────────────────────────────────────
console.log('— Éditeur de la molette');
await page.goto(BASE + '/#/automatisme/molette-b1-canal1', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelectorAll('.react-flow__node').length >= 7, 'nœuds');
await sleep(1500);
ok((await page.$$('.react-flow__node')).length === 7, '7 nœuds affichés');
ok((await boutonActif('Enregistrer')) === false, 'ouvert sans modification : « Enregistrer » inactif');
const palette = await page.$$eval('.grl-dg__aside__menu__components .draggable-component', l => l.filter(e => e.offsetParent !== null).map(e => e.textContent));
ok(!palette.some(t => /Function/i.test(t)), 'palette sans nœud Function');
ok(['Commander un ap', 'Lire un appareil', 'Minuterie', 'Variable', 'Notification'].every(n => palette.some(t => t.includes(n))), 'palette : 5 nœuds « Maison »');
ok((await texte()).includes('Lumière Thiery · luminosité'), 'nœud commande : résumé avec le nom de l’objet du rôle');

// ── 3. Simulation par le moteur du service ──────────────────────────────────────────
console.log('— Simulation');
await panneau('play-circle');
await attendre(() => [...document.querySelectorAll('button')].some(b => b.textContent.includes('Simuler')), 'bouton Simuler');
await cliquerTexte('button', 'Simuler');
await attendre(() => document.querySelector('.hr-bandeau'), 'bandeau de simulation', 10000);
const bandeau = await page.$eval('.hr-bandeau', e => e.textContent);
const jugement = commandables.includes('matter:2') ? 'simulee' : 'refusee';
ok(new RegExp(`Lumière Thiery · brightness \\d+ · ${jugement}`).test(bandeau), `bandeau : action luminosité jugée (${jugement}) — « ${bandeau.slice(0, 90)} »`);
const traces = await page.$$eval('.grl-dg__simulator__nodes-list__node', l => l.map(e => e.textContent));
ok(traces.some(t => t.includes('Niveau')) && traces.some(t => t.includes('Régler la luminosité')), `trace nœud par nœud (${traces.length} lignes)`);
await page.screenshot({ path: `${SHOTS}/02-simulation.png` });

// ── 4. Tests ────────────────────────────────────────────────────────────────────────
console.log('— Tests');
await cliquerTexte('.ant-tabs-tab', 'Tests');
await cliquerTexte('button', 'Exécuter les tests');
await attendre(() => document.body.innerText.includes('5/5 réussi'), '5/5');
ok((await texte()).includes('5/5 réussi'), '5 tests sur 5 réussis (moteur du service)');
await cliquerTexte('button', 'Ajouter la dernière simulation');
await cliquerTexte('button', 'Exécuter les tests');
await attendre(() => document.body.innerText.includes('6/6 réussi'), '6/6');
ok((await texte()).includes('6/6 réussi'), 'test tiré de la simulation ajouté et réussi (6/6)');
ok((await boutonActif('Enregistrer')) === true, 'brouillon modifié : « Enregistrer » actif');
await page.screenshot({ path: `${SHOTS}/03-tests.png` });

// ── 5. Renommer un rôle ─────────────────────────────────────────────────────────────
console.log('— Rôles');
await cliquerTexte('.ant-tabs-tab', 'Rôles et déclencheurs');
await page.evaluate(() => { const i = [...document.querySelectorAll('.hr-role input')].find(e => e.value === 'lampe'); i.focus(); i.select(); });
await page.keyboard.type('lumiere'); await page.keyboard.press('Enter'); await sleep(400);
ok(await page.evaluate(() => [...document.querySelectorAll('.hr-role input')].some(e => e.value === 'lumiere')), 'rôle « lumiere » dans la liste des rôles');
await cliquerTexte('.ant-tabs-tab', 'Tests');
await cliquerTexte('button', 'Exécuter les tests');
await attendre(() => document.body.innerText.includes('6/6 réussi'), '6/6 après renommage');
ok((await texte()).includes('6/6 réussi'), 'rôle renommé partout (graphe, déclencheur, tests) : 6/6');
await cliquerTexte('button', 'Annuler');
await cliquerTexte('.ant-popover button', 'Annuler les modifications');
await sleep(500);
ok((await boutonActif('Enregistrer')) === false, 'modifications annulées');

// ── 6. Création entièrement dans la page, comparée au même écrit à la main ───────────
console.log('— Création dans la page');
await page.goto(BASE + '/#/automatismes?onglet=graphes', { waitUntil: 'networkidle2' });
await cliquerTexte('button', 'Nouveau graphe');
await attendre(() => document.querySelector('.ant-modal input#nom'), 'fenêtre de création');
await saisir('.ant-modal input#nom', 'Banc bouton');
ok((await page.$eval('.ant-modal input#id', e => e.value)) === 'banc-bouton', 'identifiant tiré du nom : banc-bouton');
await cliquerTexte('.ant-modal label', 'Bouton → marche/arrêt');
await page.click('.ant-modal input#role_bouton'); await page.keyboard.type('BILRESA beige'); await choisirOption('BILRESA beige');
await page.click('.ant-modal input#role_lampe'); await page.keyboard.type('Lumière Thiery'); await choisirOption('Lumière Thiery');
await cliquerTexte('.ant-modal-footer button', 'Créer');
await attendre(() => location.hash === '#/automatisme/banc-bouton', 'ouverture de l’éditeur');
await attendre(() => document.querySelectorAll('.react-flow__node').length >= 3, 'nœuds du modèle');
await sleep(1200);
ok((await boutonActif('Enregistrer')) === false, 'créé et ouvert sans modification');
await panneau('appstore');
await cliquerTexte('.hr-panneau-objets__ligne button', '+ commander');
await attendre(() => [...document.querySelectorAll('.react-flow__node')].some(n => n.textContent.includes('commander lampe')), 'nœud ajouté');
ok(true, 'nœud « commander lampe » ajouté depuis le panneau des objets');
await page.evaluate(() => {
  const n = [...document.querySelectorAll('.react-flow__node')].find(e => e.textContent.includes('commander lampe'));
  const s = [...n.querySelectorAll('.ant-select')].find(e => e.textContent.includes('choisir'));
  s.querySelector('.ant-select-selector').dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
});
await choisirOption('éteindre (off)');
await page.evaluate(() => document.querySelector('.grl-dg__aside span[aria-label="appstore"]').closest('button').click());
await sleep(500);
await page.evaluate(() => window.dispatchEvent(new Event('resize')));
await relier('Entrée', 'commander lampe');
await relier('commander lampe', 'Sortie');
await page.screenshot({ path: `${SHOTS}/04-creation.png` });
await cliquerTexte('button', 'Enregistrer');
await attendre(() => document.body.innerText.includes('Enregistré (version'), 'enregistrement', 10000);
ok((await texte()).includes('Enregistré (version'), 'enregistré par l’éditeur (nouvelle version)');
const page1 = (await api('/api/automatismes/banc-bouton')).json;

// Le même, écrit à la main, envoyé par l'API (mêmes réglages, mêmes nœuds).
const main = JSON.parse(JSON.stringify(page1));
main.santuario.id = 'banc-main';
main.nodes = [
  { id: 'entree', type: 'inputNode', name: 'Entrée', position: { x: 0, y: 0 }, content: {} },
  { id: 'basculer', type: 'customNode', name: 'Basculer', position: { x: 300, y: 0 }, content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'toggle' } } },
  { id: 'eteindre', type: 'customNode', name: 'commander lampe', position: { x: 300, y: 200 }, content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'off' } } },
  { id: 'sortie', type: 'outputNode', name: 'Sortie', position: { x: 600, y: 0 }, content: {} },
];
main.edges = [['entree', 'basculer'], ['basculer', 'sortie'], ['entree', 'eteindre'], ['eteindre', 'sortie']].map(([s, t], i) => ({ id: `m${i}`, sourceId: s, targetId: t, type: 'edge' }));
ok((await api('/api/automatismes', 'POST', main)).status === 200, 'version écrite à la main acceptée');
const forme = (c) => {
  const nom = Object.fromEntries(c.nodes.map(n => [n.id, n.name]));
  return JSON.stringify({
    santuario: { ...c.santuario, id: 'x' },
    noeuds: c.nodes.map(n => ({ t: n.type, nom: n.name, c: n.content })).sort((a, b) => a.nom.localeCompare(b.nom)),
    aretes: c.edges.map(e => `${nom[e.sourceId]}→${nom[e.targetId]}${e.sourceHandle ? '#' + e.sourceHandle : ''}`).sort(),
  });
};
const lu = (await api('/api/automatismes/banc-main')).json;
ok(forme(page1) === forme(lu), 'même fichier, aux identifiants et positions de nœuds près');
if (forme(page1) !== forme(lu)) console.log('     page :', forme(page1), '\n     main :', forme(lu));
const dec = async (c) => (await api('/api/simuler', 'POST', { contenu: c, declencheur: { type: 'evenement', objet: 'bouton', geste: 'appui' } })).json.actions.map(a => `${a.objet}:${a.action}:${a.decision}`).sort().join(',');
const d1 = await dec(page1), d2 = await dec(lu);
ok(d1 === d2 && d1.includes('matter:2:off') && d1.includes('matter:2:toggle'), `mêmes décisions (${d1})`);
const r0 = (await api('/api/automatismes/banc-bouton', 'PUT', page1)).json;
ok(r0.version === null, 'enregistrer sans rien modifier : aucune nouvelle version');

// ── 7. Versions et JSON ─────────────────────────────────────────────────────────────
console.log('— Versions et JSON');
await cliquerTexte('.ant-tabs-tab', 'Versions');
await attendre(() => document.querySelectorAll('.ant-tabs-tabpane-active .ant-table-row').length >= 2, 'versions');
ok((await page.$$('.ant-tabs-tabpane-active .ant-table-row')).length >= 2, 'au moins 2 versions (création, éditeur)');
await cliquerTexte('.ant-tabs-tabpane-active button', 'Comparer à l’enregistré', 1);
await attendre(() => document.querySelector('.ant-modal .monaco-diff-editor'), 'comparaison', 10000);
ok(!!(await page.$('.ant-modal .monaco-diff-editor')), 'comparaison de versions (Monaco, chargé localement)');
await page.screenshot({ path: `${SHOTS}/05-versions.png` });
await page.keyboard.press('Escape'); await sleep(400);

// ── 8. Appareils et lieux ───────────────────────────────────────────────────────────
console.log('— Appareils et lieux');
await page.goto(BASE + '/#/lieux', { waitUntil: 'networkidle2' });
await attendre(() => document.body.innerText.includes('Appareils sans lieu'), 'onglet Lieux');
ok(await page.evaluate(() => document.querySelector('.ant-tabs-tab-active')?.textContent.startsWith('Lieux')), 'ancienne adresse #/lieux : onglet Lieux de la page Appareils');
await cliquerTexte('.ant-card-extra button', 'Étage');
await page.evaluate(() => { const i = [...document.querySelectorAll('.hr-etage input')].find(e => e.value === 'Étage 0'); i.focus(); i.select(); });
await page.keyboard.type('Rez-de-chaussée');
await cliquerTexte('.hr-etage button', 'Cuisine');
await cliquerTexte('.ant-card-extra button', 'Extérieur');
await page.evaluate(() => { const i = [...document.querySelectorAll('input')].find(e => e.value === 'Nouvel espace'); i.focus(); i.select(); });
await page.keyboard.type('Jardin');
await cliquerTexte('button', 'Enregistrer');
await attendre(() => document.body.innerText.includes('Lieux enregistrés'), 'enregistrement des lieux');
const lieux = (await api('/api/lieux')).json;
ok(lieux.etages.length === 1 && lieux.etages[0].id === 'rez-de-chaussee', `étage créé, identifiant tiré du nom (${lieux.etages[0]?.id})`);
ok(lieux.zones.some(z => z.id === 'rez-de-chaussee-cuisine' && z.etage === 'rez-de-chaussee') && lieux.zones.some(z => z.id === 'jardin' && z.genre === 'exterieur'), 'pièce Cuisine à l’étage (rez-de-chaussee-cuisine), Jardin en extérieur');

// Fiche d'un appareil : nom et lieu choisis là, comme à l'ajout d'un appareil dans Home Assistant.
const nom19 = objets.find(o => o.id === 'matter:19')?.nom;
await page.goto(BASE + '/#/appareils?appareil=matter%3A19', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelector('.ant-drawer-open input'), 'fiche de l’appareil');
ok(await page.$eval('.ant-drawer-open input', (e) => e.placeholder) === nom19, `fiche : nom vide, nom de la passerelle en indication (${nom19})`);
await saisir('.ant-drawer-open input', 'Lampe du banc');
await page.evaluate(() => document.querySelector('.ant-drawer-open .ant-select-selector').dispatchEvent(new MouseEvent('mousedown', { bubbles: true })));
await choisirOption('Cuisine');
await cliquerTexte('.ant-drawer-open button', 'Enregistrer');
await attendre(() => document.body.innerText.includes('Appareil enregistré'), 'enregistrement de l’appareil');
let l1 = (await api('/api/lieux')).json;
const o19 = (await api('/api/objets')).json.find(o => o.id === 'matter:19');
ok(l1.affectations['matter:19'] === 'rez-de-chaussee-cuisine' && l1.noms?.['matter:19'] === 'Lampe du banc', 'fiche : lieu et nom enregistrés');
ok(o19.nom === 'Lampe du banc' && o19.nom_source === nom19 && o19.etat.nom === 'Lampe du banc' && o19.etat.etage === 'rez-de-chaussee', 'l’appareil porte son nom choisi et son étage dans le contexte des graphes et programmes');
await page.screenshot({ path: `${SHOTS}/06-fiche-appareil.png` });
// Nouvelle pièce créée depuis la fiche d'un autre appareil.
const autre = objets.find(o => o.id !== 'matter:19' && o.id.startsWith('matter:'));
await page.goto(BASE + `/#/appareils?appareil=${encodeURIComponent(autre.id)}`, { waitUntil: 'networkidle2' });
await attendre((n) => document.querySelector('.ant-drawer-open .ant-drawer-title')?.textContent.includes(n), 'fiche du second appareil', 8000, autre.nom);
await cliquerTexte('.ant-drawer-open button', 'Nouvelle pièce');
await saisir('.ant-drawer-open input[placeholder="Nom de la pièce"]', 'Bureau');
await cliquerTexte('.ant-drawer-open button', 'Enregistrer');
for (let i = 0; i < 40; i++) { l1 = (await api('/api/lieux')).json; if (l1.affectations[autre.id]) break; await sleep(200); }
ok(l1.zones.some(z => z.id === 'rez-de-chaussee-bureau' && z.etage === 'rez-de-chaussee') && l1.affectations[autre.id] === 'rez-de-chaussee-bureau' && l1.noms?.['matter:19'] === 'Lampe du banc',
  `fiche : pièce « Bureau » créée au rez-de-chaussée et ${autre.nom} rangé dedans (${l1.affectations[autre.id]})`);

// Onglet Lieux : un appareil rangé ouvre sa fiche ; recalcul des identifiants (noms et rangements gardés).
await page.goto(BASE + '/#/appareils/lieux', { waitUntil: 'networkidle2' });
await attendre(() => [...document.querySelectorAll('.hr-puce--lien')].some(e => e.textContent.includes('Lampe du banc')), 'appareil dans sa pièce');
await page.screenshot({ path: `${SHOTS}/06-lieux.png`, fullPage: true });
await page.evaluate(() => [...document.querySelectorAll('.hr-puce--lien')].find(e => e.textContent.includes('Lampe du banc')).click());
await attendre(() => document.querySelector('.ant-drawer-open'), 'fiche depuis l’onglet Lieux');
ok(await page.evaluate(() => location.hash === '#/appareils?appareil=matter%3A19'), 'onglet Lieux : clic sur l’appareil → sa fiche');
await page.goto(BASE + '/#/appareils/lieux', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelector('.hr-etage input'), 'onglet Lieux');
await page.evaluate(() => { const i = [...document.querySelectorAll('.hr-etage input')].find(e => e.value === 'Rez-de-chaussée'); i.focus(); i.select(); });
await page.keyboard.type('RDC');
await cliquerTexte('button', 'Recalculer les identifiants');
await attendre(() => [...document.querySelectorAll('.ant-popover li')].some(l => l.textContent.includes('rdc-cuisine')), 'liste des changements');
ok(await page.evaluate(() => [...document.querySelectorAll('.ant-popover li')].some(l => l.textContent.includes('rez-de-chaussee-cuisine') && l.textContent.includes('rdc-cuisine'))), 'recalcul : changements annoncés avant d’appliquer');
await cliquerTexte('.ant-popover button', 'Recalculer');
await cliquerTexte('button', 'Enregistrer');
let l2 = null;
for (let i = 0; i < 40; i++) { l2 = (await api('/api/lieux')).json; if (l2.etages[0]?.id === 'rdc') break; await sleep(200); }
ok(l2.etages[0]?.id === 'rdc' && l2.zones.some(z => z.id === 'rdc-cuisine' && z.etage === 'rdc') && l2.affectations['matter:19'] === 'rdc-cuisine' && l2.affectations[autre.id] === 'rdc-bureau' && l2.noms?.['matter:19'] === 'Lampe du banc' && l2.zones.some(z => z.id === 'jardin'),
  `recalcul enregistré : ${l2.etages[0]?.id}, rdc-cuisine, rdc-bureau, appareils toujours rangés, nom gardé`);
await page.goto(BASE + '/#/objets', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelectorAll('.ant-table-row').length > 5, 'appareils');
ok(await page.evaluate(() => [...document.querySelectorAll('.ant-table-row')].some(r => r.textContent.includes('matter:19') && r.textContent.includes('Lampe du banc') && r.textContent.includes('Cuisine'))), 'liste des appareils (ancienne adresse #/objets) : nom choisi et lieu affichés');
await page.screenshot({ path: `${SHOTS}/07-appareils.png` });

// ── 9. Journal, thème sombre ────────────────────────────────────────────────────────
console.log('— Journal et thème');
await page.goto(BASE + '/#/journal', { waitUntil: 'networkidle2' });
await attendre(() => document.querySelector('.ant-table'), 'journal');
ok(!!(await page.$('.ant-table')), 'page Journal');
await page.click('#socle-rail button.sb-fin'); await sleep(400);
ok((await page.evaluate(() => document.documentElement.dataset.theme)) === 'sombre', 'thème sombre');
await page.goto(BASE + '/#/automatisme/molette-b1-canal1', { waitUntil: 'networkidle2' });
await sleep(2000);
await page.screenshot({ path: `${SHOTS}/08-sombre.png` });
await page.click('#socle-rail button.sb-fin'); await sleep(200);

ok(erreurs.length === 0, `aucune erreur JavaScript${erreurs.length ? ' : ' + erreurs.join(' | ') : ''}`);
await browser.close();
await nettoyer();
console.log(`\n${pass} réussie(s), ${fail} échec(s)`);
process.exit(fail ? 1 : 0);
