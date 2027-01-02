// Écran Système, appareils du réseau : connus, noms, fermeture à l'essai, confirmation, refus. Le banc tient le rôle de santuario-pare-feu.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export const commandes = true;
export const preparer = async (_, amont) => {
  const d = mkdtempSync(join(tmpdir(), 'maison-reseau-')).replaceAll('\\', '/'), t = () => amont.jeu.maintenant();
  mkdirSync(join(d, 'demandes'));
  const un = (id, x = {}) => ({ id, connu: false, adresse: '192.0.2.7', nom_reseau: null, privee: true, present: true, premier_ts: t() - 86400000, dernier_ts: t() - 60000, refuse_ts: null, services: ['Application'], ...x });
  /** Ce que fait l'assistant du Pi5 : appliquer le choix, puis noter l'état. */
  const suivre = (plus = {}) => {
    let p = {}; try { p = JSON.parse(readFileSync(join(d, 'demandes/politique.json'), 'utf8')); } catch { /* aucun choix */ }
    const ferme = (p.connus ?? []).length > 0 && (p.mode === 'ferme' || (p.mode === 'essai' && t() < p.jusqua * 1000));
    writeFileSync(join(d, 'etat.json'), JSON.stringify({ ts: t(), mode: p.mode ?? 'observation', ferme, jusqua_ts: p.mode === 'essai' && ferme ? p.jusqua * 1000 : null, essai_expire: p.mode === 'essai' && !ferme, erreur: null, appareils: [un('a1'), un('b2', { adresse: '192.0.2.8', nom_reseau: 'tele-salon', privee: false, services: ['Partage de musique'], ...plus })] }));
    return p;
  };
  suivre();
  return { d, suivre, t, configuration: `[reseau]\netat = "${d}/etat.json"\ndemandes = "${d}/demandes"\n`, arreter: async () => rmSync(d, { recursive: true, force: true }) };
};
export default async ({ aide: { suivre, t }, service, ouvrir, texte, assert, pause }) => {
  const page = await ouvrir('/systeme'), photo = async n => { if (process.env.CAPTURES) await page.screenshot({ path: `${process.env.CAPTURES}/${n}.png`, fullPage: true }); };
  const appuyer = motif => page.evaluate(m => { const b = [...document.querySelectorAll('button')].find(x => new RegExp(m).test(x.getAttribute('aria-label') ?? x.innerText) && !x.disabled); if (!b) throw new Error(`bouton ${m}`); b.click(); }, motif);
  const api = (chemin, methode, corps) => fetch(`${service.base}/api/v1/maison/reseau/${chemin}`, { method: methode, headers: { 'X-Santuario': '1', 'Content-Type': 'application/json' }, body: JSON.stringify(corps) });
  const ferme = () => page.$$eval('button', l => l.find(b => b.innerText.startsWith('Réserver'))?.disabled);

  await texte(page, 'Ouvert à tous ceux du réseau'); await texte(page, 'Téléphone ou ordinateur'); await texte(page, 'tele-salon'); assert.equal(await ferme(), true, 'sans appareil connu, rien à fermer');

  // Un nom, puis « Connu » : le choix est écrit pour l'assistant.
  await appuyer('^Nommer Téléphone'); await page.waitForSelector('.nommer input'); await page.type('.nommer input', 'iPhone'); await appuyer('^Garder$'); await texte(page, 'iPhone');
  await appuyer('^iPhone est connu'); await texte(page, 'Connus \\(1\\)'); assert.deepEqual(suivre().connus, ['a1']); await photo('reseau-ouvert');

  // Fermer : ce qui serait perdu est dit avant ; c'est un essai.
  assert.equal((await api('mode', 'POST', { mode: 'ferme' })).status, 409, 'jamais fermé sans essai');
  await appuyer('^Réserver'); await texte(page, 'Un appareil vu cette semaine perdrait l’accès : tele-salon'); await photo('reseau-fenetre'); await appuyer('^Fermer à l’essai'); await texte(page, 'Votre choix s’applique');
  const p = suivre(); assert.equal(p.mode, 'essai'); assert.ok(Math.abs(p.jusqua * 1000 - t() - 600000) < 5000); await texte(page, 'Fermé à l’essai jusqu’à'); await photo('reseau-essai');
  await appuyer('^Tout marche'); await pause(300); assert.equal(suivre().mode, 'ferme'); await texte(page, 'Réservé aux appareils connus\\. Un inconnu');

  // Un refus se voit ici et dans « À traiter ».
  suivre({ refuse_ts: t() - 1000 }); await texte(page, 'Refusé \\d\\d:\\d\\d'); const accueil = await ouvrir('/'); await texte(accueil, 'Appareil inconnu refusé : tele-salon');
  await page.bringToFront(); await page.setViewport({ width: 390, height: 844, isMobile: true, hasTouch: true }); await pause(400); await photo('reseau-390'); assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'rien ne déborde');
  await appuyer('^Rouvrir'); await pause(300); assert.equal(suivre().mode, 'observation'); await texte(page, 'Ouvert à tous ceux du réseau');
  for (const [chemin, methode, corps, code] of [['appareils/zz', 'PUT', { connu: true }, 404], ['mode', 'POST', { mode: 'autre' }, 422]]) assert.equal((await api(chemin, methode, corps)).status, code);
  assert.equal((await fetch(`${service.base}/api/v1/maison/reseau/mode`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"mode":"observation"}' })).status, 403, 'sans l’en-tête des écrans');
};
