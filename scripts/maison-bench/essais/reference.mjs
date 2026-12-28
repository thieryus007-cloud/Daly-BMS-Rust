// Synthèse du service comparée aux calculs de référence (docs/dashboards/outils/reference_calculs.py), sur trois jeux.
import { execFile } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { demarrer } from '../amont.mjs';
import { lancer } from '../service.mjs';

const OUTIL = fileURLToPath(new URL('../../../docs/dashboards/outils/reference_calculs.py', import.meta.url));
const python = env => new Promise((ok, non) => execFile('python', ['-X', 'utf8', OUTIL], { env: { ...process.env, ...env }, encoding: 'utf8' }, (e, t, err) => (e ? non(new Error(err)) : ok(t.split(/\r?\n/)))));
const net = t => t.replace(/[\u00a0\u202f]/g, ' ');

export default async ({ assert, dire }) => {
  await Promise.all(['calme', 'nuit', 'alarme'].map(async (nom, i) => {
    const plus = 11000 + i * 1000, ports = { daly: 8080 + plus, hr: 8092 + plus, em: 8081 + plus, mqtt: 1883 + plus }, amont = await demarrer(nom, ports);
    const service = await lancer({ port: 18150 + i, ports, horloge: amont.jeu.maintenant });
    try {
      let s; for (let n = 0; n < 60 && !s?.energie?.maison_jour_kwh; n++) { s = (await (await fetch(`${service.base}/api/v1/maison/instantane?sujets=synthese`)).json()).synthese; if (n === 0) await fetch(`${service.base}/api/v1/maison/energie/jours?de=2026-12-27&a=2026-12-27`); await new Promise(r => setTimeout(r, 100)); }
      const l = await python({ MAISON: 'http://127.0.0.1', DECALAGE: String(plus), HORLOGE: String(amont.jeu.maintenant()) }), ligne = d => l.find(x => x.startsWith(d)) ?? '', e = s.energie;
      assert.equal(net(s.phrase), l[1], `${nom} : phrase`);
      if (nom !== 'nuit') assert.equal(net(s.titre), l[0], `${nom} : titre`); // la référence ne connaît pas les appareils injoignables
      const proche = (a, b, quoi) => assert.ok(Math.abs(a - b) <= Math.max(1, Math.abs(b) * 0.01), `${nom}, ${quoi} : ${a} au lieu de ${b}`);
      const [soleil, maison, batterie] = ligne('Soleil').match(/[+-]?\d+(?= W)/g).map(Number);
      proche(e.soleil_w, soleil, 'soleil'); proche(e.maison_w, maison, 'maison'); proche(e.batterie_w, batterie, 'batterie');
      assert.ok(ligne('Soleil').endsWith(`Énergie ${e.niveau} (${net(e.niveau_detail)})`), `${nom} : ${ligne('Soleil')}`);
      const objet = d => JSON.parse(ligne(d).slice(d.length).replaceAll("'", '"').replaceAll('None', 'null'));
      for (const [k, v] of Object.entries(objet('Flux'))) proche(e.flux[k], v, k);
      for (const [k, v] of Object.entries(objet('Usages'))) proche(e.usages.find(u => u.id === k).w, v, k);
      const [jour, prevu] = ligne('Production').match(/\d+,\d/g).map(x => Number(x.replace(',', '.')));
      assert.ok(Math.abs(e.soleil_jour_kwh - jour) < 0.06 && Math.abs(e.soleil_prevu_kwh - prevu) < 0.11, `${nom} : ${e.soleil_jour_kwh} et ${e.soleil_prevu_kwh} kWh, attendu ${jour} et ${prevu}`);
      const depuis = objet('Depuis minuit'); assert.ok(Math.abs(e.maison_jour_kwh - depuis.maison_kwh) <= 0.02 + depuis.maison_kwh * 0.01, `${nom} : maison du jour`);
      for (const [genre, debut] of [['lave_linge', 'Conseil '], ['aerer', 'Aérer ']]) { const attendu = ligne(debut).slice(debut.length).replace(/[\r\n]+$/, ''), c = s.conseils.find(x => x.genre === genre); assert.equal(attendu === 'None', !c, `${nom}, ${genre} : ${attendu}`); if (c) assert.ok(attendu.includes(net(c.titre)) && attendu.includes(net(c.detail)), attendu); }
      dire(`${nom} : « ${net(s.titre)} ${net(s.phrase)} »`);
    } finally { await service.fermer(); amont.arreter(); }
  }));
};
