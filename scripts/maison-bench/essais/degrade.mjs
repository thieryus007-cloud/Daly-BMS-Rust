// Accueil sans prévision récente, avec des appareils injoignables : rien d'inventé, rien de cassé.
export const jeu = 'degrade';
export default async ({ ouvrir, texte, assert }) => {
  const p = await ouvrir('/');
  await texte(p, 'Cinq points à regarder'); await texte(p, 'Prévision indisponible'); await texte(p, 'dehors, estimé'); await texte(p, 'Et 2 autres');
  assert.equal(await p.$eval('.ruban .carre', () => true).catch(() => false), false, 'pas de fourchette sans prévision');
  await p.locator('.suite').click(); await texte(p, 'Entrée ne répond plus');
};
