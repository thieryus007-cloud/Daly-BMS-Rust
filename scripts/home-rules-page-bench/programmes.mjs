// Parcours de l'éditeur graphique des programmes (F14, /programmes) dans Chrome sans écran,
// contre une INSTANCE D'ESSAI du service (voir README.md). Travaille sur une copie
// `banc-programme` (en observation) du programme `bouilloire-programme` de l'instance, la
// supprime avant et après. Refuse le port 8092 du service en place.
import puppeteer from 'puppeteer-core';
import { deepStrictEqual } from 'node:assert';

const BASE = process.env.BASE || 'http://192.168.1.141:8093';
if (/:8092\b/.test(BASE)) {
  console.error('Refus : 8092 est le service en place. Le banc écrit (banc-programme) : instance d’essai seulement.');
  process.exit(2);
}
const SHOTS = process.argv[2] || '.';
const SOURCE = process.env.SOURCE || 'bouilloire-programme';
const ID = 'banc-programme';
let pass = 0, fail = 0;
const ok = (cond, what) => { if (cond) { pass++; console.log('  OK  ', what); } else { fail++; console.log('  ÉCHEC', what); } };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const api = async (path, method = 'GET', body) => {
  const r = await fetch(BASE + path, { method, headers: body ? { 'content-type': 'application/json' } : {}, body: body ? JSON.stringify(body) : undefined });
  const t = await r.text();
  return { status: r.status, json: t ? JSON.parse(t) : null };
};
const egal = (a, b) => { try { deepStrictEqual(a, b); return true; } catch { return false; } };
const sansPositions = (p) => {
  const q = structuredClone(p);
  for (const b of Object.values(q.blocks)) delete b.position;
  return q;
};

async function nettoyer() {
  const l = await api('/api/automatismes');
  for (const a of l.json.automatismes) if (a.id.startsWith('banc-')) await api(`/api/automatismes/${a.id}`, 'DELETE');
}

// ── Préparation ────────────────────────────────────────────────────────────────────
await nettoyer();
const src = await api(`/api/automatismes/${SOURCE}`);
if (src.status !== 200 || !src.json.programme) { console.error(`programme ${SOURCE} absent de l'instance`); process.exit(2); }
/** Copie avec de nouveaux UUID de blocs et de liens (un bloc n'appartient qu'à un programme). */
function renouveler(p) {
  const q = structuredClone(p);
  const nouveaux = new Map(Object.keys(q.blocks).map(u => [u, crypto.randomUUID()]));
  q.blocks = Object.fromEntries(Object.entries(q.blocks).map(([u, b]) => [nouveaux.get(u), b]));
  q.links = Object.fromEntries(Object.values(q.links).map(l => {
    const id = crypto.randomUUID();
    return [id, { ...('id' in l ? { id } : {}), ...l, ...('id' in l ? { id } : {}), sourceBlockUuid: nouveaux.get(l.sourceBlockUuid), targetBlockUuid: nouveaux.get(l.targetBlockUuid) }];
  }));
  return q;
}
const original = {
  santuario: { ...src.json.santuario, id: ID, nom: 'Banc programme', etat: 'observation' },
  programme: renouveler(src.json.programme),
};
const cree = await api(`/api/automatismes/${ID}`, 'PUT', original);
ok(cree.status === 200 && cree.json.erreur_chargement == null, `copie ${ID} enregistrée (${cree.status}, version ${cree.json?.version})`);
const nbBlocs = Object.keys(original.programme.blocks).length;
const nbLiens = Object.keys(original.programme.links).length;

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless: true, args: ['--no-first-run', '--no-default-browser-check'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1500, height: 950 });
const erreurs = [];
const externes = new Set();
page.on('console', m => { if (m.type() === 'error' && !/Cross-Origin-Opener-Policy|Failed to load resource/.test(m.text())) erreurs.push(m.text().slice(0, 300)); });
page.on('pageerror', e => erreurs.push('pageerror: ' + e.message));
page.on('request', r => { const u = r.url(); if (!u.startsWith(BASE) && !u.startsWith('data:')) externes.add(u); });

