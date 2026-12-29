// Adresse sécurisée : le certificat du script, les mêmes routes, une autorité qui ne vaut que pour cette adresse.
import { execFileSync } from 'node:child_process';
import { X509Certificate } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { request } from 'node:https';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const SH = ['C:/Program Files/Git/bin/sh.exe', '/bin/sh'].find(existsSync), sh = (...a) => execFileSync(SH, a, { stdio: 'pipe' });
export const preparer = async port => {
  const dossier = mkdtempSync(join(tmpdir(), 'maison-tls-')).replaceAll('\\', '/'), script = fileURLToPath(new URL('../../../contrib/maison/https/certificat.sh', import.meta.url)).replaceAll('\\', '/');
  sh(script, dossier, '127.0.0.1', 'maison-banc.local');
  return { port, dossier, script, configuration: `\n[https]\necoute = "127.0.0.1:${port}"\ndossier = "${dossier}"\n`, arreter: async () => rmSync(dossier, { recursive: true, force: true }) };
};
export default async ({ aide, service, ouvrir, texte, dire, assert }) => {
  const ca = readFileSync(join(aide.dossier, 'autorite.crt')), base = `https://127.0.0.1:${aide.port}`;
  const lire = (chemin, o = {}, corps) => new Promise((ok, non) => { const q = request(base + chemin, { ca, agent: false, ...o }, r => { const l = []; r.on('data', d => { l.push(d); if (o.un) { q.destroy(); ok({ r, corps: Buffer.concat(l) }); } }); r.on('end', () => ok({ r, corps: Buffer.concat(l) })); }); q.on('error', non); q.end(corps); });
  const page = await lire('/energie'); assert.equal(page.r.statusCode, 200); assert.match(page.corps.toString(), /<div id="racine">/); assert.equal(page.r.headers['strict-transport-security'], undefined, 'les autres pages du Pi5 restent en http');
  const h = JSON.parse((await lire('/api/v1/maison/https')).corps); assert.equal(h.port, aide.port); const jours = (new Date(h.expire) - Date.now()) / 86400000; assert.ok(jours > 798 && jours < 801, `${jours} jours`);
  assert.equal(new Date(new X509Certificate(readFileSync(join(aide.dossier, 'serveur.crt'))).validTo).toISOString().slice(0, 10), h.expire);
  const flux = await lire('/api/v1/maison/direct?sujets=points', { un: true }); assert.match(flux.corps.toString(), /^event: bonjour/m);
  assert.deepEqual((await lire('/maison.crt')).corps, new X509Certificate(ca).raw); assert.deepEqual(Buffer.from(await (await fetch(`${service.base}/maison.crt`)).arrayBuffer()), new X509Certificate(ca).raw, 'à prendre sur l’adresse simple');
  const ecrire = origin => lire('/api/v1/maison/preferences/masques', { method: 'PUT', headers: { 'content-type': 'application/json', 'x-santuario': '1', origin } }, '{"version":0,"valeur":[]}');
  assert.equal((await ecrire('https://ailleurs.example')).r.statusCode, 403); assert.equal((await ecrire(base)).r.statusCode, 200);

  // Sans le certificat : refus. Avec lui, l'autorité n'ouvre aucun autre site.
  await assert.rejects(lire('/', { ca: undefined }), /self.signed|unable to/i);
  writeFileSync(join(aide.dossier, 'autre.cnf'), 'subjectAltName = DNS:example.com\nextendedKeyUsage = serverAuth\n');
  const autre = `cd "$1" && openssl req -new -key serveur.key -config "$2" -out a.csr && openssl x509 -req -in a.csr -CA autorite.crt -CAkey autorite.key -set_serial 9 -days 9 -extfile autre.cnf -out autre.crt && ! openssl verify -CAfile autorite.crt autre.crt`;
  writeFileSync(join(aide.dossier, 'nom.cnf'), '[req]\nprompt = no\ndistinguished_name = n\n[n]\nCN = Autre\n'); let dit; try { sh('-c', `${autre} 2>&1`, 'sh', aide.dossier, 'nom.cnf'); dit = 'refusé'; } catch (e) { dit = String(e.stdout); } assert.equal(dit, 'refusé', 'example.com signé par cette autorité');

  // Vingt connexions qui ne disent rien ne retardent pas la suivante.
  const muettes = Array.from({ length: 20 }, () => connect(aide.port, '127.0.0.1').on('error', () => {})), t = Date.now(); await lire('/'); dire(`page en ${Date.now() - t} ms malgré vingt connexions muettes`); assert.ok(Date.now() - t < 1000); muettes.forEach(m => m.destroy());

  // Refaire le certificat garde l'autorité : les téléphones n'ont rien à refaire.
  sh(aide.script, aide.dossier, '127.0.0.1', 'maison-banc.local'); assert.deepEqual(readFileSync(join(aide.dossier, 'autorite.crt')), ca); await service.arreter(); await service.demarrer(); assert.equal((await lire('/')).r.statusCode, 200);

  // Dans le navigateur : les liens vers les pages existantes restent en http, le synoptique devient un lien.
  const p = await ouvrir('/telephone'); await texte(p, 'Télécharger le certificat'); assert.equal(await p.$eval('a[href^="https:"]', a => a.href), `${base}/telephone`);
  if (process.env.CAPTURES) { await p.screenshot({ path: `${process.env.CAPTURES}/telephone-1440.png` }); await p.setViewport({ width: 390, height: 844 }); await p.screenshot({ path: `${process.env.CAPTURES}/telephone-390.png`, fullPage: true }); await p.setViewport({ width: 1440, height: 900 }); }
  const cdp = await p.createCDPSession(); await cdp.send('Security.setIgnoreCertificateErrors', { ignore: true });
  await p.goto(`${base}/telephone`); await texte(p, 'Cet appareil l’utilise\\.'); await texte(p, `http://127\\.0\\.0\\.1:${new URL(service.base).port}/telephone`); if (process.env.CAPTURES) await p.screenshot({ path: `${process.env.CAPTURES}/telephone-https.png` });
  await p.goto(`${base}/energie/synoptique`); await texte(p, 'Ouvrir dans un onglet'); assert.equal(await p.$('iframe'), null); assert.match(await p.$eval('a[target=_blank]', a => a.href), /^http:\/\/127\.0\.0\.1:8080\//);
};
