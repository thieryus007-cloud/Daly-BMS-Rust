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
// Carte d'un appareil ; un appareil à plusieurs types a une carte par type (data-kind).
const card = (id, kind) => kind ? `.mt-card[data-node="${id}"][data-kind="${kind}"]` : `.mt-card[data-node="${id}"]`;
const state = (id, kind) => txt(`${card(id, kind)} [data-state]`);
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
await waitFor(() => document.querySelectorAll('.mt-card[data-node]').length >= 12, 'cartes');

console.log('— Onglets et compteurs');
ok((await page.$$('.mt-card[data-node]')).length === 13, '13 cartes : 9 appareils à un type + 4 pour le multicapteur');
ok(await page.$eval('.mt-tab[data-tab="light"]', e => e.classList.contains('active')), 'onglet Lampes actif par défaut');
ok((await txt('[data-cnt="light"]')) === '(3)', 'compteur Lampes (3)');
ok((await txt('[data-cnt="plug"]')).includes('1 ✕'), 'compteur Prises signale 1 hors ligne');
ok(await page.$eval('.mt-tab[data-tab="lock"]', e => e.hidden), 'onglet Serrures masqué sans serrure');
ok((await txt('[data-cnt="otbr"]')) === '(3/4)', 'compteur OTBR (3/4)');
ok((await txt('#mt-count')).includes('9/10'), 'en-tête : 9/10 appareils en ligne');
ok((await page.$$eval('.mt-card[data-node="9"]', cs => cs.map(c => c.dataset.kind).sort().join(','))) === 'climate,light,occupancy,switch',
  'multicapteur : une carte Lampe, Bouton, Présence et Température');
await page.screenshot({ path: `${SHOTS}/01-lampes.png`, fullPage: true });

console.log('— Lampes (carte Tile)');
ok((await state(1)) === 'Allumé · 50 %', 'Lampe salon : « Allumé · 50 % »');
ok(await page.$eval(`${card(1)} .tile-icon`, e => e.classList.contains('tap') && !['', '#9e9e9e'].includes(e.style.getPropertyValue('--c').trim())), 'icône commandable et colorée (lampe allumée)');
ok((await page.$(`${card(2)} .tile-icon.tap`)) === null, 'Lampe chambre : icône sans commande (lecture seule)');
ok(await page.$eval(`${card(2)} input[data-cmd="brightness"]`, e => e.disabled), 'Lampe chambre : curseur inactif');
ok((await txt(`${card(2)} .mt-ro`)).includes('Lecture seule'), 'Lampe chambre : mention lecture seule');
ok((await page.$(`${card(2)} input[data-cmd="color_temp"]`)) === null, 'pas de curseur de couleur sans ColorControl');
ok((await state(9, 'light')) === 'Éteint', 'multicapteur : sa LED dans les lampes, éteinte');
await click(`${card(1)} .tile-icon`);
await sleep(150);
ok((await state(1)) === 'Éteint', "affichage immédiat après appui sur l'icône (éteinte)");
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
await waitFor(() => (document.querySelector('.mt-card[data-node="1"] [data-state]') || {}).textContent === 'Allumé · 80 %', 'luminosité confirmée');
ok((await state(1)) === 'Allumé · 80 %', 'la luminosité rallume la lampe : « Allumé · 80 % »');
ok(await page.$eval(`${card(1)} input[data-cmd="brightness"]`, e => !e.classList.contains('off') && e.style.getPropertyValue('--p').startsWith('79')), 'curseur rempli à 80 %');

