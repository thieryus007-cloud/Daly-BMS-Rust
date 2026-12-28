// Enregistre l'état de la maison, en lecture seule, pour le banc et les tests.
//
//   node enregistrer.mjs nuit --base=calme              état présent
//   node enregistrer.mjs calme --instant=2026-12-27T14:00   état passé, reconstitué avec l'historique
//   … --cles=bms1,mppt                                 ces documents seulement ; le reste du jeu ne change pas
//
// Un jeu = donnees/<nom>/<clé>.json, avec les clés de `releves.rs` ; jeu.json donne l'heure et la base. Un fichier
// identique à celui de la base n'est pas écrit. Relire le résultat avant de le commiter.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { documents, fautes, identifiant, prenoms } from './anonymiser.mjs';

const [nomJeu, ...reste] = process.argv.slice(2), opt = Object.fromEntries(reste.map(a => a.replace(/^--/, '').split('=')));
if (!nomJeu) { console.error('usage : enregistrer.mjs <nom> [--base=<jeu>] [--instant=AAAA-MM-JJTHH:MM]'); process.exit(2); }
const HOTE = process.env.MAISON ?? 'http://192.168.1.141', D = `${HOTE}:8080`, HR = `${HOTE}:8092`;
const T = opt.instant ? new Date(opt.instant).getTime() : Date.now(), PASSE = !!opt.instant, S = Math.floor(T / 1000), QUART = 900;
const lire = async u => { const r = await fetch(u, { signal: AbortSignal.timeout(8000) }); if (!r.ok) throw new Error(`${u} : ${r.status}`); return r.json(); };
const promql = async (q, t = S) => { const r = await lire(`${D}/api/v1/query?query=${encodeURIComponent(q)}&time=${t}`), v = Number(r.data.result[0]?.value[1]); return Number.isFinite(v) ? v : null; };
async function parLots(l, f, n = 6) { const r = []; for (let i = 0; i < l.length; i += n) r.push(...await Promise.all(l.slice(i, i + n).map(f))); return r; }
const minuit = decalage => { const d = new Date(T); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() + decalage); return d.getTime() / 1000; };

const [registre, valeurs, objets, lieux, matter, automatismes, alertes, temperatures, plan, prevision, ombre, qualite] = await Promise.all([
  `${HR}/api/v1/socle/registre`, `${HR}/api/v1/socle/valeurs`, `${HR}/api/objets`, `${HR}/api/lieux`, `${D}/api/v1/matter`, `${HR}/api/automatismes`,
  `${D}/api/v1/alerts/etat`, `${D}/api/v1/venus/temperatures`, `${HR}/api/v1/plan/energie`, `${HR}/api/v1/plan/prevision?passe_h=${PASSE ? 96 : 48}`,
  `${HR}/api/v1/plan/ombre?jours=14`, `${HR}/api/v1/plan/qualite?jours=14`].map(lire));

/** Valeur des points à l'instant T : série de mesures, sinon dernier événement, sinon calcul ou valeur présente. */
async function valeursPassees() {
  const series = new Map(registre.points.map(p => [p.id, p])), v = new Map(valeurs.valeurs.map(x => [x.point, { ...x, qualite: x.valeur === null ? 'absente' : 'mesuree' }]));
  await parLots([...v.values()], async x => {
    const p = series.get(x.point), type = p?.type, evenements = /^(matter|ble):/.test(x.point) || /^toshiba:.*\/temp_piece_c$/.test(x.point);
    if (p?.source.serie && typeof x.valeur === 'number') { x.valeur = await promql(p.source.serie); x.ts = T - 1200; if (x.valeur === null) x.qualite = 'absente'; }
    else if (evenements && type !== 'objet') {
      const h = await lire(`${HR}/api/historique?objet=${encodeURIComponent(p.objet)}&cle=${p.cle}&debut=${T - 3 * 864e5}&fin=${T}&limite=1`);
      if (h.valeurs[0]) { x.valeur = h.valeurs[0].valeur; x.ts = h.valeurs[0].ts; }
    }
    x.ts = Math.min(x.ts ?? T, T - 1200);
    x.disponible = !p?.objet.startsWith('matter:6'); // tout en ligne, sauf la lampe souvent coupée à l'interrupteur
  });
  const g = id => v.get(id)?.valeur ?? 0, pose = (id, x) => { if (v.has(id)) v.get(id).valeur = x; };
  pose('energie:bilan/mppt_w', g('energie:bilan/solaire_w') - g('energie:bilan/micro_onduleurs_w'));
  pose('victron:inverter-rs/power_w', await promql('venus_inverter_rs_ac_output_power_w'));
  pose('victron:mppt/pv_w_moy_300s', await promql('avg_over_time(solar_total_w[300s])'));
  pose('victron:smartshunt/time_to_go_s', null);
  return { valeurs: [...v.values()] };
}

