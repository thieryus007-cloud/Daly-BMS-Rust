// Écran Confort : eau chaude, réglages d'un programme (curseur, cohérence, échange, retour), conseil d'aérer, courbes.
export const commandes = true;
export default async ({ amont, ouvrir, texte, dire, assert, pause }) => {
  amont.obeir();
  const p = await ouvrir('/confort'), puts = () => amont.recu().filter(r => r.methode === 'PUT').map(r => [r.chemin.split('/')[3], Number(r.chemin.slice(-2)), JSON.parse(r.corps).valeur]), sans = t => t.replace(/[\u00a0\u202f]/g, ' ');
  await texte(p, 'Chauffer moins, aussi chaud'); await texte(p, '−0,8.kWh par jour'); await texte(p, 'Quelqu’un y passe de 10 h à 16 h'); assert.equal(await p.$$eval('.chauffe-heures i', l => l.length), 48);
  await texte(p, 'Deux pièces sont chauffées|Une pièce est chauffée|Aucun climatiseur en marche'); await texte(p, 'Attend que la batterie atteigne 95 %'); await texte(p, 'Aérer assécherait la chambre 1'); await texte(p, 'Humide'); await texte(p, 'Sonde de l’unité');
  await texte(p, 'Au plus chaud cette semaine\\s+61 °C');
  // Une seule feuille à la fois ; la fermer rend l'adresse.
  await p.evaluate(() => [...document.querySelectorAll('.eau a.btn')].find(a => a.textContent === 'Régler').click()); await texte(p, 'Batterie minimum pour chauffer\\s+95 %\\s+Soleil minimum');
  assert.ok(p.url().endsWith('/confort?reglages=chauffe-eau-programme'), p.url());
  const curseur = nom => p.$(`[role=slider][aria-label="${nom}"]`), appuyer = async (nom, ...touches) => { const c = await curseur(nom); await c.focus(); for (const t of touches) await p.keyboard.press(t); };
  const a = Date.now(); await appuyer('Batterie minimum pour chauffer', 'ArrowLeft', 'ArrowLeft'); await texte(p, 'Avant : 95 %'); dire(`réglage changé et relu en ${Date.now() - a} ms, dont 300 ms d’attente au clavier`);
  assert.deepEqual(puts(), [['chauffe-eau-programme', 1, 93]], 'deux appuis, un seul envoi');
  await texte(p, 'Batterie minimum pour chauffer\\s+93 %');
  await p.evaluate(() => [...document.querySelectorAll('button.lien')].find(b => b.textContent === 'Rétablir').click()); await p.waitForFunction(() => !document.body.innerText.includes('Avant :')); await texte(p, 'Batterie minimum pour chauffer\\s+95 %');
  await amont.arrive(2); assert.deepEqual(puts().at(-1), ['chauffe-eau-programme', 1, 95]);
  // Un réglage qui en contredit un autre ne part pas.
  await appuyer('Turbo tenu tant qu’elle reste au-dessus de', 'End'); await texte(p, 'Le turbo doit s’arrêter sous 98 %'); await pause(500); assert.equal(puts().length, 2, 'rien n’est envoyé');
  await p.evaluate(() => document.querySelector('.feuille [role=switch]').click()); await p.waitForFunction(() => document.querySelector('.feuille [role=switch]').getAttribute('aria-checked') === 'false'); await amont.arrive(3); assert.deepEqual(puts().at(-1), ['chauffe-eau-programme', 6, false]);
  await p.keyboard.press('Escape'); await p.waitForFunction(() => !location.search && !document.querySelector('.feuille'));
  // Climatiseurs : la priorité déjà prise s'échange.
  await p.evaluate(() => [...document.querySelectorAll('a.btn')].find(x => x.textContent === 'Régler le budget').click()); await texte(p, 'Priorité de Shorai-31');
  const n = puts().length; await p.evaluate(() => document.querySelector('[role=group][aria-label^="Priorité de Shorai-31"] button').click()); await texte(p, 'Shorai-32, chambre 2 a déjà cette priorité'); assert.equal(puts().length, n);
  await p.evaluate(() => [...document.querySelectorAll('.feuille .btn')].find(b => b.textContent === 'Échanger').click());
  await p.waitForFunction(() => ['31', '32'].map(u => document.querySelector(`[role=group][aria-label^="Priorité de Shorai-${u}"] [aria-pressed=true]`)?.textContent).join() === '1,2'); await texte(p, 'Avant : 2'); assert.equal(puts().length, n + 2);
  await p.keyboard.press('Escape'); await p.waitForFunction(() => !location.search);
  // Courbes des pièces, puis la feuille du chauffe-eau.
  await p.evaluate(() => [...document.querySelectorAll('[role=tab]')].find(b => b.textContent === '24 h').click()); await p.waitForFunction(() => document.querySelectorAll('.mesures svg[role=img]').length === 5, { timeout: 5000 });
  await p.evaluate(() => [...document.querySelectorAll('[role=tab]')].find(b => b.textContent === 'À venir').click()); await texte(p, 'Chambre 1\\s+[\\d,]+°\\s+[\\d,]+° au plus (froid|chaud)'); await texte(p, 'à 0,6° près'); await p.waitForFunction(() => document.querySelectorAll('.mesures svg[role=img]').length === 2);
  await p.evaluate(() => [...document.querySelectorAll('.mesures ~ .conseil-dedans .fermer')][0].click()); await p.waitForFunction(() => !document.querySelector('.conseil-dedans .conseil'));
  await p.goto(new URL('/confort?appareil=lg:chauffe-eau', p.url()).href); await texte(p, 'Température de la cuve'); await p.waitForFunction(() => document.querySelector('.feuille canvas'));
  // Le chauffe-eau change : l'écran suit ; règle de secours dite.
  const eau = amont.jeu.docs.regles.water_heater; Object.assign(eau, { mode: 'HEAT_PUMP', current_temp_c: 52, target_temp_c: 60 }); eau.rule = { reason: 'conditions OK', fallback: 'décision de home-rules absente' };
  const d = Date.now(); amont.publier('santuario/em/water_heater/etat'); await texte(p, 'Pompe à chaleur en marche'); await texte(p, 'Règle de secours'); dire(`chauffe-eau à l’écran en ${Date.now() - d} ms`);
  assert.ok(sans(await p.evaluate(() => document.querySelector('.feuille .cuve').getAttribute('aria-label'))) === 'Eau à 52 °C, cible 60 °C');
};
