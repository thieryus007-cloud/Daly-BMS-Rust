// Faux service de notification et faux téléphone : reçoit ce que le service envoie, contrôle la signature et déchiffre avec
// la bibliothèque de Node, sans rien partager avec le code du service (RFC 8291 et RFC 8292).
import { createDecipheriv, createECDH, createPublicKey, hkdfSync, randomBytes, verify } from 'node:crypto';
import { createServer } from 'node:http';

const b64 = x => Buffer.from(x).toString('base64url'), de = x => Buffer.from(x, 'base64url');

export async function demarrer(port) {
  const telephone = createECDH('prime256v1'), secret = randomBytes(16), recus = [], s = { recus, code: 201 }; telephone.generateKeys();
  const mienne = telephone.getPublicKey(), adresse = `http://127.0.0.1:${port}/envoi/abc`;

  const dechiffrer = corps => {
    const sel = corps.subarray(0, 16), taille = corps.readUInt32BE(16), sienne = corps.subarray(21, 21 + corps[20]), bloc = corps.subarray(21 + corps[20]);
    const deriver = (cle, s, quoi, n) => Buffer.from(hkdfSync('sha256', cle, s, quoi, n));
    const commun = deriver(telephone.computeSecret(sienne), secret, Buffer.concat([Buffer.from('WebPush: info\0'), mienne, sienne]), 32);
    const d = createDecipheriv('aes-128-gcm', deriver(commun, sel, 'Content-Encoding: aes128gcm\0', 16), deriver(commun, sel, 'Content-Encoding: nonce\0', 12));
    d.setAuthTag(bloc.subarray(-16)); const clair = Buffer.concat([d.update(bloc.subarray(0, -16)), d.final()]);
    if (clair.at(-1) !== 2 || bloc.length > taille) throw new Error('fin de bloc');
    return JSON.parse(clair.subarray(0, -1));
  };
  /** Contenu signé, si la signature est bien celle de la clé annoncée. */
  const jeton = entete => {
    const [, t, k] = /^vapid t=([^,]+), k=(.+)$/.exec(entete), [a, b, sceau] = t.split('.'), p = de(k);
    const cle = createPublicKey({ format: 'jwk', key: { kty: 'EC', crv: 'P-256', x: b64(p.subarray(1, 33)), y: b64(p.subarray(33)) } });
    if (!verify('sha256', Buffer.from(`${a}.${b}`), { key: cle, dsaEncoding: 'ieee-p1363' }, de(sceau))) throw new Error('signature');
    return { cle: k, ...JSON.parse(de(b)) };
  };
  const serveur = createServer((q, r) => {
    const morceaux = []; q.on('data', d => morceaux.push(d)); q.on('end', () => {
      try { recus.push({ chemin: q.url, entetes: q.headers, jeton: jeton(q.headers.authorization), message: dechiffrer(Buffer.concat(morceaux)) }); } catch (e) { recus.push({ erreur: String(e) }); }
      r.writeHead(s.code).end();
    });
  });
  await new Promise(ok => serveur.listen(port, '127.0.0.1', ok));
  /** Dans la page : l'abonnement est celui du faux téléphone, sans passer par Internet. */
  const abonnement = { endpoint: adresse, keys: { p256dh: b64(mienne), auth: b64(secret) } };
  const simuler = page => page.evaluateOnNewDocument(j => {
    const faire = () => ({ toJSON: () => j, unsubscribe: async () => { localStorage.removeItem('essai.abonne'); return true; } });
    PushManager.prototype.getSubscription = async () => (localStorage.getItem('essai.abonne') ? faire() : null);
    PushManager.prototype.subscribe = async o => { if (o.applicationServerKey.length !== 65 || !o.userVisibleOnly) throw new Error('clé'); localStorage.setItem('essai.abonne', '1'); return faire(); };
  }, abonnement);
  return Object.assign(s, { adresse, abonnement, simuler, arreter: () => new Promise(ok => { serveur.close(ok); serveur.closeAllConnections(); }), configuration: '\n[notifications]\nhotes = ["fcm.googleapis.com", "127.0.0.1"]\n' });
}