/** Prévision et plan vus de T : le passé connu jusqu'à maintenant devient l'avenir d'alors, tel qu'annoncé la veille. */
function reculer() {
  const p = prevision.passe, i = p.ts.findIndex(t => t > S), avant = [Math.max(0, i - 192), i], entre = p.ts.length - i, reste = 192 - entre;
  const coupe = (o, [a, b]) => Array.isArray(o) ? o.slice(a, b) : o && typeof o === 'object' ? Object.fromEntries(Object.entries(o).map(([k, x]) => [k, coupe(x, [a, b])])) : o;
  const bout = (a, b) => [...a.slice(i), ...b.slice(0, reste)], f = prevision.futur;
  const passe = coupe({ ts: p.ts, pv_reel: p.pv_reel, pv_veille: p.pv_veille, conso_reel: p.conso_reel, soc: p.soc }, avant);
  const futur = { emise_ts: S - 300, ts: bout(p.ts, f.ts), pv: Object.fromEntries(['p10', 'p50', 'p90'].map(k => [k, bout(p.pv_veille[k], f.pv[k])])) };
  const e = plan, zero = Array(entre).fill(0), conso = p.conso_reel.slice(i);
  const recule = { ...e, emis_ts: S - 300, ts: futur.ts, pv_w: bout(p.pv_reel, e.pv_w), conso_w: [...conso, ...e.conso_w.slice(0, reste)], chauffe_w: [...zero, ...e.chauffe_w.slice(0, reste)],
    ecrete_w: [...zero, ...e.ecrete_w.slice(0, reste)], soc_pct: bout(p.soc, e.soc_pct), batterie_w: [...p.pv_reel.slice(i).map((x, n) => x - conso[n]), ...e.batterie_w.slice(0, reste)],
    etat: [...p.pv_reel.slice(i).map((x, n) => x > conso[n] ? 'Charge' : 'Batterie'), ...e.etat.slice(0, reste)] };
  return [{ pas_s: 900, passe, futur }, recule];
}

let v = valeurs, pr = prevision, pl = plan, te = temperatures, al = alertes;
if (PASSE) {
  v = await valeursPassees(); [pr, pl] = reculer();
  te = { temperatures: [{ ...temperatures.temperatures[0], temp_c: await promql('venus_temp_c'), humidity_percent: await promql('venus_humidity_percent') ?? temperatures.temperatures[0].humidity_percent, timestamp: new Date(T - 5000).toISOString() }] };
  al = { resume: Object.fromEntries(Object.keys(alertes.resume).map(k => [k, 0])), alarmes: [] };
}
const fin = Math.floor(S / QUART) * QUART;
const eau = await lire(`${D}/api/v1/query_range?query=${encodeURIComponent('avg_over_time(tasmota_power_w{id="6"}[900s])')}&start=${fin - 48 * 3600}&end=${fin}&step=${QUART}`);
const linge = await lire(`${HR}/api/historique?objet=matter:3&cle=power_w&debut=${T - 48 * 36e5}&fin=${T}&limite=20000`);

// Agrégats : la réponse de chaque requête sur la veille et sur le jour en cours, durée remplacée par « N ».
const { requetes, prises } = JSON.parse(readFileSync(new URL('requetes.json', import.meta.url), 'utf8'));
const energie = { jour: {}, veille: {}, compteurs: {} };
for (const [quoi, a, b] of [['veille', minuit(-1), minuit(0)], ['jour', minuit(0), S]])
  await parLots(requetes, async q => { energie[quoi][q] = await promql(q.replaceAll('[N', `[${b - a}`), b); });
