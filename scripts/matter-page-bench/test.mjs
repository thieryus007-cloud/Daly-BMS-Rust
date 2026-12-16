// Parcours de la page Matter dans Chrome sans écran (banc local server.mjs, API simulée).
import puppeteer from 'puppeteer-core';

const BASE = 'http://127.0.0.1:' + (process.env.PORT || 8098);
const SHOTS = process.argv[2] || '.';
let pass = 0, fail = 0;
const ok = (cond, what) => { if (cond) { pass++; console.log('  OK  ', what); } else { fail++; console.log('  ÉCHEC', what); } };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const api = async (path) => (await fetch(BASE + path)).json();

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless: true, args: ['--no-first-run', '--no-default-browser-check'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1440, height: 1000 });
const consoleErrors = [], dialogs = [];
// Ressources de base.html absentes du banc (flux WebSocket des BMS, autres API) et réponses
// d'erreur attendues (code refusé) : journalisées par Chrome, pas des erreurs JavaScript.
page.on('console', m => { if (m.type() === 'error' && !/fonts\.g|jsdelivr|ERR_|Failed to load resource|WebSocket connection/.test(m.text())) consoleErrors.push(m.text()); });
page.on('pageerror', e => consoleErrors.push('pageerror: ' + e.message));
page.on('dialog', async d => { dialogs.push(d.message()); await d.accept(); });

const center = el => el.evaluate(e => e.scrollIntoView({ block: 'center', behavior: 'instant' }));
async function click(sel) { const el = await page.$(sel); if (!el) throw new Error('introuvable : ' + sel); await center(el); await el.click(); }
async function tab(name) { await click(`.mt-tab[data-tab="${name}"]`); await sleep(150); }
const txt = sel => page.$eval(sel, e => e.textContent).catch(() => '');
const card = id => `.mt-card[data-node="${id}"]`;
async function waitFor(fn, what, timeout = 7000) {
  try { await page.waitForFunction(fn, { timeout }); return true; } catch (_) { console.log('     (attente expirée : ' + what + ')'); return false; }
}
async function setRange(sel, value) {
  await page.$eval(sel, (e, v) => {
    e.value = String(v);
    e.dispatchEvent(new Event('input', { bubbles: true }));
    e.dispatchEvent(new Event('change', { bubbles: true }));
  }, value);
}

await api('/__reset');
await page.goto(BASE + '/dashboard/matter', { waitUntil: 'domcontentloaded' });
await waitFor(() => document.querySelectorAll('.mt-card[data-node]').length >= 8, 'cartes');

console.log('— Onglets et compteurs');
ok((await page.$$('.mt-card[data-node]')).length === 8, '8 cartes rendues');
ok(await page.$eval('.mt-tab[data-tab="light"]', e => e.classList.contains('active')), 'onglet Lampes actif par défaut');
ok((await txt('[data-cnt="light"]')) === '(2)', 'compteur Lampes (2)');
ok((await txt('[data-cnt="plug"]')).includes('1 ✕'), 'compteur Prises signale 1 hors ligne');
ok(await page.$eval('.mt-tab[data-tab="lock"]', e => e.hidden), 'onglet Serrures masqué sans serrure');
ok((await txt('[data-cnt="otbr"]')) === '(3/4)', 'compteur OTBR (3/4)');
ok((await txt('#mt-count')).includes('7/8'), 'en-tête : 7/8 appareils en ligne');
await page.screenshot({ path: `${SHOTS}/01-lampes.png`, fullPage: true });

console.log('— Lampes');
ok((await txt(`${card(1)} .lcd-state`)) === 'Allumée', 'Lampe salon allumée');
ok(await page.$eval(`${card(1)} .rk-power`, e => e.classList.contains('lit') && !e.disabled), 'touche marche/arrêt allumée et active');
ok(await page.$eval(`${card(2)} .rk-power`, e => e.disabled), 'Lampe chambre : touche inactive (lecture seule)');
ok((await txt(`${card(2)} .mt-ro`)).includes('Lecture seule'), 'Lampe chambre : mention lecture seule');
ok((await page.$(`${card(2)} input[data-cmd="color_temp"]`)) === null, 'pas de curseur de couleur sans ColorControl');
await click(`${card(1)} .rk-power`);
await sleep(150);
ok((await txt(`${card(1)} .lcd-state`)) === 'Éteinte', 'affichage immédiat après appui (éteinte)');
await waitFor(() => (document.querySelector('.mt-card[data-node="1"] [data-msg]') || {}).textContent?.includes('envoyé'), 'message envoi');
let posts = await api('/__posts');
ok(posts.some(p => p.path === '/api/v1/matter/nodes/1/command' && p.body.action === 'off'), 'POST commande off');
await setRange(`${card(1)} input[data-cmd="brightness"]`, 80);
await sleep(300);
await setRange(`${card(1)} input[data-cmd="color_temp"]`, 3500);
await sleep(300);
posts = await api('/__posts');
ok(posts.some(p => p.body.action === 'brightness' && p.body.value === 80), 'POST luminosité 80 %');
ok(posts.some(p => p.body.action === 'color_temp' && p.body.value === 3500), 'POST couleur 3500 K');
await waitFor(() => (document.querySelector('.mt-card[data-node="1"] [data-out="bri"]') || {}).textContent === '80 %', 'luminosité confirmée');
ok((await txt(`${card(1)} [data-out="bri"]`)) === '80 %', 'luminosité affichée 80 % après confirmation');
ok((await txt(`${card(1)} .lcd-state`)) === 'Allumée', 'la luminosité rallume la lampe');

