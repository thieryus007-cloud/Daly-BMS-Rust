// Énergie, quelques minutes après minuit : presque rien n'est mesuré, tout doit rester lisible.
export const jeu = 'minuit';
export default async ({ ouvrir, texte, assert, dire }) => {
  const parts = p => p.$$eval('.part', l => l.map(x => parseFloat(x.textContent) || 0).reduce((a, b) => a + b, 0));
  await Promise.all([
    async () => { const p = await ouvrir('/energie'); await texte(p, 'La maison vit sur la batterie'); await texte(p, 'aujourd’hui'); assert.ok(Math.abs(await parts(p) - 100) <= 2, `parts : ${await parts(p)} %`); await p.close(); },
    async () => {
      const p = await ouvrir('/energie/jour'); await texte(p, 'Lundi 28 décembre'); await texte(p, 'connu demain'); await p.waitForSelector('.ruban svg'); await p.locator('a[aria-label="Jour précédent"]').click();
      await texte(p, 'Dimanche 27 décembre'); await texte(p, 'prête dans la nuit, vers 1 h'); await p.close();
    },
    async () => {
      const p = await ouvrir('/energie/solaire'); await p.waitForSelector('[data-etat=pret]'); await texte(p, 'Prévu'); await p.locator('button ::-p-text(Voir le tableau), button::-p-text(Voir le tableau)').click(); await p.waitForSelector('tbody tr');
      const n = await p.$$eval('tbody tr', l => l.length); assert.ok(n > 80, `${n} quarts d’heure`); dire(`soleil prévu : ${n} quarts d’heure à 00:20`); await p.close();
    },
    async () => { const p = await ouvrir('/energie/historique'); await texte(p, '28 décembre – 3 janvier'); await p.waitForSelector('[data-etat=pret]'); await p.close(); },
  ].map(f => f()));
};