async function attendre(fn, what, timeout = 8000, ...args) {
  try { await page.waitForFunction(fn, { timeout }, ...args); return true; } catch { console.log('     (attente expirée : ' + what + ')'); return false; }
}
const nbNoeuds = () => page.evaluate(() => document.querySelectorAll('.svelte-flow__node').length);
const nbAretes = () => page.evaluate(() => document.querySelectorAll('.svelte-flow__edge').length);
// Notifications : chaque notification apparue est notée une fois (window.__notes), sans
// toucher à celles de la page ; on attend une notification apparue après un repère.
await page.evaluateOnNewDocument(() => {
  window.__notes = [];
  const vues = new WeakSet();
  new MutationObserver(() => {
    for (const e of document.querySelectorAll('[data-sonner-toast]')) {
      const t = e.textContent.trim();
      if (t && !vues.has(e)) { vues.add(e); window.__notes.push(t); }
    }
  }).observe(document, { childList: true, subtree: true, characterData: true });
});
let repere = 0;
async function viderToasts() { repere = await page.evaluate(() => window.__notes.length); }
async function attendreToast(t, timeout = 8000) {
  return attendre((t, r) => window.__notes.slice(r).some(x => x.includes(t)), 'notification ' + t, timeout, t, repere);
}
async function cliquerBouton(t) {
  const fait = await page.evaluate((t) => {
    const b = [...document.querySelectorAll('button, a')].find(e => e.offsetParent !== null && (e.textContent.trim().includes(t) || e.title === t));
    if (!b) return false; b.click(); return true;
  }, t);
  if (!fait) throw new Error('bouton introuvable : ' + t);
  await sleep(300);
}
const boutonActif = (t) => page.evaluate((t) => { const b = [...document.querySelectorAll('button')].find(e => e.offsetParent !== null && e.textContent.trim().includes(t)); return b ? !b.disabled : null; }, t);
const positionsAffichees = () => page.evaluate(() => Object.fromEntries([...document.querySelectorAll('.svelte-flow__node')].map(n => [n.dataset.id, n.style.transform])));

// ── 1. Ouverture ───────────────────────────────────────────────────────────────────
console.log('— Ouverture');
await page.goto(`${BASE}/programmes?id=${ID}`, { waitUntil: 'networkidle2' });
await attendre((n) => document.querySelectorAll('.svelte-flow__node').length === n, 'nœuds', 8000, nbBlocs);
ok(await nbNoeuds() === nbBlocs, `${nbBlocs} blocs dessinés`);
ok(await nbAretes() === nbLiens, `${nbLiens} liens dessinés`);
ok((await page.evaluate(() => document.body.innerText)).includes('Banc programme'), 'nom du programme affiché');
const boites = await page.evaluate(() => [...document.querySelectorAll('.svelte-flow__node')].map(n => { const r = n.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height }; }));
const chevauchements = boites.flatMap((a, i) => boites.slice(i + 1).filter(b => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h)).length;
ok(chevauchements === 0, `disposition en colonnes sans chevauchement (${chevauchements})`);
const visibles = boites.every(b => b.x >= 0 && b.y >= 0 && b.x + b.w <= 1500 && b.y + b.h <= 950);
ok(visibles, 'tout le programme tient dans la page');
await sleep(4500);
const valeurs = await page.evaluate(() => [...document.querySelectorAll('.pin-row-output .pin-value')].filter(e => e.textContent.trim() !== '').length);
ok(valeurs > 0, `valeurs en service affichées (${valeurs} sorties)`);
await page.screenshot({ path: `${SHOTS}/programme-ouvert.png` });

// ── 2. Enregistrer sans modification ──────────────────────────────────────────────
console.log('— Enregistrer sans modification');
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('enregistrée'), 'première version enregistrée (positions ajoutées)');
let lu = (await api(`/api/automatismes/${ID}`)).json;
ok(egal(sansPositions(lu.programme), sansPositions(original.programme)), 'programme identique, positions à part');
ok(Object.values(lu.programme.blocks).every(b => b.position && Number.isInteger(b.position.x)), 'chaque bloc a une position entière');
ok(egal(lu.santuario, original.santuario), 'section santuario inchangée');
const premier = lu;
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('Aucune modification'), 'deuxième enregistrement : pas de nouvelle version');
await page.reload({ waitUntil: 'networkidle2' });
await attendre((n) => document.querySelectorAll('.svelte-flow__node').length === n, 'nœuds', 8000, nbBlocs);
const avant = await positionsAffichees();
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('Aucune modification'), 'après rechargement : toujours identique');