console.log('— Prises (interrupteur, confirmation avant de couper)');
await tab('plug');
ok(/^Allumé · 5\d\d W$/.test(await state(3)), 'prise : « Allumé · 5xx W »');
ok((await txt(`${card(3)} .rows`)).includes('123,456 kWh'), 'énergie à 3 décimales, comme HA');
ok((await txt(`${card(3)} .rows`)).includes('231 V'), 'tension affichée');
ok(/2,2\d A/.test(await txt(`${card(3)} .rows`)), 'courant au format français');
ok((await state(8)) === 'Indisponible', 'prise cuisine indisponible');
ok((await txt(`${card(8)} .mt-warn`)).includes('délai'), "erreur d'abonnement affichée");
await click(`${card(3)} .ha-switch`);
await sleep(200);
ok(dialogs.some(d => d.includes('Couper la prise') && d.includes('Prise lave-linge')), 'confirmation avant de couper la prise');
posts = await api('/__posts');
ok(posts.some(p => p.path === '/api/v1/matter/nodes/3/command' && p.body.action === 'off'), 'POST arrêt de la prise après confirmation');
await waitFor(() => (document.querySelector('.mt-card[data-node="3"] [data-state]') || {}).textContent.startsWith('Éteint'), 'prise coupée');
ok((await state(3)).startsWith('Éteint'), 'prise affichée éteinte');
await page.screenshot({ path: `${SHOTS}/02-prises.png`, fullPage: true });

console.log('— Boutons');
await tab('switch');
ok((await page.$$(`${card(4)} .sw-key`)).length === 3, '3 touches sur la télécommande');
ok((await page.$$(`${card(9, 'switch')} .sw-key`)).length === 1, 'multicapteur : 1 bouton');
await api('/__press?node=4&ep=2&event=multi_press_complete&presses=2');
await waitFor(() => document.querySelector('.mt-card[data-node="4"] .sw-key.flash'), 'touche en surbrillance');
ok((await page.$$(`${card(4)} .sw-key.flash`)).length === 1, 'touche 2 en surbrillance après appui');
ok((await txt(`${card(4)} .sw-key.flash`)).includes('×2'), 'appui double affiché');
ok((await txt('#mt-events')).includes('Télécommande'), 'appui listé dans « Derniers appuis »');
ok((await page.$$(`${card(10)} .sw-key`)).length === 3, 'molette : 3 canaux, pas 9 touches');
ok((await txt(`${card(10)} .ha-heading`)).includes('molette · 3 canaux'), 'molette : sous-titre');
await api('/__press?node=10&ep=4&event=initial_press');
await api('/__press?node=10&ep=4&event=multi_press_complete&presses=3');
await waitFor(() => document.querySelector('.mt-card[data-node="10"] .sw-key.flash'), 'canal de la molette en surbrillance');
const wk = await txt(`${card(10)} .sw-key.flash`);
ok(wk.includes('Canal 2') && wk.includes('Molette ↻ 3 crans'), 'molette : canal 2, « Molette ↻ 3 crans »');
const evs = await txt('#mt-events');
ok(evs.includes('Canal 2') && evs.includes('Molette ↻ 3 crans') && !evs.includes('Molette ↻…'), 'derniers appuis : molette par canal, fin de geste seulement');
await page.screenshot({ path: `${SHOTS}/03-boutons.png`, fullPage: true });

console.log('— Présence, température, contacts');
await tab('occupancy');
ok((await state(5)) === 'Détecté', 'présence détectée');
ok((await txt(`${card(5)} .rows`)).includes('36 lx'), 'luminosité en lux');
ok((await page.$(`${card(5)} .mt-ro`)) === null, 'capteur : pas de mention lecture seule');
ok((await state(9, 'occupancy')) === 'Non détecté' && (await txt(`${card(9, 'occupancy')} .rows`)).includes('980 lx'), 'multicapteur : présence et luminosité');
await page.screenshot({ path: `${SHOTS}/04-presence.png`, fullPage: true });
await tab('climate');
ok((await txt(`${card(6)} [data-temp]`)) === '21,3', 'température 21,3 °C (virgule)');
ok((await txt(`${card(6)} .rows`)).includes('46 %'), 'humidité affichée');
ok((await txt(`${card(9, 'climate')} [data-temp]`)) === '17,8', 'multicapteur : température');
ok(!(await txt(`${card(9, 'climate')} .rows`)).includes('Luminosité'), 'multicapteur : luminosité pas répétée dans la carte température');
await page.screenshot({ path: `${SHOTS}/05-temperature.png`, fullPage: true });
await tab('contact');
ok((await state(7)) === 'Ouvert', 'porte ouverte');

