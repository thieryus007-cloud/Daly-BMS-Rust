// Énergie, douze mois glissants sur un an d'historique : sommes, moyenne, origine, notes, navigation (ecrans/02-energie.md § 4).
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

/** Un an de jours repris, du 17/12/2025 au 20/12/2026 ; réseau jusqu'en mars, consommation de VRM jusqu'en avril. */
function remplir(fichier) {
  const b = new DatabaseSync(fichier), q = b.prepare('INSERT OR REPLACE INTO energie_jour VALUES(?, ?, ?, 1)'); b.exec('BEGIN');
  for (let t = Date.UTC(2025, 11, 17), i = 0; t <= Date.UTC(2026, 11, 20); t += 86400000, i++) {
    const jour = new Date(t).toISOString().slice(0, 10), hiver = jour < '2026-04', v = { pv_kwh: 18 + (i % 5), charge_kwh: 9, decharge_kwh: 8, maison_kwh: 20 + (i % 3), sans_detail_kwh: 17 + (i % 3), clim_kwh: 3, soc_min_pct: 40 + (i % 9), soc_max_pct: 99, reseau_kwh: hiver ? 6 : 0, ...(jour < '2026-05' && { conso_vrm_jours: 1 }) };
    for (const [k, x] of Object.entries(v)) q.run(jour, k, x);
  }
  b.exec('COMMIT'); b.close();
}

export default async ({ service, ouvrir, texte, assert, dire, pause }) => {
  await service.arreter(); remplir(join(service.dossier, 'maison.db')); await service.demarrer();
  const lire = async c => (await (await fetch(`${service.base}/api/v1/maison/energie/${c}`)).json());
  // Le service calcule les derniers jours en démarrant : on attend le dernier avant de comparer.
  for (const fin = Date.now() + 15000; !(await lire('jours?debut=2026-12-26&fin=2026-12-26')).jours[0]?.valeurs.pv_kwh; await pause(100)) assert.ok(Date.now() < fin, 'derniers jours non calculés');
  const an = await lire('mois?debut=2026-01&fin=2026-12'), jours = await lire('jours?debut=2026-01-01&fin=2026-12-31'), total = (l, k) => l.reduce((s, x) => s + (x.valeurs[k] ?? 0), 0);
  for (const k of ['pv_kwh', 'maison_kwh', 'charge_kwh', 'reseau_kwh', 'sans_detail_kwh', 'conso_vrm_jours']) assert.ok(Math.abs(total(jours.jours, k) - total(an.mois, k)) < 0.1, `${k} : somme des mois et des jours`);
  assert.equal(an.premier, '2025-12-17'); assert.equal(total(an.mois, 'conso_vrm_jours'), 120);
  const p = await ouvrir('/energie/historique?periode=12mois', { isole: true }), lu = () => p.evaluate(() => document.body.innerText.replace(/[\u00a0\u202f]/g, ' '));
  for (const t of ['janv. – déc. 2026', 'Les 12 mois', 'Production par mois', 'D’où vient la consommation', 'Pris sur le réseau', 'Le meilleur mois', 'Consommation reprise de Victron VRM de janvier à avril 2026', 'Avant le 22 décembre 2026', 'Non détaillé', 'Pas encore de période à comparer']) await texte(p, t);
  assert.ok(!(await lu()).includes('Soleil sans emploi'), 'une somme de quelques jours ne se montre pas sur un an');
  await p.waitForSelector('.g-8 [data-etat=pret]'); const parts = await p.$$eval('.g-8 .carte:nth-child(2) .legende b', l => l.map(x => parseInt(x.textContent, 10)));
  assert.equal(parts.length, 3, 'soleil, batterie, réseau'); assert.ok(Math.abs(parts.reduce((a, b) => a + b, 0) - 100) <= 1, `parts : ${parts}`); await texte(p, `Autonomie solaire\\s+${100 - parts[2]} %`); dire(`origine : ${parts.join(' %, ')} %`);
  assert.equal(await p.$eval('button[aria-label="Un mois plus tard"]', b => b.disabled), true);
  await p.locator('[role=tab] ::-p-text(Tableau), [role=tab]::-p-text(Tableau)').click(); await p.waitForSelector('tfoot');
  const n = await p.$$eval('table', ([t]) => { const c = [...t.querySelectorAll('thead th')].map(x => x.textContent), f = x => parseFloat(x.textContent.replace(/\s/g, '').replace(',', '.')) || 0, l = [...t.querySelectorAll('tbody tr')], i = c.indexOf('Production'); return { c, lignes: l.length, somme: l.reduce((s, r) => s + f(r.children[i]), 0), pied: f(t.querySelector('tfoot tr').children[i]) }; });
  assert.equal(n.lignes, 12); assert.ok(Math.abs(n.somme - n.pied) < 0.7, `pied ${n.pied}, somme ${n.somme}`); const servi = total((await lire('mois?debut=2026-01&fin=2026-12')).mois, 'pv_kwh'); assert.ok(Math.abs(n.pied - servi) < 1, `tableau ${n.pied}, service ${servi}`); for (const c of ['Non détaillé', 'Direct du soleil', 'Par la batterie', 'Réseau']) assert.ok(n.c.includes(c), `colonne ${c}`);
  await p.locator('[role=tab] ::-p-text(Graphique), [role=tab]::-p-text(Graphique)').click();
  // Un mois à la fois, jusqu'au premier relevé.
  await p.locator('a[aria-label="Un mois plus tôt"]').click(); await texte(p, 'déc. 2025 – nov. 2026'); await texte(p, 'L’historique commence le 17 décembre 2025'); assert.equal(await p.$eval('button[aria-label="Un mois plus tôt"]', b => b.disabled), true);
  await p.locator('a[aria-label="Un mois plus tard"]').click(); await texte(p, 'janv. – déc. 2026'); await p.waitForSelector('.g-8 [data-etat=pret]'); await pause(150);
  // Un appui sur mars ouvre ce mois, dont tous les jours viennent de VRM.
  const b = await (await p.$('.g-8 .graphique')).boundingBox(); await p.mouse.click(b.x + 40 + (b.width - 40) * (2.5 / 12), b.y + b.height * 0.7); await texte(p, 'Mars 2026'); assert.match(p.url(), /periode=mois&debut=2026-03-01/); await texte(p, 'VRM sur toute la période'); await p.close();
};
