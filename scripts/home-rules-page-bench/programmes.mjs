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
  protocolTimeout: 30000,
  executablePath: process.env.CHROME || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  headless: true, args: ['--no-first-run', '--no-default-browser-check'],
});
const page = await browser.newPage();
await page.setViewport({ width: 1500, height: 950 });
const erreurs = [];
const externes = new Set();
page.on('console', m => { if (m.type() === 'error' && !/Cross-Origin-Opener-Policy|Failed to load resource/.test(m.text())) erreurs.push(m.text().slice(0, 300)); });
page.on('pageerror', e => erreurs.push('pageerror: ' + e.message));
let texteInvite = null;
page.on('dialog', async d => { if (d.type() === 'prompt') await d.accept(texteInvite ?? d.defaultValue()); else await d.accept(); });
page.on('request', r => { const u = r.url(); if (!u.startsWith(BASE) && !u.startsWith('data:') && !u.includes(':8080/api/v1/alerts/etat')) externes.add(u); });   // sauf le compteur d'alarmes du menu commun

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
const vPremiereId = (await api(`/api/automatismes/${ID}/versions`)).json[0].id;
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
await page.keyboard.type('non'); await sleep(300);
const ajoute = await page.evaluate(() => { const i = [...document.querySelectorAll('[role="menuitem"]')].find(e => e.querySelector('span')?.textContent.trim() === 'Non'); if (!i) return false; i.click(); return true; });
await sleep(400);
ok(ajoute && await nbNoeuds() === nbBlocs + 1, 'bloc « Non » (Not) ajouté depuis la palette');
if (!ajoute) { await page.keyboard.press('Escape'); await sleep(300); }
const chevauche = await page.evaluate(() => {
  const r = [...document.querySelectorAll('.svelte-flow__node')].map(n => n.getBoundingClientRect());
  const d = r[r.length - 1];
  return r.slice(0, -1).some(b => d.x < b.x + b.width && b.x < d.x + d.width && d.y < b.y + b.height && b.y < d.y + d.height);
});
ok(!chevauche, 'nouveau bloc posé sur une place libre');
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