await parLots(prises, async n => { energie.compteurs[n] = (await lire(`${HR}/api/historique?objet=matter:${n}&cle=energy_kwh&debut=${(minuit(-1) - 86400) * 1000}&fin=${T}&limite=20000`)).valeurs.map(x => [x.ts, x.valeur]); });

// Batteries, chargeurs, réseaux : à l'instant T, les mesures présentes sont remplacées par celles d'alors.
const PRESENT = { mppt: 'venus/mppt', multiplus: 'venus/inverter', rs: 'venus/inverter-rs', ats: 'ats/status', compteurs: 'et112', departs: 'tasmota', shelly: 'shelly', toshiba: 'toshiba', toshiba_regles: 'toshiba/rules' };
const plus = Object.fromEntries(await Promise.all([...[1, 2, 3].map(async n => [`bms${n}`, await lire(`${D}/api/v1/bms/${n}/status`)]), ...Object.entries(PRESENT).map(async ([k, u]) => [k, await lire(`${D}/api/v1/${u}`)])]));
plus.regles = await lire(`${HOTE}:8081/api/rules-status`);
plus.lecteur = await lire(`${HR}/musique/api/v1/musique/lecteur`);
const REGLABLES = ['bouilloire', 'chauffe-eau', 'lave-linge', 'shorai-31', 'shorai-32', 'shorai-33', 'toshiba-reglages'].map(x => `${x}-programme`);
plus.programmes = Object.fromEntries(await Promise.all(REGLABLES.map(async id => [id, await lire(`${HR}/api/automatismes/${id}/direct`)])));
if (PASSE) {
  const g = id => v.valeurs.find(x => x.point === id)?.valeur, mettre = (o, k, x) => { if (x !== null && x !== undefined) o[k] = x; }, avant = q => promql(q);
  for (const n of [1, 2, 3]) {
    const b = plus[`bms${n}`], p = k => g(`bms:${n}/${k}`);
    mettre(b, 'Soc', p('soc_pct')); mettre(b, 'Capacity', p('capacite_ah')); mettre(b.Dc, 'Voltage', p('voltage_v')); mettre(b.Dc, 'Current', p('current_a')); mettre(b.Dc, 'Power', p('power_w'));
    mettre(b.System, 'MinCellTemperature', p('temp_min_c')); mettre(b.System, 'MaxCellTemperature', p('temp_max_c')); mettre(b.System, 'MOSTemperature', p('temp_mos_c'));
    // Seuls le minimum et le maximum sont gardés en historique : les autres cellules suivent le même décalage.
    const [bas, haut] = [p('cellule_min_v'), p('cellule_max_v')], S0 = b.System, etendue = S0.MaxCellVoltage - S0.MinCellVoltage || 1, vers = x => Math.round((bas + (haut - bas) * (x - S0.MinCellVoltage) / etendue) * 1000) / 1000;
    if (bas && haut) { b.Voltages = Object.fromEntries(Object.entries(b.Voltages).map(([k, x]) => [k, vers(x)])); S0.MinCellVoltage = bas; S0.MaxCellVoltage = haut; }
  }
  await parLots(plus.mppt.mppts, async m => {
    const [w, k, max] = await Promise.all([`venus_mppt_power_w{instance="${m.instance}"}`, `venus_mppt_yield_today_kwh{instance="${m.instance}"}`, `max_over_time(venus_mppt_power_w{instance="${m.instance}"}[${S - minuit(0)}s])`].map(avant));
    mettre(m, 'power_w', w); mettre(m, 'yield_today_kwh', k); mettre(m, 'max_power_today_w', max); m.dc_current_a = (w ?? 0) / 53; if (w > 5) { m.state = 'Bulk'; m.pv_voltage_v = 142; }
  });
  mettre(plus.multiplus.inverter, 'ac_output_power_w', await promql('venus_inverter_ac_output_power_w')); mettre(plus.rs.inverter_rs, 'ac_output_power_w', g('victron:inverter-rs/power_w'));
  for (const x of plus.compteurs.et112) mettre(x.snapshot, 'power_w', g(`et112:${x.mqtt_index}/power_w`));
  await parLots(plus.departs.tasmota, async x => { mettre(x.snapshot, 'power_w', await promql(`tasmota_power_w{id="${x.id}"}`)); mettre(x.snapshot, 'energy_today_kwh', await promql(`tasmota_energy_today_kwh{id="${x.id}"}`)); });
  for (const [c, n] of [['channel_0', 1], ['channel_1', 2]]) mettre(plus.shelly.shelly[0].snapshot[c], 'power_w', g(`shelly:1/canal${n}_power_w`));
}
if (PASSE) {
  // Climatiseurs et enceinte : les points du jeu disent leur état d'alors.
  const f = new URL(`donnees/${nomJeu}/valeurs.json`, import.meta.url), l = opt.cles && existsSync(f) ? JSON.parse(readFileSync(f, 'utf8')) : v, g = id => l.valeurs.find(x => x.point === id)?.valeur ?? undefined;
  for (const u of plus.toshiba.units) for (const k of Object.keys(u.state)) u.state[k] = g(`toshiba:${u.node}/${k}`) ?? u.state[k];
  const s = plus.toshiba_regles.status; Object.entries(s.units).forEach(([n, u]) => { Object.assign(u, g(`toshiba:${n}/regle`)); if (u.room_src === 'unité') u.room_temp_c = g(`toshiba:${n}/current_temp`); });
  s.power_w = g('toshiba:budget/power_w') ?? s.power_w; s.avg15_w = g('toshiba:budget/moy15_regle_w') ?? s.avg15_w; s.settle_left_s = 0;
  const w = plus.regles.water_heater, r = g('lg:chauffe-eau/regle');
  Object.assign(w, { mode: ['VACATION', 'HEAT_PUMP', 'TURBO'][g('lg:chauffe-eau/mode')] ?? w.mode, current_temp_c: g('lg:chauffe-eau/temp_c'), target_temp_c: g('lg:chauffe-eau/cible_c'), last_read_ts: new Date(T - 300000).toISOString() }); w.rule.reason = r?.raison ?? w.rule.reason;
  plus.lecteur = { etat: g('musique:enceinte/etat'), volume: g('musique:enceinte/volume'), volume_max: g('musique:enceinte/volume_max'), autre: null, position_ms: 72000, duree_ms: 214000, aleatoire: false, repetition: 'non',
    titre: { id: 1, titre: g('musique:enceinte/titre'), artiste: g('musique:enceinte/artiste'), album: null, pochette: false, favori: false } };
}
plus.toshiba_regles.status.ts = new Date(T - 5000).toISOString();
const dater = o => { if (o && typeof o === 'object') for (const k of Object.keys(o)) { if (k === 'timestamp') o[k] = new Date(T - 5000).toISOString(); else dater(o[k]); } };
dater(plus);

