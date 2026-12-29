// Enceinte : le flux du lecteur n'est ouvert que si on le regarde ; lire, passer, volume ; enceinte débranchée.
export const commandes = true;
export default async ({ amont, service, ouvrir, texte, assert, pause }) => {
  amont.obeir(); const envoyees = () => amont.recu().map(r => `${r.chemin.split('/').pop()} ${r.corps}`), oublier = () => { amont.recu().length = 0; }, direct = () => amont.comptes()['/musique/api/v1/musique/lecteur/direct'] ?? 0;
  const page = await ouvrir('/'); await texte(page, 'Énergie disponible'); await pause(700); assert.equal(direct(), 0, 'personne ne regarde');
  await page.goto(`${service.base}/appareils?appareil=musique:enceinte`); await texte(page, 'Break the Night'); await texte(page, '1:12'); await texte(page, '1 sur 15'); await pause(500); assert.equal(direct(), 1);
  await page.click('.feuille [aria-label="Lire"]'); await page.waitForSelector('.feuille [aria-label="Mettre en pause"]', { timeout: 1000 }); await pause(500); await amont.arrive(1); assert.deepEqual(envoyees(), ['reprendre {}']); oublier();
  await texte(page, '1:1[4-9]', 6000); // la position avance seule
  await page.click('.feuille [aria-label="Titre suivant"]'); await texte(page, 'Deuxième titre', 2500); await page.waitForFunction(() => document.querySelector('.pochette img')?.naturalWidth > 0, { timeout: 4000 }); oublier();
  await page.focus('.feuille [role="slider"][aria-label="Volume"]'); for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowRight'); await texte(page, '4 sur 15'); await pause(700); await amont.arrive(1); assert.deepEqual(envoyees(), ['volume {"volume":4}']);
  // La tuile : lire et mettre en pause, sans ouvrir la feuille.
  await page.keyboard.press('Escape'); oublier(); const tuile = async (nom, apres) => { await page.click(`.tuile [aria-label="${nom}"]`); await page.waitForSelector(`.tuile [aria-label="${apres}"]`, { timeout: 2000 }); };
  await page.goto(`${service.base}/`); await page.waitForSelector('.tuile [aria-label="Mettre la musique en pause"]', { timeout: 5000 }); await tuile('Mettre la musique en pause', 'Lire la musique'); await pause(700); await tuile('Lire la musique', 'Mettre la musique en pause'); await pause(700);
  await amont.arrive(2); assert.deepEqual(envoyees(), ['pause {}', 'reprendre {}']); assert.equal(await page.$('.feuille'), null); await page.goto(`${service.base}/appareils?appareil=musique:enceinte`); await texte(page, 'Deuxième titre');
  Object.assign(amont.jeu.docs, { lecteur: { ...amont.jeu.docs.lecteur, etat: 'pause', titre: null, duree_ms: 0 } }); amont.jouer(); await texte(page, 'Rien ne joue'); assert.equal(await page.$eval('.feuille [aria-label="Lire"]', e => e.disabled), true);
};