console.log('— Fenêtre de détail : lampe (curseur, roue, blancs, favoris), historique, activité');
await tab('light');
const mi = () => page.$eval('#mi', d => d.open);
const lastPosts = async n0 => (await api('/__posts')).slice(n0);
await click(`${card(1)} .tile-info`);
await waitFor(() => document.getElementById('mi').open, 'fenêtre ouverte');
ok(await mi(), 'clic sur la carte : fenêtre de détail ouverte');
ok((await txt('#mi-title')) === 'Lampe salon', 'titre : nom de la lampe');
ok((await txt('#mi-big')) === '80 %', 'luminosité en grand : 80 %');
ok((await page.$$('#mi-ctl .mi-modes button')).length === 4, 'barre : marche/arrêt, luminosité, couleur, blancs');
ok((await page.$$('#mi-ctl .fav')).length === 8, '8 favoris : 4 blancs, 4 couleurs');
await waitFor(() => document.querySelector('#mi-hist .tl'), 'frise');
ok((await txt('#mi-hist .tl')).includes('Allumé') && (await txt('#mi-hist .tl')).includes('Éteint'), 'historique : frise Allumé / Éteint');
ok((await page.$$('#mi-hist .axis .tk')).length >= 4, "historique : axe des heures");
ok((await txt('#mi-log')).includes("Aujourd'hui ·") && (await txt('#mi-log')).includes('Éteint'), 'activité groupée par jour');
ok((await txt('#mi-sub')).startsWith('Il y a'), `dernier changement en temps relatif (${await txt('#mi-sub')})`);
await page.screenshot({ path: `${SHOTS}/11-detail-lampe.png` });
let n0 = (await api('/__posts')).length;
const sl = await (await page.$('#mi-ctl [data-mi-sl="brightness"]')).boundingBox();
await page.mouse.move(sl.x + sl.width / 2, sl.y + sl.height * 0.8);
await page.mouse.down();
await page.mouse.move(sl.x + sl.width / 2, sl.y + sl.height * 0.5, { steps: 4 });
ok((await txt('#mi-big')) === '50 %', 'pendant le glissement : valeur affichée en direct (50 %)');
await page.mouse.move(sl.x + sl.width / 2, sl.y + sl.height * 0.7, { steps: 2 });
await page.mouse.up();
await sleep(300);
let got = await lastPosts(n0);
ok(got.length === 1 && got[0].body.action === 'brightness' && got[0].body.value === 30, 'glisser le curseur : une seule commande, luminosité 30 %');
await click('#mi-ctl [data-mi-view="color"]');
await sleep(150);
ok((await page.$('#mi-ctl [data-mi-wheel] canvas')) !== null, 'roue des couleurs affichée');
ok(await page.$eval('#mi-ctl [data-mi-view="color"]', b => b.classList.contains('sel')), 'bouton couleur sélectionné');
await page.screenshot({ path: `${SHOTS}/12-detail-roue.png` });
n0 = (await api('/__posts')).length;
const wh = await (await page.$('#mi-ctl [data-mi-wheel]')).boundingBox();
await page.mouse.click(wh.x + wh.width / 2 + wh.width / 2 * 0.98, wh.y + wh.height / 2);
await sleep(300);
got = await lastPosts(n0);
const red = got.find(q => q.body.action === 'color');
ok(red && (red.body.hue <= 1 || red.body.hue >= 359) && Math.abs(red.body.saturation - 98) <= 1, `roue : rouge envoyé (teinte ${red?.body.hue}, saturation ${red?.body.saturation})`);
ok(!got.some(q => q.body.action === 'on'), 'lampe déjà allumée : pas de commande de mise en marche');
await waitFor(() => (document.querySelector('.mt-card[data-node="1"] .rows') || {}).textContent?.includes('Couleur'), 'ligne couleur');
ok((await txt(`${card(1)} .rows`)).includes('Couleur'), 'carte : ligne « Couleur » avec sa pastille');
n0 = (await api('/__posts')).length;
await click('#mi-ctl .fav[data-mi-h]');
await sleep(300);
got = await lastPosts(n0);
ok(got.some(q => q.body.action === 'color' && q.body.hue === 219 && q.body.saturation === 50), 'favori bleu de HA : teinte 219, saturation 50');
await click('#mi-ctl [data-mi-view="ct"]');
await sleep(150);
ok((await page.$('#mi-ctl .vslider.ct')) !== null, 'curseur des blancs affiché');
n0 = (await api('/__posts')).length;
await click('#mi-ctl .fav[data-mi-k]');
await sleep(300);
got = await lastPosts(n0);
ok(got.some(q => q.body.action === 'color_temp' && q.body.value === 2203), 'favori blanc chaud : 2203 K (bas de la plage)');
await click('#mi-ctl .mi-modes [data-mi-act="toggle"]');
await waitFor(() => document.getElementById('mi-big').textContent === 'Éteint', 'éteinte');
ok((await txt('#mi-big')) === 'Éteint', 'bouton marche/arrêt : « Éteint »');
await sleep(600);
n0 = (await api('/__posts')).length;
const favs = await page.$$('#mi-ctl .fav[data-mi-k]');
await center(favs[3]); await favs[3].click();
await sleep(500);
got = await lastPosts(n0);
ok(got.length === 2 && got[0].body.action === 'color_temp' && got[0].body.value === 4000 && got[1].body.action === 'on', 'lampe éteinte : le favori envoie la couleur puis allume (comme HA)');
await click('#mi-range [data-mi-range="72"]');
await waitFor(() => document.querySelector('#mi-range .sel')?.textContent === '3 jours' && document.querySelector('#mi-log')?.textContent.includes('Hier'), 'plage 3 jours');
ok((await txt('#mi-log')).includes('Hier ·'), 'plage 3 jours : activité d’hier');
await page.keyboard.press('Escape');
await sleep(150);
ok(!(await mi()), 'Échap ferme la fenêtre');

