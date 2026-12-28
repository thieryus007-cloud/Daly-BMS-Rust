/**
 * Test du client du flux direct (direct.ts), horloge, EventSource et réseau simulés.
 *
 * Seul, sans projet :
 *   tsc --strict --target es2022 --module es2022 --moduleResolution bundler \
 *       --lib es2022,dom,dom.iterable --outDir essai direct.ts types.ts
 *   cp direct.test.mjs essai/ && echo '{"type":"module"}' > essai/package.json && node --test essai/*.test.mjs
 *
 * Dans le projet : `ui/src/direct.test.ts`, avec `import { test } from 'vitest'` et
 * `import { Direct } from './direct'`. Garder tous les cas.
 */
import test from 'node:test';
import assert from 'node:assert/strict';
import { Direct } from './direct.js';

/** Horloge, EventSource et réseau simulés. */
function banc() {
  let t = 1000, n = 0; const minuteries = new Map(), flux = [], envois = [];
  let reponse = 204;
  const o = {
    creer: (url) => { const l = {}; const es = { url, ferme: false, close() { this.ferme = true; }, addEventListener: (k, f) => { l[k] = f; }, emettre: (k, d) => l[k]?.({ data: JSON.stringify(d) }) }; flux.push(es); return es; },
    envoyer: async (url, corps) => { envois.push([url, corps.sujets]); return { status: reponse }; },
    apres: (ms, f) => { minuteries.set(++n, [t + ms, f]); return n; }, annuler: (i) => minuteries.delete(i), maintenant: () => t,
  };
  const avancer = async (ms) => { const fin = t + ms; for (;;) { const p = [...minuteries].filter(([, [q]]) => q <= fin).sort((a, b) => a[1][0] - b[1][0])[0]; if (!p) break; minuteries.delete(p[0]); t = p[1][0]; p[1][1](); await null; await null; } t = fin; };
  return { o, flux, envois, avancer, repondre: (s) => { reponse = s; } };
}
const v = (x, q = 'mesuree') => ({ v: x, q, ts: 1, d: true });

test('une connexion, sujets regroupés, valeurs par point', async () => {
  const b = banc(), d = new Direct('/x', b.o); let vu = 0, autre = 0;
  d.suivre('points'); d.suivre('synthese', 'points'); await b.avancer(30);
  assert.deepEqual(b.flux.map((f) => f.url), ['/x/direct?sujets=points,synthese']);
  d.ecouter('p:a/x', () => vu++); d.ecouter('p:b/y', () => autre++);
  b.flux[0].emettre('bonjour', { id: 7, version: '1', ts: 9000 }); assert.deepEqual([d.etat, d.decalage], ['direct', 9000 - 1030]);
  b.flux[0].emettre('instantane', { sujet: 'points', donnees: { 'a/x': v(1), 'b/y': v(2) } });
  const ref = d.point('b/y');
  b.flux[0].emettre('delta', { sujet: 'points', ts: 5000, donnees: { 'a/x': v(3) } });
  assert.deepEqual([vu, autre, d.point('a/x').v, d.point('b/y') === ref, d.decalage], [2, 1, 3, true, 5000 - 1030]);
  b.flux[0].emettre('delta', { sujet: 'points', ts: 5000, donnees: { 'b/y': null } }); assert.equal(d.point('b/y'), undefined);
});

test('changer d\'écran change les sujets sans rouvrir', async () => {
  const b = banc(), d = new Direct('/x', b.o); const fin = d.suivre('synthese'); await b.avancer(30);
  b.flux[0].emettre('bonjour', { id: 7, version: '1', ts: 9000 });
  d.suivre('clim'); fin(); fin(); await b.avancer(30); assert.deepEqual(b.envois, []);          // délai de grâce
  await b.avancer(2000); assert.deepEqual(b.envois, [['/x/direct/7/sujets', 'clim']]); assert.equal(b.flux.length, 1);
  b.repondre(404); d.suivre('eau'); await b.avancer(100); assert.equal(b.flux.length, 2);         // service redémarré
  assert.equal(b.flux[1].url, '/x/direct?sujets=clim,eau'); assert.ok(b.flux[0].ferme);
});

test('coupure : reprise espacée, dernières valeurs gardées, version changée', async () => {
  const b = banc(), d = new Direct('/x', b.o); d.suivre('points'); await b.avancer(30);
  b.flux[0].emettre('bonjour', { id: 1, version: '1', ts: 9000 }); b.flux[0].emettre('instantane', { sujet: 'points', donnees: { 'a/x': v(1) } });
  b.flux[0].onerror(); assert.equal(d.etat, 'coupe'); assert.equal(d.point('a/x').v, 1);
  await b.avancer(1000); assert.equal(b.flux.length, 2); b.flux[1].onerror(); await b.avancer(1900); assert.equal(b.flux.length, 2);
  await b.avancer(100); assert.equal(b.flux.length, 3); b.flux[2].emettre('bonjour', { id: 2, version: '2', ts: 9000 });
  assert.deepEqual([d.etat, d.versionChangee], ['direct', true]);
});

test('onglet caché : fermé après 60 s, rouvert aussitôt visible ; page quittée : fermé aussitôt', async () => {
  const b = banc(), d = new Direct('/x', b.o); d.suivre('points'); await b.avancer(30); b.flux[0].emettre('bonjour', { id: 1, version: '1', ts: 9000 });
  d.visible(false); await b.avancer(59000); assert.ok(!b.flux[0].ferme); d.visible(true); await b.avancer(5000); assert.equal(b.flux.length, 1);
  d.visible(false); await b.avancer(60000); assert.ok(b.flux[0].ferme); await b.avancer(600000); assert.equal(b.flux.length, 1);
  d.visible(true); await b.avancer(10); assert.equal(b.flux.length, 2);
  d.quitter(); assert.ok(b.flux[1].ferme); await b.avancer(600000); assert.equal(b.flux.length, 2); d.visible(true); await b.avancer(10); assert.equal(b.flux.length, 3);
});