console.log('— Prises');
await tab('plug');
ok((await txt(`${card(3)} .lcd-big`)).match(/^5\d\dW$/) !== null, 'puissance de la prise affichée en W');
ok((await txt(`${card(3)} .tiles`)).includes('231 V'), 'tension affichée');
ok((await txt(`${card(8)} .mt-badge`)) === 'Hors ligne', 'prise cuisine hors ligne');
ok((await txt(`${card(8)} .mt-warn`)).includes('délai'), "erreur d'abonnement affichée");
await page.screenshot({ path: `${SHOTS}/02-prises.png`, fullPage: true });

console.log('— Boutons');
await tab('switch');
ok((await page.$$(`${card(4)} .sw-key`)).length === 3, '3 touches sur la télécommande');
await api('/__press?node=4&ep=2&event=multi_press_complete&presses=2');
await waitFor(() => document.querySelector('.mt-card[data-node="4"] .sw-key.flash'), 'touche en surbrillance');
ok((await page.$$(`${card(4)} .sw-key.flash`)).length === 1, 'touche 2 en surbrillance après appui');
ok((await txt(`${card(4)} .lcd-cap`)).includes('×2'), 'appui double affiché');
ok((await txt('#mt-events')).includes('Télécommande'), 'appui listé dans « Derniers appuis »');
await page.screenshot({ path: `${SHOTS}/03-boutons.png`, fullPage: true });

console.log('— Présence, température, contacts');
await tab('occupancy');
ok((await txt(`${card(5)} .lcd-state`)) === 'Présence', 'présence détectée');
ok((await txt(`${card(5)} .tiles`)).includes('36'), 'luminosité en lux');
ok((await page.$(`${card(5)} .mt-ro`)) === null, 'capteur : pas de mention lecture seule');
await tab('climate');
ok((await txt(`${card(6)} .lcd-big`)).startsWith('21.3'), 'température 21.3 °C');
ok((await txt(`${card(6)} .tiles`)).includes('46 %'), 'humidité affichée');
await tab('contact');
ok((await txt(`${card(7)} .lcd-state`)) === 'Ouvert', 'porte ouverte');
await page.screenshot({ path: `${SHOTS}/04-contacts.png`, fullPage: true });

console.log('— Mise en service');
await tab('commission');
await click('#cm-go');
await sleep(100);
ok((await txt('#cm-msg')).includes('Code manquant'), 'code vide refusé');
await page.type('#cm-code', 'MT:BAD');
await click('#cm-go');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Échec'), 'refus code invalide');
ok((await txt('#cm-msg')).includes("code d'appairage invalide"), 'code invalide : message de la passerelle');
await page.$eval('#cm-code', e => { e.value = ''; });
await page.type('#cm-code', 'MT:FAUX-CODE-DE-TEST');
await page.type('#cm-label', 'Lampe bureau');
await click('#cm-go');
ok(await page.$eval('#cm-go', e => e.disabled), 'bouton désactivé pendant la mise en service');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Mis en service'), 'mise en service');
ok((await txt('#cm-msg')).includes('nœud 9'), 'mis en service : nœud 9');
ok((await page.$eval('#cm-code', e => e.value)) === '', 'code effacé du champ');
ok(await page.evaluate(() => localStorage.length === 0 || !Object.values(localStorage).some(v => v.includes('FAUX'))), "code jamais stocké dans le navigateur");
await waitFor(() => document.querySelector('.mt-card[data-node="9"]'), 'nouvelle carte');
ok((await txt('#cm-nodes')).includes('Lampe bureau'), 'nouvel appareil dans la liste');
ok((await txt('#gw-rows')).includes('activées pour 1'), 'état des commandes de la passerelle');
await page.screenshot({ path: `${SHOTS}/05-mise-en-service.png`, fullPage: true });