await click(`${card(2)} .tile-info`);
await sleep(300);
ok((await page.$$('#mi-ctl .mi-modes button')).length === 1 && (await page.$('#mi-ctl .mi-ctl.ro')) !== null, 'lampe en lecture seule : commandes inactives, pas de couleur');
ok((await txt('#mi-ctl')).includes('Lecture seule'), 'lampe en lecture seule : mention');
await page.mouse.click(5, 5);
await sleep(150);
ok(!(await mi()), 'clic hors de la fenêtre : fermée');

await tab('plug');
await click(`${card(3)} .tile-info`);
await waitFor(() => document.querySelector('#mi-hist .chart'), 'graphique puissance');
ok((await page.$('#mi-ctl .vswitch')) !== null && (await txt('#mi-big')) === 'Éteint', 'prise : grand interrupteur, « Éteint »');
ok((await txt('#mi-hist')).includes('Puissance'), 'prise : graphique de puissance');
n0 = (await api('/__posts')).length;
await click('#mi-ctl .vswitch');
await sleep(300);
got = await lastPosts(n0);
ok(got.length === 1 && got[0].body.action === 'on', 'prise : mise en marche depuis la fenêtre (sans confirmation)');
await page.keyboard.press('Escape');

await tab('climate');
await click(`${card(6)} .ent-info`);
await waitFor(() => document.querySelectorAll('#mi-hist .chart').length >= 3, 'graphiques climat');
ok((await txt('#mi-big')) === '21,3 °C', 'climat : 21,3 °C en grand');
ok((await page.$$('#mi-hist .chart')).length === 3, 'climat : 3 graphiques (température, humidité, pression)');
const plot = await (await page.$('#mi-hist .ch-plot')).boundingBox();
await page.mouse.move(plot.x + plot.width * 0.5, plot.y + plot.height / 2);
await sleep(100);
ok(/°C · .*\d\d:\d\d/.test(await txt('#mi-hist .chart [data-cur]')), 'survol du graphique : valeur et heure');
await page.screenshot({ path: `${SHOTS}/13-detail-climat.png` });
await page.keyboard.press('Escape');

