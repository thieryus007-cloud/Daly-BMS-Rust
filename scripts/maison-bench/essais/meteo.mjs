// Météo (ecrans/14-meteo.md) : formule complète, gratuite, clé absente puis posée sans redémarrage, clé refusée ; la clé ne sort jamais.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { demarrer } from '../meteo.mjs';

const CLE = 'cle-d-essai-0123456789';
export const duree = 90000;
export const preparer = async port => {
  const o = await demarrer(port, 1798376400), dossier = mkdtempSync(join(tmpdir(), 'maison-meteo-')), fichier = join(dossier, 'cle');
  return { ...o, poser: t => writeFileSync(fichier, `${t}\n`), configuration: `\n[meteo]\nsource = "${o.adresse}"\ncle = "${fichier.replaceAll('\\', '/')}"\nlatitude = 72.34567\nlongitude = -1.98765\n`, arreter: () => { o.arreter(); rmSync(dossier, { recursive: true, force: true }); } };
};
export default async ({ aide, service, ouvrir, texte, assert, dire, pause }) => {
  const sujet = async () => (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=meteo`)).json()).meteo, large = p => p.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  const page = await ouvrir('/meteo'); await texte(page, 'La clé OpenWeatherMap n’est pas encore posée'); assert.equal(aide.recu.length, 0, 'sans clé, rien n’est demandé');
  aide.poser(CLE); const t0 = Date.now(); await texte(page, 'Pluie probable vers 18 h', 35000); dire(`clé posée, météo affichée en ${((Date.now() - t0) / 1000).toFixed(0)} s, sans redémarrage`);
  assert.deepEqual([aide.recu[0].chemin, aide.recu[0].lat, aide.recu[0].lon, aide.recu.length], ['/data/3.0/onecall', '72.35', '-1.99', 1], 'position au centième de degré');
  for (const t of ['Peu nuageux', '9,4 °C', 'Ressenti 7,8 °C', '15 km/h, nord-ouest', '8 jours à venir', 'Demain', 'soleil \\d+', 'Gel attendu demain vers', 'Vent fort', 'Attachez ce qui peut']) await texte(page, t);
  assert.equal(await page.$$eval('.heures-m li', l => l.length), 24); assert.equal(await page.$$eval('.jour-m', l => l.length), 8); assert.ok(await large(page));
  await page.waitForSelector('canvas'); await pause(600);
  if (process.env.CAPTURES) await page.screenshot({ path: join(process.env.CAPTURES, 'meteo-1440.png'), fullPage: true });
  await page.evaluate(() => [...document.querySelectorAll('.segments button')].find(b => b.textContent === 'Pluie').click()); await texte(page, 'Pluie');
  const tel = await ouvrir('/meteo', { largeur: 390 }); await texte(tel, '8 jours à venir'); assert.ok(await large(tel), 'téléphone : déborde');
  const prevu = (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=synthese`)).json()).synthese.energie.soleil_prevu_kwh; await texte(tel, `soleil ${prevu.toFixed(1).replace('.', ',')}`); // le nombre de l'Accueil
  if (process.env.CAPTURES) await tel.screenshot({ path: join(process.env.CAPTURES, 'meteo-390.png'), fullPage: true });
  const accueil = await ouvrir('/'); await accueil.waitForSelector('a.dehors svg'); await accueil.click('a.dehors'); await accueil.waitForFunction(() => location.pathname === '/meteo');
  // Formule gratuite après un redémarrage, puis clé refusée : l'écran le dit et garde ce qu'il montrait.
  // (Latitude au-delà de 60 : ses chiffres ne peuvent pas être pris pour les secondes d'une heure du journal.)
  aide.etat.formule = 'gratuit'; await service.arreter(); await service.demarrer(); await texte(page, '[45] jours à venir', 20000); let m = await sujet(); assert.deepEqual([m.pas_h, m.maintenant.uv, m.alertes.length], [3, null, 0]); assert.ok(await large(page));
  assert.ok(!service.journal.includes(CLE) && !service.journal.includes('72.34') && !JSON.stringify(m).includes(CLE), 'ni clé ni position dans le journal ou vers les pages');
  aide.etat.formule = 'refus'; await service.arreter(); await service.demarrer(); await texte(page, 'refuse la clé', 20000); assert.equal((await sujet()).etat, 'cle_refusee');
};