// ── 3 bis. Noms en français, valeurs fixes, table de décision ───────────────────────
console.log('— Noms et valeurs fixes');
const titres = await page.evaluate(() => [...document.querySelectorAll('.node-title')].map(e => e.textContent.trim()));
ok(titres.length && titres.every(t => !/^(Entree|DecisionTable|GreaterThan|OnDelayP|OneShotP|Action|And|Not)$/.test(t)), `noms des blocs en français (${[...new Set(titres)].join(', ')})`);
await cliquerBouton('Ajouter un bloc');
await attendre(() => document.querySelector('input[placeholder="Chercher…"]'), 'recherche de bloc');
await page.focus('input[placeholder="Chercher…"]');
await page.keyboard.type('plus grand'); await sleep(300);
const trouves = await page.evaluate(() => [...document.querySelectorAll('[role="menuitem"]')].map(e => e.querySelector('span')?.textContent.trim()));
ok(trouves.includes('Plus grand que') && trouves.includes('Plus grand ou égal'), `palette : recherche en français (${trouves.join(', ')})`);
await page.keyboard.press('Escape'); await sleep(300);
// Une valeur fixe numérique (pas la version d'une table : la changer rend le programme
// invalide, essayé à part), sinon l'âge maximal d'une entrée.
const fixe = await page.evaluate(() => {
  const nom = (e) => e.closest('.pin-row').querySelector('.pin-name').textContent.trim();
  const l = [...document.querySelectorAll('.pin-fixe')].filter(e => nom(e) !== 'version');
  const b = l.find(e => /^-?[\d\s\u202f\u00a0,]+$/.test(e.textContent.trim())) ?? l.find(e => nom(e) === 'age_max_s');
  if (!b) return null;
  const r = { bloc: b.closest('.svelte-flow__node').dataset.id, nom: b.closest('.pin-row').querySelector('.pin-name').textContent.trim(), avant: b.textContent.trim() };
  b.click();
  return r;
});
ok(!!fixe, `valeur fixe numérique trouvée (${fixe?.nom} = ${fixe?.avant})`);
if (fixe) {
  await attendre(() => document.querySelector('.pin-edit'), 'champ de saisie');
  await page.keyboard.down('Control'); await page.keyboard.press('a'); await page.keyboard.up('Control');
  await page.keyboard.type('1234,5'); await page.keyboard.press('Enter'); await sleep(300);
  ok((await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'modification signalée');
  // Saisie refusée : texte dans une broche numérique (une broche sans type l'accepte comme texte).
  const kindFixe = (await api('/api/programmes/blocs')).json
    .find(d => d.name === premier.programme.blocks[fixe.bloc]?.name && d.lib === premier.programme.blocks[fixe.bloc]?.lib)
    ?.inputs.find(i => i.name === fixe.nom)?.kind;
  if (kindFixe === 'number') {
  await page.evaluate((f) => [...document.querySelectorAll(`.svelte-flow__node[data-id="${f.bloc}"] .pin-row`)].find(r => r.querySelector('.pin-name')?.textContent.trim() === f.nom).querySelector('.pin-fixe').click(), fixe);
  await attendre(() => document.querySelector('.pin-edit'), 'champ de saisie');
  const genre = await page.evaluate((f) => f, fixe);
  await page.keyboard.down('Control'); await page.keyboard.press('a'); await page.keyboard.up('Control');
  await page.keyboard.type('abc'); await page.keyboard.press('Enter'); await sleep(200);
  const refus = await page.evaluate(() => !!document.querySelector('.pin-edit.pin-edit-erreur'));
  await page.keyboard.press('Escape'); await sleep(200);
  const desc = (await api('/api/programmes/blocs')).json;
  const blocDesc = desc.find(d => d.name === premier.programme.blocks[fixe.bloc]?.name && d.lib === premier.programme.blocks[fixe.bloc]?.lib);
  const kind = blocDesc?.inputs.find(i => i.name === fixe.nom)?.kind;
  ok(refus, `texte refusé dans une broche numérique (${genre.nom} : ${kind})`);
  } else console.log(`     (broche ${fixe.nom} sans type numérique : refus du texte non essayé)`);
  await viderToasts();
  await cliquerBouton('Enregistrer');
  ok(await attendreToast('enregistrée'), 'valeur fixe enregistrée');
  const v = (await api(`/api/automatismes/${ID}`)).json.programme.blocks[fixe.bloc].inputs?.[fixe.nom];
  ok(v && v.value === 1234.5, `fichier : ${fixe.nom} = ${JSON.stringify(v)}`);
  ok(!(await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'plus de modification signalée après l’enregistrement');
}
const table = Object.entries(premier.programme.blocks).find(([, b]) => b.name === 'DecisionTable');
if (table) {
  // Version de table inexistante : enregistrement refusé, message du service affiché.
  await page.evaluate((u) => [...document.querySelectorAll(`.svelte-flow__node[data-id="${u}"] .pin-row`)].find(r => r.querySelector('.pin-name')?.textContent.trim() === 'version').querySelector('.pin-fixe').click(), table[0]);
  await attendre(() => document.querySelector('.pin-edit'), 'champ de saisie');
  await page.keyboard.down('Control'); await page.keyboard.press('a'); await page.keyboard.up('Control');
  await page.keyboard.type('999999'); await page.keyboard.press('Enter'); await sleep(300);
  await viderToasts();
  await cliquerBouton('Enregistrer');
  ok(await attendreToast('refusé'), 'version de table inexistante : enregistrement refusé');
  ok((await api(`/api/automatismes/${ID}`)).json.programme.blocks[table[0]].inputs.version.value !== 999999, 'fichier inchangé');
  await cliquerBouton('Recharger la version en service (abandonne les modifications)');
  await attendre(() => !document.body.innerText.includes('Modifications non enregistrées'), 'rechargement');
  ok(!(await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'modification abandonnée au rechargement');

  const [uuid, b] = table;
  const nb = (v) => (typeof v === 'string' ? v.split(',').map(x => x.trim()).filter(Boolean).length : 0);
  const lignes = await page.evaluate((u) => {
    const n = document.querySelector(`.svelte-flow__node[data-id="${u}"]`);
    const noms = (sel) => [...n.querySelectorAll(sel + ' .pin-name')].map(e => e.textContent.trim());
    return { in: noms('.pin-row-input').filter(x => /^in\d+$/.test(x)), out: noms('.pin-row-output').filter(x => /^out\d+$/.test(x)), alias: n.querySelectorAll('.pin-alias').length };
  }, uuid);
  const nIn = nb(b.inputs?.entrees?.value), nOut = nb(b.inputs?.sorties?.value);
  ok(lignes.in.length === nIn && lignes.out.length === nOut, `table : ${lignes.in.length} entrées et ${lignes.out.length} sorties numérotées affichées (entrees ${nIn}, sorties ${nOut})`);
  ok(lignes.alias === nIn + nOut, `table : broches nommées d'après entrees et sorties (${lignes.alias})`);
}
await page.screenshot({ path: `${SHOTS}/programme-valeurs.png` });

// ── 3 ter. Objets : lire un composant, commander, choisir dans les listes ───────────
console.log('— Objets');
const catalogueObjets = (await api('/api/objets')).json;
const cibleObjet = catalogueObjets.find(o => o.source === 'matter' && o.commandable && ['prise', 'lampe'].includes(o.genre))
  ?? catalogueObjets.find(o => o.source === 'matter' && ['prise', 'lampe'].includes(o.genre));
ok(!!cibleObjet, `objet commandable dans le catalogue (${cibleObjet?.nom})`);
ok(await page.evaluate(() => !!document.querySelector('aside[aria-label="Objets"]')), 'panneau des objets ouvert');
await page.focus('aside[aria-label="Objets"] input[placeholder^="Chercher"]');
await page.keyboard.type(cibleObjet.nom); await sleep(300);
const deplie = await page.evaluate((nom) => {
  const b = [...document.querySelectorAll('aside[aria-label="Objets"] .objet > button')].find(e => e.textContent.includes(nom));
  if (!b) return false; b.click(); return true;
}, cibleObjet.nom);
await sleep(300);
const composantsVus = await page.evaluate(() => [...document.querySelectorAll('aside[aria-label="Objets"] .objet .ligne-composant span:first-child')].map(e => e.textContent.trim()));
ok(deplie && composantsVus.includes('on') && composantsVus.includes('disponible'), `composants de ${cibleObjet.nom} listés (${composantsVus.length} : ${composantsVus.slice(0, 6).join(', ')}…)`);
const avantObjets = await nbNoeuds();
const cleLue = composantsVus.includes('power_w') ? 'power_w' : 'on';
await page.evaluate((c) => [...document.querySelectorAll('aside[aria-label="Objets"] .objet .ligne-composant')].find(e => e.querySelector('span')?.textContent.trim() === c).click(), cleLue);
await sleep(400);
await page.evaluate(() => [...document.querySelectorAll('aside[aria-label="Objets"] .objet .puce-action')].find(e => e.textContent.trim() === 'allumer').click());
await sleep(400);
ok(await nbNoeuds() === avantObjets + 2, 'lecture et commande ajoutées (2 blocs)');
const roleCree = await page.evaluate(() => [...document.querySelectorAll('aside[aria-label="Objets"] .role b')].map(e => e.textContent.trim()));
// Le bloc ajouté en dernier (commande) : liste des actions sur « action », des composants sur la lecture.
const nouveaux = await page.evaluate(() => [...document.querySelectorAll('.svelte-flow__node')].slice(-2).map(n => n.dataset.id));
const ouvrirChoix = async (bloc, broche) => {
  await page.evaluate((b, p) => [...document.querySelectorAll(`.svelte-flow__node[data-id="${b}"] .pin-row`)].find(r => r.querySelector('.pin-name')?.textContent.trim() === p).querySelector('.pin-fixe').click(), bloc, broche);
  await sleep(300);
  return page.evaluate(() => [...document.querySelectorAll('.liste-choix [role="option"] span:first-child')].map(e => e.textContent.trim()));
};
const actionsVues = await ouvrirChoix(nouveaux[1], 'action');
ok(egal(actionsVues.slice(0, 3), ['on', 'off', 'toggle']), `liste des actions (${actionsVues.join(', ')})`);
await page.evaluate(() => [...document.querySelectorAll('.liste-choix [role="option"]')].find(e => e.querySelector('span').textContent.trim() === 'toggle').click());
await sleep(200);
const clesVues = await ouvrirChoix(nouveaux[0], 'cle');
ok(clesVues.includes('disponible') && clesVues.includes(cleLue), `liste des composants sur la broche « cle » (${clesVues.length})`);
await page.evaluate(() => [...document.querySelectorAll('.liste-choix [role="option"]')].find(e => e.querySelector('span').textContent.trim() === 'disponible').click());
await sleep(200);
const rolesVus = await ouvrirChoix(nouveaux[0], 'objet');
ok(rolesVus.length > 0 && roleCree.every(r => rolesVus.includes(r)), `liste des rôles sur la broche « objet » (${rolesVus.slice(0, 4).join(', ')}…)`);
await page.keyboard.press('Escape'); await sleep(200);
ok((await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'ajouts signalés comme modifications');
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('enregistrée'), 'programme avec lecture et commande enregistré (accepté par le service)');
lu = (await api(`/api/automatismes/${ID}`)).json;
const role = Object.entries(lu.santuario.objets).find(([, id]) => id === cibleObjet.id)?.[0];
ok(!!role, `rôle « ${role} » → ${cibleObjet.id} dans santuario.objets`);
const e = lu.programme.blocks[nouveaux[0]], c = lu.programme.blocks[nouveaux[1]];
ok(e?.name === 'Entree' && e.inputs.objet.value === role && e.inputs.cle.value === 'disponible', `lecture : ${JSON.stringify(e?.inputs)}`);
ok(c?.name === 'Action' && c.inputs.objet.value === role && c.inputs.action.value === 'toggle', `commande : ${JSON.stringify(c?.inputs)}`);
ok(!(await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'plus de modification signalée');
await page.screenshot({ path: `${SHOTS}/programme-objets.png` });

// ── 4. Versions ────────────────────────────────────────────────────────────────────
console.log('— Versions');
const versions = (await api(`/api/automatismes/${ID}/versions`)).json;
ok(versions.length >= 3, `${versions.length} versions`);
await cliquerBouton('Versions enregistrées');
await attendre(() => [...document.querySelectorAll('[role="menuitem"]')].some(e => /^v\d+/.test(e.textContent.trim())), 'liste des versions');
const vPremiere = versions.find(v => v.id === vPremiereId);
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

// ── 4 bis. Liens entre les deux éditeurs ─────────────────────────────────────────
console.log('— Liens entre éditeurs');
const retour = await page.evaluate(() => [...document.querySelectorAll('a')].find(a => a.textContent.includes('Automatismes') && !a.closest('[id^="socle-"]'))?.getAttribute('href'));
ok(retour === '/#/automatismes?onglet=programmes', `retour vers la liste des programmes (${retour})`);
await page.goto(`${BASE}/#/automatismes?onglet=programmes`, { waitUntil: 'networkidle2' });
await attendre((id) => !!document.querySelector(`a[href="/programmes?id=${id}"]`), 'programme dans l’onglet Programmes', 8000, ID);
const listeProg = await page.evaluate((id) => ({
  onglet: document.querySelector('.hr-onglets-automatismes .ant-tabs-tab-active')?.textContent ?? '',
  reglages: !!document.querySelector(`a[href="/programmes?id=${id}"]`)?.closest('tr')?.querySelector('.anticon-setting'),
}), ID);
ok(listeProg.onglet.startsWith('Programmes Logic-Mesh') && listeProg.reglages, `page Automatismes, onglet « ${listeProg.onglet} » : le nom ouvre l’éditeur de blocs, ⚙ les réglages`);
await page.goto(`${BASE}/#/automatisme/${ID}`, { waitUntil: 'networkidle2' });
await attendre(() => [...document.querySelectorAll('.ant-tabs-tab')].some(t => t.textContent.trim() === 'Programme'), 'onglet Programme');
await page.evaluate(() => [...document.querySelectorAll('.ant-tabs-tab')].find(t => t.textContent.trim() === 'Programme')?.querySelector('.ant-tabs-tab-btn')?.click());
const OUVRIR = "Ouvrir l'éditeur graphique";
await attendre((t) => [...document.querySelectorAll('a')].some(a => a.textContent.includes(t)), 'bouton éditeur graphique', 8000, OUVRIR);
const lienGraphique = await page.evaluate((t) => [...document.querySelectorAll('a')].find(a => a.textContent.includes(t))?.getAttribute('href'), OUVRIR);
ok(lienGraphique === `/programmes?id=${ID}`, `onglet Programme : lien vers l’éditeur graphique (${lienGraphique})`);
if (lienGraphique) {
  await Promise.all([
    page.waitForNavigation({ waitUntil: 'networkidle2' }),
    page.evaluate((t) => [...document.querySelectorAll('a')].find(a => a.textContent.includes(t)).click(), OUVRIR),
  ]);
  await attendre((n) => document.querySelectorAll('.svelte-flow__node').length >= n, 'nœuds', 8000, nbBlocs);
  ok(new RegExp(`/programmes/?\\?id=${ID}$`).test(page.url()) && await nbNoeuds() >= nbBlocs, `éditeur graphique ouvert depuis l’onglet Programme (${page.url().slice(BASE.length)}, ${await nbNoeuds()} blocs)`);
}

// ── 4 ter. Affichages, commandes et barre d'outils ─────────────────────────────────
console.log('— Affichages et commandes');
await page.goto(`${BASE}/programmes?id=${ID}`, { waitUntil: 'networkidle2' });
await attendre((n) => document.querySelectorAll('.svelte-flow__node').length === n, 'nœuds', 8000, nbBlocs);
const icone = await page.evaluate(() => document.querySelector('link[rel="icon"]')?.getAttribute('href') ?? '');
ok(icone.startsWith('data:image/svg+xml'), `icône d'onglet (${icone.slice(0, 26)}…)`);
await cliquerBouton('Ajouter un bloc');
await attendre(() => document.querySelector('input[placeholder="Chercher…"]'), 'palette');
const ORDRE = ['Maison', 'Affichage et commandes', 'Logique', 'Calcul', 'Régulation', 'Temporisations', 'Heure', 'Divers', 'Psychrométrie', 'Texte', 'Collections', 'Bits'];
const categoriesVues = await page.evaluate(() => [...document.querySelectorAll('[role="menuitem"]')].map(e => e.textContent.trim()).filter(Boolean));
ok(egal(categoriesVues, ORDRE), `catégories de la palette dans l'ordre (${categoriesVues.join(', ')})`);
async function ajouterBloc(cherche, nom) {
  await page.focus('input[placeholder="Chercher…"]');
  await page.keyboard.down('Control'); await page.keyboard.press('a'); await page.keyboard.up('Control');
  await page.keyboard.type(cherche); await sleep(300);
  const fait = await page.evaluate((n) => { const i = [...document.querySelectorAll('[role="menuitem"]')].find(e => e.querySelector('span')?.textContent.trim() === n); if (!i) return false; i.click(); return true; }, nom);
  await sleep(400);
  return fait;
}
const avantUi = await nbNoeuds();
const ajoutCurseur = await ajouterBloc('curseur', 'Curseur');
if (!ajoutCurseur) await page.keyboard.press('Escape');
await cliquerBouton('Ajouter un bloc');
await attendre(() => document.querySelector('input[placeholder="Chercher…"]'), 'palette');
const ajoutAfficheur = await ajouterBloc('afficheur', 'Afficheur');
if (!ajoutAfficheur) await page.keyboard.press('Escape');
ok(ajoutCurseur && ajoutAfficheur && await nbNoeuds() === avantUi + 2, 'curseur et afficheur ajoutés depuis la palette');
const [uCurseur, uAfficheur] = await page.evaluate(() => [...document.querySelectorAll('.svelte-flow__node')].slice(-2).map(n => n.dataset.id));
ok(await page.evaluate((u) => !!document.querySelector(`.svelte-flow__node[data-id="${u}"] .widget input[type="range"]`), uCurseur), 'le curseur se dessine (réglette)');
ok(await page.evaluate((u) => !!document.querySelector(`.svelte-flow__node[data-id="${u}"] .widget .widget-grand`), uAfficheur), 'l’afficheur se dessine');
ok(await page.evaluate((u) => ![...document.querySelectorAll(`.svelte-flow__node[data-id="${u}"] .pin-name`)].some(e => e.textContent.trim() === 'valeur'), uCurseur), 'entrée « valeur » du curseur cachée');
await viderToasts();
await cliquerBouton('Enregistrer');
ok(await attendreToast('enregistrée'), 'programme avec curseur et afficheur enregistré');
let pu = (await api(`/api/automatismes/${ID}`)).json;
ok(pu.programme.blocks[uCurseur]?.editor?.widget?.kind === 'Slider' && pu.programme.blocks[uCurseur].editor.widget.config.value === 0, `fichier : réglage du curseur (${JSON.stringify(pu.programme.blocks[uCurseur]?.editor?.widget)})`);
ok(pu.programme.blocks[uAfficheur]?.editor?.widget?.kind === 'Display', 'fichier : réglage de l’afficheur');
// Programme actif avec une comparaison sans seuil (ni lien ni valeur fixe) : refusé, sa sortie
// resterait inconnue (un brouillon en observation, lui, s'enregistre).
const sansSeuil = structuredClone(pu.programme);
sansSeuil.blocks[crypto.randomUUID()] = { name: 'GreaterThan', lib: 'core', label: 'Banc sans seuil', position: { x: 0, y: 900 } };
const refusSeuil = await api(`/api/automatismes/${ID}`, 'PUT', { santuario: { ...pu.santuario, etat: 'actif' }, programme: sansSeuil });
ok(refusSeuil.status === 422 && /Banc sans seuil.*ni reliée ni fixée/.test(refusSeuil.json?.erreur ?? ''), `programme actif avec une comparaison sans seuil refusé (${refusSeuil.status} ${refusSeuil.json?.erreur ?? ''})`);
ok((await api(`/api/automatismes/${ID}`)).json.santuario.etat === 'observation', 'banc toujours en observation');
// Lien curseur → afficheur et valeur de départ 21, par l'API.
const lienUi = crypto.randomUUID();
pu.programme.links[lienUi] = { id: lienUi, sourceBlockUuid: uCurseur, sourceBlockPinName: 'out', targetBlockUuid: uAfficheur, targetBlockPinName: 'in' };
pu.programme.blocks[uCurseur].editor.widget.config.value = 21;
const ecrit = await api(`/api/automatismes/${ID}`, 'PUT', { santuario: pu.santuario, programme: pu.programme });
ok(ecrit.status === 200 && ecrit.json.erreur_chargement == null, `lien et valeur de départ acceptés (${ecrit.status} ${ecrit.json?.erreur ?? ''})`);
await page.reload({ waitUntil: 'networkidle2' });
const affiche = (v) => attendre((u, v) => document.querySelector(`.svelte-flow__node[data-id="${u}"] .widget-grand`)?.textContent.trim().startsWith(v), `afficheur ${v}`, 9000, uAfficheur, v);
ok(await affiche('21'), 'afficheur : 21 (valeur de départ, en direct)');
// Consignes par l'API.
const c7 = await api(`/api/automatismes/${ID}/consignes/${uCurseur}`, 'PUT', { valeur: 7 });
ok(c7.status === 200, `consigne 7 acceptée (${c7.status})`);
ok(await affiche('7'), 'afficheur : 7 (consigne appliquée au programme en service)');
ok((await api(`/api/automatismes/${ID}/consignes/${uCurseur}`, 'PUT', { valeur: 'abc' })).status === 422, 'consigne texte sur un curseur refusée (422)');
ok((await api(`/api/automatismes/${ID}/consignes/${uAfficheur}`, 'PUT', { valeur: 1 })).status === 422, 'consigne sur un afficheur refusée (422)');
ok((await api(`/api/automatismes/${ID}/consignes/${crypto.randomUUID()}`, 'PUT', { valeur: 1 })).status === 404, 'consigne sur un bloc absent refusée (404)');
const jl = (await api(`/api/journal?automatisme=${ID}&limite=20&details=true`)).json;
ok(JSON.stringify(jl).includes('consigne'), 'consigne inscrite au journal');
// Consigne depuis la réglette de l'éditeur.
await page.evaluate((u) => {
  const r = document.querySelector(`.svelte-flow__node[data-id="${u}"] .widget input[type="range"]`);
  r.value = '12'; r.dispatchEvent(new Event('input', { bubbles: true })); r.dispatchEvent(new Event('change', { bubbles: true }));
}, uCurseur);
ok(await affiche('12'), 'réglette à 12 : l’afficheur suit');
ok((await page.evaluate(() => document.body.innerText)).includes('Modifications non enregistrées'), 'nouvelle valeur de départ signalée comme modification');
// Pause des valeurs en direct.
await cliquerBouton('Figer les valeurs en direct (le programme continue de tourner sur le Pi)');
ok((await api(`/api/automatismes/${ID}/consignes/${uCurseur}`, 'PUT', { valeur: 33 })).status === 200, 'consigne 33 pendant la pause');
await sleep(5000);
ok(await page.evaluate((u) => document.querySelector(`.svelte-flow__node[data-id="${u}"] .widget-grand`)?.textContent.trim().startsWith('12'), uAfficheur), 'en pause : l’afficheur reste à 12');
await cliquerBouton('Reprendre les valeurs en direct');
ok(await affiche('33'), 'reprise : l’afficheur passe à 33');
await page.screenshot({ path: `${SHOTS}/programme-commandes.png` });
// Choix du programme.
await cliquerBouton('Ouvrir un autre programme');
await attendre(() => [...document.querySelectorAll('[role="menuitem"]')].some(e => e.textContent.includes('Nouveau programme')), 'liste des programmes');
const progsVus = await page.evaluate(() => [...document.querySelectorAll('[role="menuitem"]')].map(e => e.textContent.trim()));
ok(progsVus.some(t => t.startsWith('Banc programme')) && progsVus.length >= 3, `liste des programmes (${progsVus.length - 1} : ${progsVus.slice(0, 3).join(' | ')}…)`);
await page.keyboard.press('Escape'); await sleep(300);
// Copier, coller.
const avantCopie = await nbNoeuds();
await viderToasts();
await cliquerBouton('Copier les blocs choisis (tous si aucun) — Ctrl+C');
ok(await attendreToast('copié'), 'copie de tous les blocs');
await cliquerBouton('Coller les blocs copiés — Ctrl+V');
await sleep(600);
ok(await nbNoeuds() === avantCopie * 2, `collage : ${await nbNoeuds()} blocs (${avantCopie} × 2)`);
await cliquerBouton('Recharger la version en service (abandonne les modifications)');
await attendre((n) => document.querySelectorAll('.svelte-flow__node').length === n, 'rechargement', 8000, avantCopie);
ok(await nbNoeuds() === avantCopie, 'collage abandonné au rechargement');
// Nouveau programme.
texteInvite = 'Banc nouveau';
await cliquerBouton('Ouvrir un autre programme');
await attendre(() => [...document.querySelectorAll('[role="menuitem"]')].some(e => e.textContent.includes('Nouveau programme')), 'menu');
await Promise.all([
  page.waitForNavigation({ waitUntil: 'networkidle2', timeout: 10000 }).catch(() => null),
  page.evaluate(() => [...document.querySelectorAll('[role="menuitem"]')].find(e => e.textContent.includes('Nouveau programme')).click()),
]);
texteInvite = null;
const nouveau = (await api('/api/automatismes/banc-nouveau')).json;
ok(/\/programmes\/?\?id=banc-nouveau$/.test(page.url()), `nouveau programme ouvert (${page.url().slice(BASE.length)})`);
ok(nouveau?.santuario?.etat === 'observation' && Object.keys(nouveau.programme?.blocks ?? {}).length === 0, `nouveau programme vide en observation (${nouveau?.santuario?.etat})`);
// Nouveau programme depuis l'onglet Programmes de la page Automatismes.
await page.goto(`${BASE}/#/automatismes?onglet=programmes`, { waitUntil: 'networkidle2' });
await cliquerBouton('Nouveau programme');
await attendre(() => document.querySelector('.ant-modal input#nom'), 'fenêtre de création');
ok(await page.evaluate(() => document.querySelector('.ant-modal-title')?.textContent) === 'Nouveau programme Logic-Mesh' && await page.evaluate(() => document.querySelector('.ant-modal .ant-radio-wrapper-checked')?.textContent.startsWith('Vide')), 'onglet Programmes : création d’un programme, vide par défaut');
await page.click('.ant-modal input#nom'); await page.keyboard.type('Banc liste'); await sleep(200);
await Promise.all([
  page.waitForNavigation({ waitUntil: 'networkidle2', timeout: 10000 }).catch(() => null),
  cliquerBouton('Créer'),
]);
const depuisListe = (await api('/api/automatismes/banc-liste')).json;
ok(/\/programmes\/?\?id=banc-liste$/.test(page.url()) && depuisListe?.santuario?.etat === 'observation' && !!depuisListe?.programme, `créé en observation, éditeur de blocs ouvert (${page.url().slice(BASE.length)})`);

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