await tab('switch');
await click(`${card(4)} .ha-heading span`);
await waitFor(() => document.querySelector('#mi-log .lg'), 'activité bouton');
ok((await txt('#mi-log')).includes('Touche 2 · Appui court'), 'bouton : appuis dans l’activité (Touche 2)');
ok((await txt('#mi-big')).includes('Appui multiple'), 'bouton : dernier appui en grand');
await page.keyboard.press('Escape');
await click(`${card(10)} .ha-heading span`);
await waitFor(() => document.querySelector('#mi-log .lg'), 'activité molette');
const wlog = await txt('#mi-log');
ok(wlog.includes('Canal 1 · Molette ↺ 3 crans') && wlog.includes('Canal 3 · Appui long') && !wlog.includes('2 crans…'), 'molette : activité par canal, fin de geste seulement');
ok((await txt('#mi-big')).includes('Molette ↻ 3 crans'), 'molette : dernier geste en grand');
await page.keyboard.press('Escape');

await tab('contact');
await click(`${card(7)} .tile-info`);
await waitFor(() => document.querySelector('#mi-hist .tl'), 'frise contact');
ok((await txt('#mi-hist .tl')).includes('Indisponible'), 'contact : coupure de liaison dans la frise');
ok((await txt('#mi-log')).includes('Indisponible') && (await txt('#mi-log')).includes('Ouvert'), 'contact : activité ouvert / indisponible');
await page.evaluate(() => { document.documentElement.classList.add('dark'); document.documentElement.dataset.theme = 'dark'; });
await sleep(200);
await page.screenshot({ path: `${SHOTS}/14-detail-sombre.png` });
await page.evaluate(() => { document.documentElement.classList.remove('dark'); delete document.documentElement.dataset.theme; });
await page.keyboard.press('Escape');

