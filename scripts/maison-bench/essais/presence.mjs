// Radars de présence (15-presence.md) : ajout par la seule adresse, direct, coupure, réglages, zones, passages, retrait.
import { demarrer } from '../radars.mjs';
export const commandes = true, duree = 100000, preparer = (port, amont) => demarrer(port, { horloge: amont.jeu.maintenant });
export default async ({ amont, aide: { a, b, radars }, service, ouvrir, texte, assert, dire, pause }) => {
  const api = `${service.base}/api/v1/maison`, sujet = async () => (await (await fetch(`${api}/instantane?sujets=radars`)).json()).radars;
  const tenir = async (quoi, f, ms = 6000) => { const t = Date.now(); while (!(await f())) { if (Date.now() - t > ms) throw new Error(`${quoi} : pas en ${ms} ms`); await pause(50); } return Date.now() - t; };
  const bouton = (p, motif) => p.waitForFunction(m => { const x = [...document.querySelectorAll('button')].filter(y => new RegExp(m).test(y.textContent) && !y.disabled).at(-1); x?.click(); return !!x; }, { timeout: 5000 }, motif);
  const large = p => p.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  /** Une fois publié, home-rules connaît le radar comme tout capteur de présence. */
  const publier = (id, nom) => { const o = `radar:${id}`; amont.jeu.docs.objets.push({ genre: 'presence', protege: false, id: o, nom }); amont.jeu.docs.registre.points.push({ cle: 'occupied', type: 'booleen', nature: 'mesure', maj: 'periodique', fraicheur_s: 180, id: `${o}/occupied`, objet: o, nom: `${nom} · Présence`, source: {} }); amont.jeu.docs.valeurs.valeurs.push({ ts: amont.jeu.maintenant(), disponible: true, qualite: 'mesuree', point: `${o}/occupied`, valeur: true }); amont.publier(`santuario/radar/${id}/state`); };

  amont.obeir();
  // Aucun radar : l'écran dit à quoi il sert. Une adresse fausse, muette ou qui n'est pas un radar est expliquée.
  const page = await ouvrir('/presence', { isole: true }); await texte(page, 'Donnez l’adresse IP'); await bouton(page, 'Ajouter un radar'); await page.waitForSelector('#ip-r');
  const essayer = async ip => { await page.$eval('#ip-r', e => { e.focus(); e.select(); }); await page.keyboard.type(ip); await page.keyboard.press('Enter'); };
  await essayer('radar'); await texte(page, 'quatre nombres'); await essayer('8.8.8.8'); await texte(page, 'Une adresse de la maison'); await essayer(new URL(service.base).host); await texte(page, 'Rien ne répond comme un radar');
  assert.deepEqual(await sujet(), []);

  // La bonne : modèle, dimensions et nom sont trouvés seuls ; il reste à choisir la pièce.
  await essayer(a.adresse); await texte(page, 'HLK-LD6001A trouvé'); await texte(page, 'une personne en ce moment'); await page.select('#piece-r', 'etage-1-sejour'); const t0 = Date.now(); await bouton(page, 'Ajouter ce radar'); await texte(page, 'En direct'); await texte(page, 'Une personne depuis'); dire(`radar ajouté et affiché en ${Date.now() - t0} ms`);
  assert.equal(new URL(page.url()).pathname, '/presence/6001a-01'); assert.deepEqual(a.recu, [], 'un ajout n’écrit rien dans la carte'); assert.equal(amont.jeu.docs.lieux.affectations['radar:6001a-01'], 'etage-1-sejour'); publier('6001a-01', 'Radar 6001A-01');
  assert.ok(!/127\.0\.0\.1/.test(JSON.stringify(await sujet())), 'aucune adresse vers les pages');
  const refus = await fetch(`${api}/radars/essai`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ adresse: a.adresse }) }); assert.equal(refus.status, 403, 'sans l’en-tête des écrans');

  // Le plan suit la marche, l'écran reste le même.
  const place = () => page.$eval('.pers', e => e.style.transform), vues = new Set(); for (let i = 0; i < 12; i++) { vues.add(await place()); await pause(300); } assert.ok(vues.size >= 3, `positions vues : ${vues.size}`); await page.waitForSelector('.trace-r'); await texte(page, 'du radar, se déplace');
  await page.evaluate(() => [...document.querySelectorAll('[role=tab]')].find(x => x.textContent === 'Volume').dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 }))); await page.waitForSelector('.volume .tige'); const avant = await page.$eval('.volume .sol-r', e => e.getAttribute('points')); await page.focus('.volume'); await page.keyboard.press('ArrowRight'); await page.waitForFunction(x => document.querySelector('.volume .sol-r').getAttribute('points') !== x, {}, avant);
  await page.click('[role=switch][aria-label="Points mesurés"]'); await page.waitForFunction(() => document.querySelectorAll('.point-r').length === 6);

  // Second radar, l'autre modèle : même écran. Derrière un mur, une cible se montre et ne compte pas.
  const autre = await fetch(`${api}/radars`, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ adresse: b.adresse, nom: 'Radar cantina', lieu: 'cantina-sejour' }) }); assert.deepEqual([autre.status, await autre.json()], [200, { id: '6001b-01', note: null }]); publier('6001b-01', 'Radar cantina');
  const deux = await ouvrir('/presence', { isole: true, largeur: 390 }); await texte(deux, '3 personnes en ce moment'); await texte(deux, 'Radar cantina\\s+Cantina, séjour\\s+2 personnes'); assert.equal(await deux.$$eval('.radar-c .plan-r', l => l.length), 2); assert.ok(await large(deux));
  await deux.goto(`${service.base}/presence/6001b-01`); await texte(deux, '2 personnes depuis'); await texte(deux, 'derrière un mur, non comptée'); assert.ok(await large(deux));

  // La carte se tait : jamais « personne », et tout revient seul.
  b.etat.muette = true; const t1 = Date.now(); await texte(deux, 'Ne répond plus depuis \\d\\d:\\d\\d. On ne sait pas s’il y a quelqu’un', 10000); dire(`silence dit en ${Date.now() - t1} ms`); assert.equal(await deux.$$eval('.pers', l => l.length), 0); assert.deepEqual((await sujet()).map(r => r.presence), [true, null]);
  b.etat.muette = false; await texte(deux, '2 personnes depuis', 10000); b.etat.figee = true; await texte(deux, 'Le radar ne mesure plus depuis', 10000); b.etat.figee = false; await texte(deux, '2 personnes depuis', 10000);

  // Réglages : bornes de la carte, envoi au relâcher, valeur relue ; la zone se trace sur le plan.
  await page.goto(`${service.base}/presence/6001a-01/reglages`); await texte(page, 'Portée\\s+4,0 m'); await page.focus('[role=slider][aria-label="Portée"]'); await page.keyboard.press('ArrowLeft'); await tenir('portée écrite', () => a.recu.includes('/radar_settings range_cm=390')); await tenir('portée relue', async () => (await sujet())[0].portee_m === 3.9); await texte(page, 'Portée\\s+3,9 m');
  await page.click('[role=switch][aria-label="Limiter à cette zone"]'); await page.waitForSelector('.edition'); await page.$eval('.edition', e => e.scrollIntoView({ block: 'center' })); const c = await page.$eval('.edition .murs', e => { const r = e.getBoundingClientRect(); return [r.left, r.top, r.width, r.height]; }), en = (x, y) => [c[0] + x * c[2], c[1] + y * c[3]];
  await page.mouse.move(...en(0.6, 0.6)); await page.mouse.down(); await page.mouse.move(...en(0.9, 0.9), { steps: 4 }); await page.mouse.up(); await texte(page, 'La zone surveillée doit entourer le radar');
  await page.mouse.move(...en(0.25, 0.25)); await page.mouse.down(); await page.mouse.move(...en(0.75, 0.75), { steps: 4 }); await page.mouse.up(); await bouton(page, 'Garder cette zone'); await tenir('zone écrite', () => a.recu.some(x => x.includes('zone_en=1&zone_x_neg=-100&zone_y_neg=-100&zone_x_pos=100&zone_y_pos=100'))).catch(async e => { throw new Error(`${e.message} ; reçu : ${a.recu.join(' | ')} ; écran : ${await page.$$eval('.metres-r.quatre input', l => l.map(x => x.value).join(' '))}`); }); await tenir('zone au plan', async () => (await sujet())[0].zones.length === 1);
  await page.$eval('#larg', e => { e.focus(); e.select(); }); await page.keyboard.type('3.2'); await bouton(page, 'Garder ces dimensions'); await tenir('dimensions', async () => (await sujet())[0].piece.largeur_m === 3.2); await texte(page, 'Largeur');
  await page.click('[aria-label="Tourner le plan vers la droite"]'); await tenir('plan tourné', async () => (await sujet())[0].quarts === 1); await page.$eval('#nom-g', e => { e.focus(); e.select(); }); await page.keyboard.type('Radar du séjour'); await page.keyboard.press('Enter'); await tenir('nom', async () => (await (await fetch(`${radars}/api/v1/radars`)).json()).radars[0].nom === 'Radar du séjour');
  assert.deepEqual(b.recu, [], 'l’autre carte n’a rien reçu'); assert.ok(await large(page));

  // Passages, puis la page de la pièce, qui montre le plan à la place de la tuile.
  await page.goto(`${service.base}/presence/6001a-01/passages`); await page.waitForFunction(() => document.querySelectorAll('.carre').length > 5, { timeout: 8000 }); await texte(page, 'mesurées en tout'); await texte(page, 'Historique');
  const piece = await ouvrir('/pieces/etage-1-sejour', { isole: true, largeur: 390 }); await piece.waitForSelector('.carte-r .pers'); assert.equal(await piece.$$eval('.tuile', l => l.filter(x => /Radar/.test(x.textContent)).length), 0); assert.ok(await large(piece));

  // Retrait, confirmé : la carte n'est pas touchée, la pièce est libérée.
  const n = a.recu.length; await page.goto(`${service.base}/presence/6001a-01/reglages`); await bouton(page, 'Retirer ce radar'); await texte(page, 'Rien n’est changé dans le radar'); await bouton(page, '^Retirer$'); await tenir('retiré', async () => (await sujet()).length === 1); await tenir('écran', () => new URL(page.url()).pathname === '/presence'); assert.equal(a.recu.length, n); assert.equal(amont.jeu.docs.lieux.affectations['radar:6001a-01'], undefined);
};
