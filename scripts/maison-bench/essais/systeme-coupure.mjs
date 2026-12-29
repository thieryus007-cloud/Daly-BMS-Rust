// Un service entier s'arrête : l'écran Système le dit en moins de 60 s (muet après 45 s sans réponse).
export const duree = 80000;
export default async ({ amont, ouvrir, texte, dire, assert }) => {
  const page = await ouvrir('/systeme'); await texte(page, 'Tout fonctionne\\.'); const t = Date.now(); amont.panne({ source: 'em', genre: 'coupe' });
  await texte(page, '« Règles d’énergie » ne répond plus\\.', 60000); dire(`vu en ${((Date.now() - t) / 1000).toFixed(1)} s`);
  assert.ok((await page.$$eval('.vie.muet', l => l.map(e => e.innerText.replace(/\s+/g, ' ').trim()))).some(x => /^Règles d’énergie Muet depuis \d\d:\d\d$/.test(x)));
};