console.log('— Mise en service');
await tab('commission');
await click('#cm-go');
await sleep(100);
ok((await txt('#cm-msg')).includes('Code manquant'), 'code vide refusé');
await page.type('#cm-code', 'MT:BAD');
await click('#cm-go');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Échec'), 'refus code invalide');
ok((await txt('#cm-msg')).includes("code d'appairage invalide"), 'code invalide : message de la passerelle');
ok((await txt('#gw-rows')).includes('mise en service activée (hci1)'), 'Bluetooth de la passerelle affiché');
await page.$eval('#cm-code', e => { e.value = ''; });
await page.type('#cm-code', 'MT:FAUX-CODE-DE-TEST');
await page.type('#cm-label', 'Prise bureau');
await click('#cm-go');
ok(await page.$eval('#cm-go', e => e.disabled), 'bouton désactivé pendant la mise en service');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes("Étape 1 sur 8 : Recherche de l'appareil"), 'étape 1 sur 8 : recherche');
ok((await page.$$eval('#cm-steps .st li', l => l.map(e => e.className).join(' '))) === 'running' + ' pending'.repeat(7), 'huit étapes : la première en cours, les autres à faire');
await page.screenshot({ path: `${SHOTS}/16-mise-en-service-etape.png` });
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Étape 3 sur 8'), 'étape 3 sur 8 : connexion et code');
ok(/\(\d+ s\)/.test(await txt('#cm-msg')), 'durée écoulée affichée');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Mis en service'), 'mise en service');
ok((await txt('#cm-msg')).includes('nœud 11 (Bluetooth → Thread), commandes activées'), 'résultat : nœud 11, Bluetooth, commandes activées');
ok(!(await page.$eval('#cm-go', e => e.disabled)), 'bouton réactivé');
await waitFor(() => document.querySelectorAll('#cm-steps .done').length === 8, 'huit étapes faites');
ok((await page.$$('#cm-steps .done')).length === 8 && !(await page.$('#cm-steps .cm-advice')), 'réussite : huit étapes faites, aucun conseil');
ok((await txt('#cm-steps h4')).includes('réussie'), 'réussite annoncée au-dessus des étapes');
ok((await page.$eval('#cm-code', e => e.value)) === '', 'code effacé du champ');
ok(await page.evaluate(() => localStorage.length === 0 || !Object.values(localStorage).some(v => v.includes('FAUX'))), 'code jamais stocké dans le navigateur');
await waitFor(() => document.querySelector('.mt-card[data-node="11"]'), 'nouvelle carte');
ok((await txt('#cm-nodes')).includes('Prise bureau'), 'nouvel appareil dans la liste');
ok((await txt('#cm-nodes')).includes('Lampe, Bouton, Présence, Climat'), 'liste : types du multicapteur');
await waitFor(() => document.querySelector('#gw-rows').textContent.includes('activées pour 4'), 'commandes : nouvel appareil compté');
await page.screenshot({ path: `${SHOTS}/06-mise-en-service.png`, fullPage: true });
// Réponse HTTP « toujours en cours » : le résultat arrive ensuite par l'état de la passerelle.
await page.type('#cm-code', 'MT:LENT');
await click('#cm-go');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('Étape 1 sur 6'), 'réponse « toujours en cours » : étape affichée');
ok(await page.$eval('#cm-go', e => e.disabled), 'bouton toujours désactivé');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('nœud 12 (réseau IP)'), 'résultat publié ensuite', 15000);
ok(!(await txt('#cm-msg')).includes('commandes activées'), 'par IP : commandes non activées d\'office');
ok(!(await page.$eval('#cm-go', e => e.disabled)), 'bouton réactivé après le résultat');
ok((await page.$$('#cm-steps .done')).length === 6, 'par IP : six étapes, sans celles du Bluetooth');
// Appareil jamais visible sur le réseau : second essai, puis conseil de remise à zéro.
await page.type('#cm-code', 'MT:ANNONCE');
await click('#cm-go');
await waitFor(() => /second essai/.test(document.querySelector('#cm-steps h4')?.textContent || ''), 'second essai');
ok((await txt('#cm-steps .nt')).includes('Premier essai arrêté'), 'second essai : arrêt du premier rappelé');
await waitFor(() => document.querySelector('#cm-msg').textContent.includes('voir ci-dessous'), 'échec expliqué');
ok((await txt('#cm-msg')) === 'Échec : voir ci-dessous.', 'échec : le message renvoie aux étapes');
ok((await page.$$('#cm-steps .done')).length === 6 && (await txt('#cm-steps .failed')).includes('jamais visible'), 'échec : six étapes faites, la septième en échec avec sa cause');
ok((await txt('#cm-steps .cm-advice li')).startsWith("Remettre l'appareil à zéro"), 'premier conseil : remise à zéro');
ok((await txt('#cm-steps details')).includes('CASE session'), 'message technique dans le détail');
await page.$eval('#cm-steps', e => e.scrollIntoView({ block: 'center' }));
await page.screenshot({ path: `${SHOTS}/17-mise-en-service-echec.png` });
// La dernière mise en service reste affichée après un rechargement de la page.
await page.reload({ waitUntil: 'domcontentloaded' });
await waitFor(() => document.querySelector('#cm-steps .failed'), 'dernière mise en service après rechargement');
ok((await txt('#cm-steps h4')).startsWith('Dernière mise en service : échouée'), 'rechargement : dernière mise en service affichée');
await page.$eval('#cm-code', e => { e.value = ''; });
await page.type('#cm-code', 'MT:RIEN');
await click('#cm-go');
await waitFor(() => document.querySelector('#cm-steps .failed')?.textContent.includes('aucune annonce') || document.querySelector('#cm-steps .failed')?.textContent.includes('Aucune annonce'), 'aucune annonce');
ok((await txt('#cm-steps .cm-advice')).includes('ouvrir le partage'), 'aucune annonce : le partage est proposé avant la remise à zéro');

