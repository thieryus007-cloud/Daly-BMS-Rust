// Relevés : abonnements MQTT précis, source en panne puis revenue, agrégats journaliers.
export default async ({ amont, service, ouvrir, texte, assert, pause }) => {
  // Agrégats : la veille est rattrapée dès le démarrage, le jour en cours est calculé.
  for (let i = 0; i < 40 && !/jour\(s\) écrit/.test(service.journal); i++) await pause(500);
  const { jours } = await (await fetch(`${service.base}/api/v1/maison/energie/jours`)).json(), veille = jours.at(-2), jour = jours.at(-1);
  assert.deepEqual([jours.length, veille.complet, jour.complet, veille.valeurs.pv_kwh, jour.valeurs.pv_kwh > 0], [7, true, false, amont.jeu.docs.energie.veille['max_over_time(solar_yield_kwh[Ns])'], true]);

  // Source en panne pendant qu'un écran l'affiche : « lente » après 3 échecs, les autres continuent (« muette » : test Rust).
  const abonnements = amont.abonnements(); assert.ok(abonnements.length >= 3 && !abonnements.includes('santuario/#'), 'abonnements MQTT');
  const etat = async () => Object.fromEntries((await (await fetch(`${service.base}/api/v1/maison/etat`)).json()).sources.map(s => [s.nom, s.etat]));
  await texte(await ouvrir('/composants'), 'Allumée');
  amont.panne({ source: 'hr', genre: 'coupe' }); await pause(8000);
  assert.deepEqual(await etat(), { 'daly-bms-server': 'ok', 'home-rules': 'lente', 'energy-manager': 'ok' });
  amont.panne({ source: 'hr' }); await pause(3000);
  assert.equal((await etat())['home-rules'], 'ok');
};