const jeu = { registre, valeurs: v, objets, lieux, matter, automatismes, alertes: al, temperatures: te, plan: pl, prevision: pr, ombre, qualite, linge, eau, ...plus };
const dossier = new URL(`donnees/${nomJeu}/`, import.meta.url), sortie = Object.fromEntries(Object.entries(jeu).map(([k, d]) => [k, documents[k](d)]));
mkdirSync(dossier, { recursive: true });
const sansPrenom = prenoms(objets);
// Une ligne par élément de liste, trois décimales : relecture et comparaisons lisibles.
const ecrire = d => JSON.stringify(d, (_, x) => typeof x === 'number' && !Number.isInteger(x) ? Math.round(x * 1000) / 1000 : x).replace(/\},\{"/g, '},\n{"') + '\n';
let faute = 0;
const cles = opt.cles?.split(',');
for (const [k, d] of Object.entries({ jeu: { ts: T, base: opt.base ?? null }, ...sortie, energie })) {
  if (cles && !cles.includes(k)) continue;
  const texte = sansPrenom(identifiant(ecrire(d))), l = fautes(texte, k), base = opt.base && k !== 'jeu' && new URL(`donnees/${opt.base}/${k}.json`, import.meta.url);
  if (l.length) { faute = 1; console.error(`${k} : NON ÉCRIT, ${l.join(' ; ')}`); continue; }
  if (base && existsSync(base) && readFileSync(base, 'utf8') === texte) continue;
  writeFileSync(new URL(`${k}.json`, dossier), texte); console.log(`${k}.json  ${Math.round(texte.length / 1024)} Ko`);
}
process.exit(faute);