// ── 3. Modifications ───────────────────────────────────────────────────────────────
console.log('— Modifications');
const cible = Object.keys(premier.programme.blocks)[0];
const r = await page.evaluate((id) => { const e = document.querySelector(`.svelte-flow__node[data-id="${id}"] .node-title`); const b = e.getBoundingClientRect(); return { x: b.x + 5, y: b.y + b.height / 2 }; }, cible);
await page.mouse.move(r.x, r.y); await page.mouse.down();
await page.mouse.move(r.x + 60, r.y + 40, { steps: 10 }); await page.mouse.up(); await sleep(300);
const apres = await positionsAffichees();
ok(apres[cible] !== avant[cible] && Object.keys(avant).every(k => k === cible || apres[k] === avant[k]), 'un bloc déplacé, les autres en place');
// Un lien retiré (sélection de l'arête, touche Suppr).
const lienRetire = Object.entries(premier.programme.links)[0];
// Clic sur l'arête elle-même (par son identifiant : au milieu du tracé, une autre arête
// peut passer au même endroit).
const selectionnee = await page.evaluate((id) => {
  const g = document.querySelector(`.svelte-flow__edge[data-id="${id}"]`);
  if (!g) return false;
  g.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  return true;
}, lienRetire[0]);
await sleep(200);
ok(selectionnee && await page.evaluate((id) => document.querySelector(`.svelte-flow__edge[data-id="${id}"]`)?.classList.contains('selected'), lienRetire[0]), 'lien sélectionné');
await page.keyboard.press('Delete'); await sleep(300);
ok(await nbAretes() === nbLiens - 1, 'un lien retiré');
// Un bloc ajouté depuis la palette.
await cliquerBouton('Ajouter un bloc');
await attendre(() => document.querySelector('input[placeholder="Chercher…"]'), 'recherche de bloc');
await page.focus('input[placeholder="Chercher…"]');
await page.keyboard.type('Not'); await sleep(300);
const ajoute = await page.evaluate(() => { const i = [...document.querySelectorAll('[role="menuitem"]')].find(e => e.querySelector('span')?.textContent.trim() === 'Not'); if (!i) return false; i.click(); return true; });
await sleep(400);
ok(ajoute && await nbNoeuds() === nbBlocs + 1, 'bloc « Not » ajouté depuis la palette');
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('enregistrée'), 'version modifiée enregistrée');
lu = (await api(`/api/automatismes/${ID}`)).json;
const lp = lu.programme;
ok(Object.keys(lp.blocks).length === nbBlocs + 1 && Object.values(lp.blocks).some(b => b.name === 'Not' && b.lib === 'core'), 'bloc Not dans le fichier');
ok(!(lienRetire[0] in lp.links) && Object.keys(lp.links).length === nbLiens - 1, 'lien absent du fichier');
const entreeLibre = lp.blocks[lienRetire[1].targetBlockUuid].inputs?.[lienRetire[1].targetBlockPinName];
ok(entreeLibre === undefined, `entrée libérée sans valeur fixe (${JSON.stringify(entreeLibre)})`);
ok(lp.blocks[cible].position.x !== premier.programme.blocks[cible].position.x, 'nouvelle position enregistrée');
ok(Object.values(lp.blocks).every(b => !b.outputs), 'aucune valeur de sortie enregistrée');
const sante = (await api('/api/automatismes')).json.automatismes.find(a => a.id === ID);
ok(sante && sante.charge !== false, `programme rechargé par le service (charge=${sante?.charge})`);
await page.screenshot({ path: `${SHOTS}/programme-modifie.png` });

// ── 4. Versions ────────────────────────────────────────────────────────────────────
console.log('— Versions');
const versions = (await api(`/api/automatismes/${ID}/versions`)).json;
ok(versions.length >= 3, `${versions.length} versions`);
await cliquerBouton('Versions enregistrées');
await attendre(() => [...document.querySelectorAll('[role="menuitem"]')].some(e => /^v\d+/.test(e.textContent.trim())), 'liste des versions');
const vPremiere = versions.find(v => v.id === Math.min(...versions.slice(0, 2).map(v => v.id)));
const ouverte = await page.evaluate((v) => { const i = [...document.querySelectorAll('[role="menuitem"]')].find(e => e.textContent.trim().startsWith(`v${v}`)); if (!i) return false; i.click(); return true; }, vPremiere.id);
await sleep(600);
ok(ouverte && (await page.evaluate(() => document.body.innerText)).includes('lecture seule'), `version ${vPremiere.id} ouverte en lecture seule`);
ok(await nbNoeuds() === nbBlocs, 'dessin de l’ancienne version');
ok(await boutonActif('Enregistrer') === false, 'Enregistrer désactivé en lecture seule');
await page.screenshot({ path: `${SHOTS}/programme-version.png` });
await viderToasts();
await cliquerBouton('Restaurer cette version');
ok(await attendreToast('restaurée'), 'version restaurée');
lu = (await api(`/api/automatismes/${ID}`)).json;
ok(egal(lu.programme, premier.programme), 'programme restauré identique à la première version enregistrée');
ok(await boutonActif('Enregistrer') === true, 'retour à la version en service, modifiable');

// ── 5. Liste des programmes, erreurs ──────────────────────────────────────────────
console.log('— Liste des programmes');
await page.goto(`${BASE}/programmes`, { waitUntil: 'networkidle2' });
await attendre(() => document.body.innerText.includes('Programmes'), 'liste');
const liste = await page.evaluate(() => document.body.innerText);
ok(liste.includes('Banc programme') && liste.includes(ID), 'banc-programme dans la liste des programmes');
await page.goto(`${BASE}/programmes?id=absent-du-banc`, { waitUntil: 'networkidle2' });
await attendre(() => document.body.innerText.includes('indisponible'), 'erreur');
ok((await page.evaluate(() => document.body.innerText)).includes('Programme indisponible'), 'programme inconnu : message d’erreur');

ok(externes.size === 0, `aucune ressource hors de l’instance${externes.size ? ' : ' + [...externes].slice(0, 3).join(', ') : ''}`);
ok(erreurs.length === 0, `aucune erreur JavaScript${erreurs.length ? ' : ' + erreurs.slice(0, 3).join(' | ') : ''}`);

await browser.close();
await nettoyer();
console.log(`\n${pass} OK, ${fail} échec(s)`);
process.exit(fail ? 1 : 0);
