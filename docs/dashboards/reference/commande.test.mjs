/**
 * Test des commandes côté page (commande.ts), réseau et horloge simulés.
 * Seul : comme direct.test.mjs (tsc vers `essai/`, puis `node --test essai/*.test.mjs`).
 * Dans le projet : `ui/src/commande.test.ts` avec vitest. Garder tous les cas.
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { Commandes } from './commande.js';

function banc(reponse = { status: 202, corps: {} }) {
  let t = 0, n = 0, suivi = () => {}; const minuteries = new Map(), envois = [];
  const lien = { etat: 'direct', surCommande: (f) => { suivi = f; return () => {}; } };
  const o = {
    poster: async (c) => { envois.push(c); if (reponse.panne) throw new Error('réseau'); return { status: reponse.status, json: async () => reponse.corps }; },
    apres: (ms, f) => { minuteries.set(++n, [t + ms, f]); return n; }, annuler: (i) => minuteries.delete(i), hasard: () => `c${++n}`,
  };
  const attendre = async () => { for (let i = 0; i < 6; i++) await null; };
  const avancer = async (ms) => { const fin = t + ms; for (;;) { const p = [...minuteries].filter(([, [q]]) => q <= fin).sort((a, b) => a[1][0] - b[1][0])[0]; if (!p) break; minuteries.delete(p[0]); t = p[1][0]; p[1][1](); await attendre(); } t = fin; };
  const c = new Commandes(lien, o);
  return { c, lien, envois, avancer, attendre, etape: () => c.etat('matter:2', 'on').etape, dire: (etat, x = {}) => suivi({ objet: 'matter:2', cle: 'on', id_client: envois.at(-1)?.id_client, etat, message: null, ...x }) };
}

test('demande immédiate, puis confirmation', async () => {
  const b = banc(); let vus = 0; b.c.ecouter('matter:2', 'on', () => vus++);
  const p = b.c.envoyer('matter:2', 'on', true); assert.equal(b.etape(), 'demande');
  b.dire('confirmee', { id_client: 'autre' }); assert.equal(b.etape(), 'demande');           // commande d'un autre écran
  b.dire('confirmee'); assert.equal(b.etape(), 'repos');                                      // avant même le 202
  await p; assert.equal(b.etape(), 'repos'); assert.equal(vus, 2);
  assert.deepEqual([b.envois[0].objet, b.envois[0].cle, b.envois[0].valeur], ['matter:2', 'on', true]);
});

test('refus du service, puis nouvel essai', async () => {
  const b = banc({ status: 403, corps: { erreur: 'Frigo 3 reste toujours alimenté.' } });
  await b.c.envoyer('matter:2', 'on', false); assert.deepEqual(b.c.etat('matter:2', 'on'), { etape: 'echec', voulu: false, message: 'Frigo 3 reste toujours alimenté.' });
  b.c.reessayer('matter:2', 'on'); assert.equal(b.etape(), 'demande'); await b.attendre(); assert.equal(b.envois.length, 2);
  await b.avancer(30000); assert.equal(b.etape(), 'repos', 'un échec s\'efface seul');
});

test('panne, liaison coupée, silence', async () => {
  const b = banc({ panne: true }); await b.c.envoyer('matter:2', 'on', true); assert.equal(b.c.etat('matter:2', 'on').message, 'Le service ne répond pas.');
  const s = banc(); s.lien.etat = 'coupe'; await s.c.envoyer('matter:2', 'on', true); assert.equal(s.envois.length, 0); assert.equal(s.etape(), 'echec');
  const q = banc(); await q.c.envoyer('matter:2', 'on', true); await q.avancer(44000); assert.equal(q.etape(), 'demande'); await q.avancer(2000); assert.equal(q.etape(), 'echec');
});

test('la dernière demande l\'emporte, le double geste ne compte qu\'une fois', async () => {
  const b = banc(); await b.c.envoyer('matter:2', 'on', true); await b.c.envoyer('matter:2', 'on', true); assert.equal(b.envois.length, 1);
  const premiere = b.envois[0].id_client; await b.c.envoyer('matter:2', 'on', false); assert.equal(b.envois.length, 2);
  b.dire('sans_confirmation', { id_client: premiere }); assert.equal(b.etape(), 'demande'); b.dire('refusee', { message: 'non' }); assert.equal(b.c.etat('matter:2', 'on').message, 'non');
});

test('issue attendue, et commande cédée à un autre écran', async () => {
  const b = banc(), dits = []; b.c.surFin = (s) => dits.push(s.etat);
  await b.c.envoyer('matter:2', 'on', false); const p = b.c.finie('matter:2', 'on'); b.dire('confirmee'); assert.equal(await p, true);
  await b.c.envoyer('matter:2', 'on', true); const q = b.c.finie('matter:2', 'on'); b.dire('sans_confirmation', { message: 'Pas de réponse' }); assert.equal(await q, false);
  await b.c.envoyer('matter:2', 'on', false); b.dire('sans_confirmation', { message: 'remplacée' }); assert.equal(b.etape(), 'repos'); assert.deepEqual(dits, ['confirmee', 'sans_confirmation']);
});

test('un nouveau geste efface l\'échec d\'un autre réglage du même appareil', async () => {
  const b = banc(); await b.c.envoyer('matter:2', 'on', false); b.dire('sans_confirmation', { message: 'Pas de réponse' }); await b.c.envoyer('matter:7', 'on', true);
  assert.equal(b.c.etat('matter:2', 'on').etape, 'echec', 'un autre appareil n\'y change rien');
  await b.c.envoyer('matter:2', 'brightness_pct', 40); assert.deepEqual([b.c.etat('matter:2', 'on').etape, b.c.etat('matter:2', 'brightness_pct').etape], ['repos', 'demande']);
});

test('un nouveau geste efface l\'échec d\'un autre réglage du même appareil', async () => {
  const b = banc(); await b.c.envoyer('matter:2', 'on', false); b.dire('sans_confirmation', { message: 'Pas de réponse' }); await b.c.envoyer('matter:7', 'on', true);
  assert.equal(b.c.etat('matter:2', 'on').etape, 'echec', 'un autre appareil n\'y change rien');
  await b.c.envoyer('matter:2', 'brightness_pct', 40); assert.deepEqual([b.c.etat('matter:2', 'on').etape, b.c.etat('matter:2', 'brightness_pct').etape], ['repos', 'demande']);
});

test('gestes regroupés', async () => {
  const b = banc(), g = (v) => b.c.regrouper(700, 'toshiba:Shorai-31', 'reglage', v);
  g({ target_temp: 20 }); await b.avancer(300); g({ target_temp: 21 }); g({ preset: 'eco' }); await b.avancer(690); assert.equal(b.envois.length, 0);
  await b.avancer(20); assert.deepEqual(b.envois.map((e) => e.valeur), [{ target_temp: 21, preset: 'eco' }]);
});

test('gestes regroupés : montrés tout de suite, envoyés une fois, réunis avec un réglage encore en vol', async () => {
  const b = banc(), lire = () => b.c.etat('toshiba:x', 'reglage'), regler = (v) => b.c.regrouper(700, 'toshiba:x', 'reglage', v);
  regler({ target_temp: 19 }); assert.deepEqual([lire().etape, lire().voulu], ['demande', { target_temp: 19 }]);
  await b.avancer(400); regler({ target_temp: 18 }); await b.avancer(400); assert.equal(b.envois.length, 0); await b.avancer(400); assert.deepEqual(b.envois.map((e) => e.valeur), [{ target_temp: 18 }]);
  regler({ preset: 'eco' }); await b.avancer(700); assert.deepEqual(b.envois[1].valeur, { target_temp: 18, preset: 'eco' });
  b.dire('confirmee', { objet: 'toshiba:x', cle: 'reglage' }); assert.equal(lire().etape, 'repos');
  regler({ fan: 'low' }); await b.avancer(700); assert.deepEqual(b.envois[2].valeur, { fan: 'low' }, 'confirmé : le nouveau réglage part seul');
});
