// Écran Musique, lecteur : mêmes commandes que la carte de lecture de la bibliothèque. Chaque bouton envoie ce qu'il dit, et rien d'autre.
export const commandes = true;
export default async ({ amont, ouvrir, texte, assert, pause }) => {
  amont.obeir(); const l = amont.jeu.docs.lecteur; Object.assign(l, { etat: 'lecture', position_ms: 72000, piste: 1, a_restaurer: true, volume: 11, volume_max: 100, aleatoire: false, repetition: 'non' });
  const parties = async (n = 1) => { await amont.arrive(n); const r = amont.recu().map(x => `${x.chemin.split('/musique/').pop()} ${x.corps}`); amont.recu().length = 0; return r; };
  const page = await ouvrir('/musique'), C = '.lecteur-carte ', b = n => `${C}button[aria-label="${n}"]`, presse = n => page.$eval(b(n), e => e.getAttribute('aria-pressed')), attendre = (s, ms = 2500) => page.waitForSelector(s, { timeout: ms }), photo = async n => { if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/${n}.png` }); };
  const cliquer = async n => { await page.click(b(n)); await pause(350); };
  await texte(page, 'Break the Night'); await texte(page, '11 sur 100'); await texte(page, 'YouTube Music'); await attendre(b('Titre suivant : Deuxième titre')); assert.equal(await page.$('.voisin-m.avant'), null, 'premier de la file'); await pause(500); assert.deepEqual(amont.recu(), [], 'rien sans un geste'); await photo('lecteur-1440');

  await cliquer('Favori'); await attendre(`${b('Favori')}[aria-pressed="true"]`); assert.deepEqual(await parties(), ['titres/1/favori {"favori":true}']);
  await cliquer('Favori'); await attendre(`${b('Favori')}[aria-pressed="false"]`); assert.deepEqual(await parties(), ['titres/1/favori {"favori":false}']);

  // Ordre de lecture : aléatoire, puis les trois répétitions, sans changer l'autre réglage.
  await cliquer('Lecture aléatoire'); await attendre(`${b('Lecture aléatoire')}[aria-pressed="true"]`); await page.waitForFunction(() => !document.querySelector('.voisin-m')); assert.deepEqual(await parties(), ['lecteur/mode {"aleatoire":true,"repetition":"non"}']); await pause(500);
  for (const [avant, apres, mode] of [['Répétition : non', 'Répétition : toute la file', 'tout'], ['Répétition : toute la file', 'Répétition : ce titre', 'titre'], ['Répétition : ce titre', 'Répétition : non', 'non']]) { await cliquer(avant); await attendre(b(apres)); assert.deepEqual(await parties(), [`lecteur/mode {"aleatoire":true,"repetition":"${mode}"}`]); assert.equal(await presse(apres), String(mode !== 'non')); await pause(500); }

  // Couper le son, puis retrouver le même volume.
  await cliquer('Couper le son'); await texte(page, '0 sur 100'); assert.deepEqual(await parties(), ['lecteur/volume {"volume":0}']); await pause(700); await cliquer('Remettre le son'); await texte(page, '11 sur 100'); assert.deepEqual(await parties(), ['lecteur/volume {"volume":11}']); await pause(700);

  // Position : à la souris au milieu du titre, puis au clavier.
  const z = await page.$eval(`${C}.glisse.fin`, e => { const r = e.getBoundingClientRect(); return { x: r.x, y: r.y + r.height / 2, l: r.width }; });
  await page.mouse.click(z.x + z.l / 2, z.y); const [p] = await parties(), ms = JSON.parse(p.split(' ')[1]).position_ms; assert.ok(p.startsWith('lecteur/position ') && Math.abs(ms - l.duree_ms / 2) < 2000, p); await texte(page, `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`); await pause(700);
  await page.focus(`${C}.glisse.fin`); await page.keyboard.press('Home'); assert.deepEqual(await parties(), ['lecteur/position {"position_ms":0}']); await pause(700);

  // Paroles : rien n'est lu avant l'ouverture ; la ligne suit la position ; décalage gardé.
  const lues = () => amont.comptes()['/musique/api/v1/musique/titres/1/paroles'] ?? 0; assert.equal(lues(), 0, 'paroles non demandées'); Object.assign(l, { position_ms: 81000 }); amont.jouer();
  await cliquer('Paroles'); await texte(page, 'Ligne 6 de la chanson'); assert.equal(lues(), 1); await page.waitForFunction(() => /^Ligne (6|♪)/.test(document.querySelector('.lignes-m [aria-current]')?.textContent ?? ''), { timeout: 4000 }); await photo('lecteur-paroles');
  await cliquer('Paroles plus tard de 0,5 s'); await texte(page, '0,5 s'); assert.deepEqual(await parties(), ['titres/1/paroles {"decalage_ms":500}']);

  // File : choisir, monter, retirer.
  await cliquer('File d’attente'); await texte(page, 'Amarre'); await texte(page, '5 titres'); await photo('lecteur-file'); const file = () => page.$$eval('.file-m .fort', x => x.map(e => e.textContent)); assert.deepEqual(await file(), ['Break the Night', 'Deuxième titre', 'Phare', 'Bouée', 'Amarre']);
  await cliquer('Monter Phare'); assert.deepEqual(await parties(), ['lecteur/deplacer {"adresse":"banc:3","devant":2,"piste":3}']); await page.waitForFunction(() => document.querySelectorAll('.file-m .fort')[1]?.textContent === 'Phare', { timeout: 4000 });
  await attendre(`${b('Retirer Bouée')}:not(:disabled)`); await cliquer('Retirer Bouée'); assert.deepEqual(await parties(), ['lecteur/retirer {"adresse":"banc:4","piste":4}']); await texte(page, '4 titres', 4000);
  await attendre(`${b('Jouer Phare')}:not(:disabled)`); await cliquer('Jouer Phare'); assert.deepEqual(await parties(), ['lecteur/aller {"adresse":"banc:3","piste":2}']); await page.waitForFunction(() => document.querySelector('.titre-joue')?.textContent === 'Phare' && document.querySelector('.file-m .ici .fort')?.textContent === 'Phare', { timeout: 4000 });
  await cliquer('Paroles'); await texte(page, 'Pas de paroles trouvées'); await cliquer('Paroles'); await attendre(`${C}.pochette`);

  // Mettre dans une liste : existante, deux fois ; nouvelle ; nom déjà pris.
  const ouvrirListes = async () => { await cliquer('Ajouter à une liste'); await attendre('.fenetre.vers-liste'); await texte(page, 'Ou dans une nouvelle liste'); }, choisir = async t => { await page.locator(`.choix-listes ::-p-text(${t})`).click(); };
  await ouvrirListes(); await photo('lecteur-liste'); await choisir('Dimanche matin'); await texte(page, 'Ajouté à « Dimanche matin »\\.'); assert.deepEqual(await parties(), ['listes/1 {"action":"ajouter","titres":[3]}']); await texte(page, 'Dimanche matin\\s*2.titres');
  await ouvrirListes(); await choisir('Dimanche matin'); await texte(page, 'Déjà dans « Dimanche matin »\\.'); await parties();
  await ouvrirListes(); await page.type('.fenetre input', 'Dimanche matin'); await page.keyboard.press('Enter'); await texte(page, 'existe déjà'); await parties(); await page.type('.fenetre input', ' 2'); await page.keyboard.press('Enter'); await texte(page, 'Ajouté à « Dimanche matin 2 »\\.'); assert.deepEqual(await parties(), ['listes {"nom":"Dimanche matin 2","titres":[3]}']); assert.equal(await page.$('.fenetre'), null);

  // Voisine : un appui lance ce titre-là, pas « le suivant ». Elles reviennent avec la lecture dans l'ordre.
  const voisine = async n => { await attendre(b(n)); const z = await page.$eval(b(n), e => { const r = e.getBoundingClientRect(); return [e.classList.contains('avant') ? r.left + 15 : r.right - 15, r.y + r.height / 2]; }); await page.mouse.click(...z); await pause(350); };
  await cliquer('Lecture aléatoire'); await parties(); await attendre(b('Titre précédent : Break the Night')); await photo('lecteur-voisines'); await voisine('Titre suivant : Deuxième titre'); assert.deepEqual(await parties(), ['lecteur/aller {"adresse":"banc:2","piste":3}']); await texte(page, 'Deuxième titre'); await pause(600);

  // Supprimer : la fenêtre dit ce qui part ; « Annuler » ne fait rien ; « Remettre » reste proposé.
  const demander = async () => { await cliquer('Supprimer ce morceau'); await attendre('.fenetre[role="alertdialog"]'); return page.$eval('.fenetre', e => e.textContent); }, repondre = async t => { await page.click(`.fenetre .btn${t === 'Annuler' ? ':not(.danger)' : '.danger'}`); await pause(300); };
  assert.match(await demander(), /« Deuxième titre ».*Il n’a pas de fichier.*30 jours/); await repondre('Annuler'); assert.deepEqual(amont.recu(), []);
  await demander(); await page.keyboard.press('Enter'); await pause(300); assert.deepEqual(amont.recu(), [], 'Entrée ne supprime pas');
  await demander(); await photo('lecteur-supprimer'); await repondre('Supprimer'); assert.deepEqual(await parties(), ['titres/2/supprimer {}']); await texte(page, '« Deuxième titre » est supprimé\\.'); await page.waitForFunction(() => document.querySelector('.titre-joue')?.textContent === 'Amarre', { timeout: 4000 }); await photo('lecteur-supprime');
  await page.click('.avis-m .lien'); assert.deepEqual(await parties(), ['corbeille/2/remettre {}']); await texte(page, '« Deuxième titre » est remis\\.');
  await voisine('Titre précédent : Phare'); await pause(500); await voisine('Titre précédent : Break the Night'); await page.waitForFunction(() => document.querySelector('.titre-joue')?.textContent === 'Break the Night', { timeout: 4000 }); amont.recu().length = 0; assert.match(await demander(), /Ses 2 fichiers partent à la corbeille \(nvme, data500, 40.Mo\)/); await repondre('Annuler');

  await cliquer('Remettre la lecture d’avant'); assert.deepEqual(await parties(), ['lecteur/restaurer {}']); await page.waitForFunction(s => !document.querySelector(s), { timeout: 3000 }, b('Remettre la lecture d’avant'));

  // Téléphone : tout tient dans la largeur, chaque bouton fait au moins 40 px.
  await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true }); await pause(400); await photo('lecteur-390'); await page.$eval(b('Ajouter à une liste'), e => e.click()); await attendre('.fenetre.vers-liste .choix-listes'); await photo('lecteur-liste-390'); await page.keyboard.press('Escape'); await pause(300);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'débordement'); assert.ok(await page.$$eval(`${C}button`, x => x.length >= 10 && x.every(e => { const r = e.getBoundingClientRect(); return r.width >= 40 && r.height >= 40 && r.left >= 0 && r.right <= innerWidth; })));
  // Une autre source (téléphone, télévision) : ni file, ni favori, ni position.
  Object.assign(l, { titre: null, autre: 'Radio du téléphone', piste: null, duree_ms: 0 }); amont.jouer(); await texte(page, 'Radio du téléphone'); for (const n of ['Favori', 'Ajouter à une liste', 'Supprimer ce morceau', 'Lecture aléatoire']) assert.equal(await page.$eval(b(n), e => e.disabled), true, n);
};