console.log('— Réseau Matter');
await tab('network');
ok((await txt('#nw-summary')).includes('42'), 'partition affichée');
ok((await page.$$('#nw-routers .rt-card')).length >= 5, 'routeurs : 3 OTBR + 3 appareils routeurs');
const salon = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('Lampe salon'))?.textContent || '');
ok(salon.includes('Détecteur couloir') && salon.includes('Porte entrée'), 'enfants rattachés à Lampe salon');
const otbr3 = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('otbr-3'))?.textContent || '');
ok(otbr3.includes('Station météo') === false, 'Station météo pas rattachée à otbr-3');
const chambre = await page.$$eval('#nw-routers .rt-card', cs => cs.find(c => c.textContent.includes('Lampe chambre'))?.textContent || '');
ok(chambre.includes('Station météo') && chambre.includes('Multicapteur entrée'), 'Station météo et multicapteur rattachés à Lampe chambre');
ok((await txt('#nw-nodes')).includes('LQI 1'), 'lien faible affiché (LQI 1)');
await click('#nw-nodes [data-ping="1"]');
await waitFor(() => document.querySelector('#nw-nodes [data-ping="1"] + .ping-res')?.textContent.includes('4/4'), 'ping lampe');
ok((await txt('#nw-nodes [data-ping="1"] + .ping-res')) === '4/4 · 53 ms', 'ping : réponses et temps moyen (4/4 · 53 ms)');
ok(await page.$eval('#nw-nodes [data-ping="1"] + .ping-res', e => e.classList.contains('q-good') && e.title.startsWith('fd00:db8:2::1 — min 41,2 / max 68,9 ms')), 'ping : vert, adresse et min/max au survol');
await click('#nw-nodes [data-ping="5"]');
ok((await txt('#nw-nodes [data-ping="5"] + .ping-res')) === 'en cours…' && await page.$eval('#nw-nodes [data-ping="5"]', b => b.disabled), 'ping en cours : bouton désactivé');
await waitFor(() => document.querySelector('#nw-nodes [data-ping="5"] + .ping-res')?.textContent.includes('aucune réponse'), 'ping endormi');
ok(await page.$eval('#nw-nodes [data-ping="5"] + .ping-res', e => e.classList.contains('q-bad') && e.textContent === '0/4 · aucune réponse'), 'ping appareil endormi : 0/4, en rouge');
await sleep(3300);
ok((await txt('#nw-nodes [data-ping="1"] + .ping-res')) === '4/4 · 53 ms', 'résultat du ping gardé après rafraîchissement');
posts = await api('/__posts');
ok(posts.some(p => p.path === '/api/v1/matter/nodes/1/ping') && posts.some(p => p.path === '/api/v1/matter/nodes/5/ping'), 'POST ping relayés');
await page.screenshot({ path: `${SHOTS}/07-reseau.png`, fullPage: true });

console.log('— OTBR');
await tab('otbr');
ok((await txt('#ob-banner')).includes('otbr-1'), 'bandeau OTBR hors ligne (otbr-1)');
ok((await page.$$('#ob-grid .mt-card')).length === 4, '4 cartes OTBR');
ok((await page.$$eval('#ob-grid [data-state]', cs => cs.filter(c => c.textContent === 'Routeur').length)) === 3, '3 OTBR routeurs');
ok((await page.evaluate(() => location.hash)) === '#otbr', 'adresse #otbr');
await page.screenshot({ path: `${SHOTS}/08-otbr.png`, fullPage: true });

