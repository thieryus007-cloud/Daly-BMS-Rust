// Écran Musique : rien ne part sans un geste ; lancer, ajouter, rejouer ; toujours sombre ; enceinte débranchée, service muet.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, assert, pause }) => {
  amont.obeir(); const envoyees = () => amont.recu().map(r => `${r.chemin.split('/').pop()} ${r.corps}`), oublier = () => { amont.recu().length = 0; };
  const page = await ouvrir('/musique?theme=clair'); await texte(page, 'En pause\\.'); await texte(page, 'Mix du jour'); await texte(page, 'Marée basse');
  const lire = s => page.$$eval(s, l => l.map(e => e.textContent)), theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  assert.equal(await theme(), 'sombre'); assert.equal(await page.$('.rail button.theme'), null, 'pas de bouton de thème ici');
  // Les derniers albums écoutés d'abord ; chaque titre une seule fois ; une liste vide ne se lance pas.
  assert.deepEqual((await lire('.album .fort')).slice(0, 4), ['Houle', 'Delta', 'Aube', 'Écume']); assert.equal((await lire('.album .fort')).length, 8);
  assert.equal((await lire('.choix-m')).filter(t => t.startsWith('Marée basse')).length, 1); assert.equal(await page.$eval('[aria-label="Lancer Jamais écoutés"]', e => e.disabled), true); await texte(page, 'Dimanche matin\\s*1.titre');
  await pause(1500); assert.deepEqual(envoyees(), [], 'aucun son sans un geste');
  await page.click('[aria-label="Lancer Mix du jour"]'); await texte(page, 'Titre lancé', 2500); await texte(page, 'En lecture\\.'); await amont.arrive(1); assert.deepEqual(envoyees(), ['jouer {"auto":"mix"}']); oublier();
  await page.click('[aria-label="Delta : autres choix"]'); await page.locator('.suites ::-p-text(Lire ensuite)').click(); await texte(page, 'Ce sera lu ensuite\\.'); await pause(500); await amont.arrive(1); assert.deepEqual(envoyees(), ['ensuite {"album":4}']); oublier();
  await page.click('[aria-label="Dimanche matin : autres choix"]'); await page.locator('.suites ::-p-text(Ajouter à la file)').click(); await texte(page, 'Ajouté à la file\\.'); await pause(500); await amont.arrive(1); assert.deepEqual(envoyees(), ['ajouter {"liste":1}']); oublier();
  await page.click('[aria-label="Lancer Lanterne"]'); await pause(500); await amont.arrive(1); assert.deepEqual(envoyees(), ['jouer {"titres":[12]}']); oublier();
  await page.click('.lecteur-carte [aria-label="Mettre en pause"]'); await page.waitForSelector('.lecteur-carte [aria-label="Lire"]', { timeout: 2000 }); await texte(page, 'En pause\\.', 2500); await pause(400); await amont.arrive(1); assert.deepEqual(envoyees(), ['pause {}']); oublier();
  // Changement fait depuis la page existante : l'écran suit en moins de 2 s.
  Object.assign(amont.jeu.docs.lecteur, { etat: 'lecture', titre: { ...amont.jeu.docs.lecteur.titre, id: 9, titre: 'Choisi ailleurs' } }); amont.jouer(); await texte(page, 'Choisi ailleurs', 2000);
  // Le thème choisi revient sur les autres écrans.
  await page.click('.rail a[href="/pieces"]'); await texte(page, 'Rez-de-chaussée|Étage 1'); const ailleurs = await theme(); assert.notEqual(ailleurs, 'sombre');
  // Enceinte débranchée : dit et grisé ; la maison continue.
  Object.assign(amont.jeu.docs.lecteur, { etat: 'absente', titre: null, duree_ms: 0 }); amont.jouer(); await page.click('.rail a[href="/musique"]'); await texte(page, 'L’enceinte n’est pas connectée\\.');
  assert.ok(await page.$$eval('.lancer, .lecteur-carte button', l => l.length > 10 && l.every(e => e.disabled))); assert.deepEqual(envoyees(), []);
  const r = await fetch(`${service.base}/api/v1/maison/musique/autre`); assert.equal(r.status, 404);
};