console.log('— Réseau Matter');
await tab('network');
ok((await txt('#nw-summary')).includes('42'), 'partition affichée');
ok((await page.$$('#nw-routers .rt-card')).length >= 5, 'routeurs : 3 OTBR + 3 appareils routeurs');
const salon = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('Lampe salon'))?.textContent || '');
ok(salon.includes('Détecteur couloir') && salon.includes('Porte entrée'), 'enfants rattachés à Lampe salon');
const otbr3 = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('otbr-3'))?.textContent || '');
ok(otbr3.includes('Station météo') === false, 'Station météo pas rattachée à otbr-3');
const chambre = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('Lampe chambre'))?.textContent || '');
ok(chambre.includes('Station météo'), 'Station météo rattachée à Lampe chambre');
ok((await txt('#nw-nodes')).includes('LQI 1'), 'lien faible affiché (LQI 1)');
await page.screenshot({ path: `${SHOTS}/06-reseau.png`, fullPage: true });

console.log('— OTBR');
await tab('otbr');
ok((await txt('#ob-banner')).includes('otbr-1'), 'bandeau OTBR hors ligne (otbr-1)');
ok((await page.$$('#ob-grid .mt-card')).length === 4, '4 cartes OTBR');
ok((await page.$$eval('#ob-grid .lcd-state', cs => cs.filter(c => c.textContent === 'Routeur').length)) === 3, '3 OTBR routeurs');
ok((await page.evaluate(() => location.hash)) === '#otbr', 'adresse #otbr');
await page.screenshot({ path: `${SHOTS}/07-otbr.png`, fullPage: true });

console.log('— Renommer, retirer');
await tab('light');
await page.$eval(`${card(1)} details`, d => { d.open = true; });
await page.$eval(`${card(1)} input[data-f="label"]`, e => { e.value = ''; });
await page.type(`${card(1)} input[data-f="label"]`, 'Lampe séjour');
await click(`${card(1)} button[data-act="label"]`);
await waitFor(() => document.querySelector('.mt-card[data-node="1"] .mt-name').textContent === 'Lampe séjour', 'nouveau nom');
ok((await txt(`${card(1)} .mt-name`)) === 'Lampe séjour', 'carte renommée');
ok(await page.$eval(`${card(1)} details`, d => d.open), 'volet technique resté ouvert après rafraîchissement');
await page.$eval(`${card(2)} details`, d => { d.open = true; });
await click(`${card(2)} button[data-act="remove"]`);
await waitFor(() => !document.querySelector('.mt-card[data-node="2"]'), 'carte retirée');
ok(dialogs.some(d => d.includes('Lampe chambre') && d.includes('Home Assistant')), 'confirmation avant retrait');
posts = await api('/__posts');
ok(posts.some(p => p.path === '/api/v1/matter/nodes/2/remove' && p.body.confirm === true && p.body.force === false), 'POST retrait confirmé, sans oubli forcé');
ok(!(await page.$(card(2))), 'carte disparue');
ok(posts.every(p => p.path.startsWith('/api/v1/matter/')), 'écritures limitées à /api/v1/matter/');

console.log('— Passerelle hors ligne, adresse, petit écran');
await api('/__gateway?status=offline');
await waitFor(() => document.querySelector('#mt-gw-banner').textContent.includes('hors ligne'), 'bandeau passerelle');
ok((await txt('#mt-gw-banner')).includes('hors ligne'), 'bandeau passerelle hors ligne');
await page.goto(BASE + '/dashboard/matter?recharge=1#reseau', { waitUntil: 'domcontentloaded' });
await sleep(500);
ok(await page.$eval('.mt-tab[data-tab="network"]', e => e.classList.contains('active')), 'ouverture directe sur #reseau');
await page.setViewport({ width: 420, height: 900 });
await tab('light');
await sleep(400);
const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
ok(overflow <= 2, `pas de débordement horizontal en 420 px (${overflow} px)`);
await page.screenshot({ path: `${SHOTS}/08-mobile.png`, fullPage: true });

ok(consoleErrors.length === 0, 'aucune erreur JavaScript' + (consoleErrors.length ? ' : ' + consoleErrors.join(' | ') : ''));
await browser.close();
console.log(`\n${pass} OK, ${fail} échec(s)`);
process.exit(fail ? 1 : 0);
