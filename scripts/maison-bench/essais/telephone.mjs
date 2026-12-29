// Téléphone : s'abonner, l'essai, une alarme critique annoncée une seule fois, l'abonnement terminé, la page hors ligne.
import { demarrer } from '../pousse.mjs';
export const jeu = 'alarme', preparer = demarrer;
export default async ({ amont, aide, service, ouvrir, texte, dire, assert, pause }) => {
  const recus = async (n, ms = 9000) => { const fin = Date.now() + ms; while (aide.recus.length < n) { if (Date.now() > fin) throw new Error(`${aide.recus.length} message(s) sur ${n}`); await pause(20); } return aide.recus.at(-1); };
  // L'alarme critique du jeu est annoncée avant qu'un téléphone ne s'abonne : elle ne le sera plus.
  for (let i = 0; i < 100 && !service.journal.includes('annoncée à 0 appareil'); i++) await pause(50);
  const page = await ouvrir('/', { largeur: 390, hauteur: 844 }); await page.browserContext().overridePermissions(service.base, ['notifications']); await aide.simuler(page);
  await page.goto(`${service.base}/telephone`); await texte(page, 'Recevoir les alarmes critiques'); await texte(page, 'Elle n’est pas en service');
  await page.click('.btn.plein'); await texte(page, 'Cet appareil est prévenu\\.'); await texte(page, 'cet appareil'); if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/telephone-abonne.png`, fullPage: true });
  const liste = await (await fetch(`${service.base}/api/v1/maison/notifications`)).text(); assert.ok(!liste.includes('envoi') && !liste.includes(aide.abonnement.keys.auth), 'l’adresse de l’appareil ne sort jamais');

  // L'essai : chiffré pour ce téléphone, signé par le service, lisible par personne d'autre.
  await page.click('::-p-xpath(//button[contains(.,"Envoyer un essai")])'); const e = await recus(1); assert.equal(e.erreur, undefined); await texte(page, 'Essai envoyé');
  assert.deepEqual(e.message, { titre: 'Essai', corps: 'Les notifications de la maison arrivent sur cet appareil.', chemin: '/telephone', marque: 'essai' });
  assert.equal(e.jeton.aud, new URL(aide.adresse).origin); assert.ok(e.jeton.exp > Date.now() / 1000 && e.jeton.exp < Date.now() / 1000 + 86400); assert.match(e.jeton.sub, /@example\.com$/);
  assert.deepEqual([e.entetes['content-encoding'], e.entetes.urgency, e.entetes.ttl], ['aes128gcm', 'high', '14400']); assert.equal(e.jeton.cle, JSON.parse(liste).cle);

  // Une alarme critique : une seule fois, même après un redémarrage du service. Une alarme simple : rien.
  amont.lever({ regle: 'simple', description: 'Alarme simple', severite: 'warning' }); const t = Date.now(); amont.lever({ regle: 'grave', description: 'Batterie très chaude', severite: 'critical' });
  const a = await recus(2); dire(`alarme critique reçue en ${((Date.now() - t) / 1000).toFixed(1)} s`); assert.deepEqual([a.message.titre, a.message.corps, a.message.chemin], ['Alarme critique', 'Batterie très chaude', '/alarmes']);
  await service.arreter(); await service.demarrer(); await texte(page, 'Cet appareil est prévenu\\.'); await pause(5000); assert.equal(aide.recus.length, 2, 'ni répétée, ni la simple');

  // Le téléphone la montre, et rien d'autre que la page hors ligne n'est gardé.
  const cdp = await page.createCDPSession(), enregistrements = new Promise(ok => cdp.on('ServiceWorker.workerRegistrationUpdated', x => x.registrations.length && ok(x.registrations[0].registrationId))); await cdp.send('ServiceWorker.enable');
  await cdp.send('ServiceWorker.deliverPushMessage', { origin: service.base, registrationId: await enregistrements, data: JSON.stringify(a.message) });
  const montrees = () => page.evaluate(async () => (await (await navigator.serviceWorker.ready).getNotifications()).map(n => [n.title, n.body, n.data.chemin])); for (let i = 0; i < 100 && !(await montrees()).length; i++) await pause(50);
  assert.deepEqual(await montrees(), [['Alarme critique', 'Batterie très chaude', '/alarmes']]);
  const gardes = await page.evaluate(async () => (await Promise.all((await caches.keys()).map(async n => (await (await caches.open(n)).keys()).map(r => new URL(r.url).pathname)))).flat()); assert.deepEqual(gardes.sort(), ['/hors-ligne.html', '/hors-ligne.js', '/icone.svg', '/socle/design-tokens.css', '/socle/inter.woff2']);

  // Désabonné ailleurs : le service l'apprend et ne lui écrit plus.
  aide.code = 410; await page.click('::-p-xpath(//button[contains(.,"Envoyer un essai")])'); await texte(page, 'n’est plus abonné'); assert.equal(JSON.parse(await (await fetch(`${service.base}/api/v1/maison/notifications`)).text()).appareils.length, 0);

  // Le service n'écrit qu'aux services de notification connus.
  const poster = corps => fetch(`${service.base}/api/v1/maison/notifications`, { method: 'POST', headers: { 'content-type': 'application/json', 'x-santuario': '1' }, body: JSON.stringify(corps) });
  for (const point of ['http://192.0.2.1/', 'https://fcm.googleapis.com.example.org/x', 'https://192.0.2.1/']) assert.equal((await poster({ point, ...aide.abonnement.keys })).status, 422, point);

  // Pi5 arrêté : la page le dit, à la même adresse, puis revient seule.
  await page.evaluate(() => localStorage.setItem('maison.theme', 'sombre')); await service.arreter(); await page.goto(`${service.base}/energie`); await texte(page, 'Le Pi5 ne répond pas\\.'); await texte(page, 'Dernier essai à', 7000); assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), 'sombre');
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.fonts.check('16px "Socle Inter"'))); if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/hors-ligne.png` });
  await service.demarrer(); const r = Date.now(); await page.waitForSelector('.entete h1', { timeout: 9000 }); assert.equal(new URL(page.url()).pathname, '/energie'); dire(`revenue seule en ${((Date.now() - r) / 1000).toFixed(1)} s`);
};