console.log('— Renommer, retirer');
await tab('light');
await page.$eval(`${card(1)} details`, d => { d.open = true; });
await page.$eval(`${card(1)} input[data-f="label"]`, e => { e.value = ''; });
await page.type(`${card(1)} input[data-f="label"]`, 'Lampe séjour');
await click(`${card(1)} button[data-act="label"]`);
await waitFor(() => document.querySelector('.mt-card[data-node="1"] .tile-info .primary').textContent === 'Lampe séjour', 'nouveau nom');
ok((await txt(`${card(1)} .tile-info .primary`)) === 'Lampe séjour', 'carte renommée');
ok(await page.$eval(`${card(1)} details`, d => d.open), 'volet technique resté ouvert après rafraîchissement');
// Renommer depuis l'en-tête de la fenêtre de détail.
await click(`${card(1)} .tile-info`);
await waitFor(() => document.getElementById('mi').open, 'fenêtre ouverte');
await click('#mi [data-mi="rename"]');
ok(await page.$eval('#mi-ren', e => !e.hidden) && await page.$eval('#mi-title', e => e.hidden), 'fenêtre : champ de nom à la place du titre');
ok((await page.$eval('#mi-ren-in', e => e.value)) === 'Lampe séjour', 'champ prérempli avec le nom actuel');
await page.$eval('#mi-ren-in', e => { e.value = ''; });
await page.type('#mi-ren-in', 'Lampe salon');
await page.screenshot({ path: `${SHOTS}/17-renommer.png` });
await page.keyboard.press('Enter');
await waitFor(() => document.getElementById('mi-title').textContent === 'Lampe salon' && !document.getElementById('mi-title').hidden, 'titre renommé');
ok((await txt('#mi-msg')) === 'Renommé : Lampe salon', 'fenêtre : confirmation du nouveau nom');
ok((await txt(`${card(1)} .tile-info .primary`)) === 'Lampe salon', 'carte renommée depuis la fenêtre');
ok((await api('/__posts')).some(p => p.path === '/api/v1/matter/nodes/1/label' && p.body.label === 'Lampe salon'), 'POST renommage depuis la fenêtre');
await click('#mi [data-mi="rename"]');
await page.keyboard.press('Escape');
await sleep(150);
ok(await mi() && await page.$eval('#mi-ren', e => e.hidden) && (await txt('#mi-title')) === 'Lampe salon', 'Échap : renommage annulé, fenêtre restée ouverte');
await page.keyboard.press('Escape');
await sleep(150);
ok(!(await mi()), 'Échap ensuite : fenêtre fermée');
await page.$eval(`${card(2)} details`, d => { d.open = true; });
await click(`${card(2)} button[data-act="remove"]`);
await waitFor(() => !document.querySelector('.mt-card[data-node="2"]'), 'carte retirée');
ok(dialogs.some(d => d.includes('Lampe chambre') && d.includes('Home Assistant')), 'confirmation avant retrait');
posts = await api('/__posts');
ok(posts.some(p => p.path === '/api/v1/matter/nodes/2/remove' && p.body.confirm === true && p.body.force === false), 'POST retrait confirmé, sans oubli forcé');
ok(!(await page.$(card(2))), 'carte disparue');
ok(posts.every(p => p.path.startsWith('/api/v1/matter/')), 'écritures limitées à /api/v1/matter/');

console.log('— Passerelle hors ligne, adresse, thème sombre, petit écran');
await api('/__gateway?status=offline');
await waitFor(() => document.querySelector('#mt-gw-banner').textContent.includes('hors ligne'), 'bandeau passerelle');
ok((await txt('#mt-gw-banner')).includes('hors ligne'), 'bandeau passerelle hors ligne');
await page.goto(BASE + '/dashboard/matter?recharge=1#reseau', { waitUntil: 'domcontentloaded' });
await sleep(500);
ok(await page.$eval('.mt-tab[data-tab="network"]', e => e.classList.contains('active')), 'ouverture directe sur #reseau');
await tab('light');
await page.evaluate(() => { document.documentElement.classList.add('dark'); document.documentElement.dataset.theme = 'dark'; });
await sleep(400);
await page.screenshot({ path: `${SHOTS}/09-sombre.png`, fullPage: true });
await page.evaluate(() => { document.documentElement.classList.remove('dark'); delete document.documentElement.dataset.theme; });
await page.setViewport({ width: 390, height: 844 });
for (const name of await page.$$eval('.mt-tab:not([hidden])', l => l.map(e => e.dataset.tab))) {
  await tab(name);
  const w = await page.evaluate(() => document.documentElement.scrollWidth);
  ok(w <= 390, `téléphone (390 px) : onglet ${name} sans débordement (${w} px)`);
}
await tab('light');
await page.setViewport({ width: 420, height: 900 });
await sleep(400);
const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
ok(overflow <= 2, `pas de débordement horizontal en 420 px (${overflow} px)`);
await page.screenshot({ path: `${SHOTS}/10-mobile.png`, fullPage: true });
await click(`${card(1)} .tile-info`);
await sleep(400);
ok(await page.$eval('#mi', d => Math.abs(d.getBoundingClientRect().width - window.innerWidth) <= 1), 'petit écran : fenêtre de détail plein écran');
await page.screenshot({ path: `${SHOTS}/15-detail-mobile.png` });
await page.keyboard.press('Escape');

ok(consoleErrors.length === 0, 'aucune erreur JavaScript' + (consoleErrors.length ? ' : ' + consoleErrors.join(' | ') : ''));
await browser.close();
console.log(`\n${pass} OK, ${fail} échec(s)`);
process.exit(fail ? 1 : 0);
