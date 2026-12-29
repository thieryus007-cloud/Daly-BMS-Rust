// Énergie : aucun débordement ni graphique vide, de 360 à 1 920 px, sur chaque onglet et chaque feuille.
const PAGES = ['', '/jour', '/jour?jour=2026-12-26', '/historique', '/historique?periode=mois', '/historique?periode=annee', '/historique?periode=12mois', '/batteries', '/solaire', '/usages', '/synoptique', '?feuille=plan', '/solaire?champ=288', '/usages?appareil=matter:3'], LARGEURS = [360, 390, 768, 820, 1200, 1440, 1920, 360]; // le dernier rétrécit : un dessin ne doit pas retenir la largeur de sa carte
export default async ({ ouvrir, texte, assert, pause }) => {
  await Promise.all([0, 1, 2, 3].map(async k => {
    for (const chemin of PAGES.filter((_, i) => i % 4 === k)) {
      const p = await ouvrir(`/energie${chemin}`); await texte(p, 'Énergie'); await p.waitForSelector('.onglets');
      for (const largeur of LARGEURS) {
        await p.setViewport({ width: largeur, height: 900 }); 
        // Deux images dessinées à cette largeur : au lancement de la série, la première se fait attendre plusieurs secondes.
        await p.evaluate(() => new Promise(f => requestAnimationFrame(() => requestAnimationFrame(f)))); await pause(120);
        const mesurer = () => p.evaluate(() => {
          const l = [['page', document.documentElement.scrollWidth - innerWidth]];
          // Un texte ne sort jamais de sa carte ; les tableaux et les onglets défilent dans leur cadre.
          for (const c of document.querySelectorAll('.carte, .feuille')) { const b = c.getBoundingClientRect(); for (const e of c.querySelectorAll('span, b, h2, a, button, td, i, svg')) { if (e.closest('.cadre-table, .segments, svg svg') || e.closest('.hors-vue')) continue; const r = e.getBoundingClientRect(); if (r.width && r.right > b.right - 8) l.push([e.textContent.slice(0, 30) || e.className.toString(), Math.round(r.right - b.right)]); } }
          return l.filter(x => x[0] === 'page' ? x[1] > 0 : true);
        });
        // Un dessin se refait à sa nouvelle largeur : on juge une fois la page posée.
        let trop = await mesurer(); for (const fin = Date.now() + 1500; trop.length && Date.now() < fin;) { await pause(100); trop = await mesurer(); }
        assert.deepEqual(trop, [], `/energie${chemin} à ${largeur} px`);
        await p.waitForFunction(() => [...document.querySelectorAll('.graphique canvas')].every(c => c.getContext('2d').getImageData(0, 0, c.width, c.height).data.some((v, i) => i % 4 === 3 && v > 0)), { timeout: 3000, polling: 100 }).catch(() => assert.fail(`graphique vide : /energie${chemin} à ${largeur} px`));
      }
      await p.close();
    }
  }));
};
