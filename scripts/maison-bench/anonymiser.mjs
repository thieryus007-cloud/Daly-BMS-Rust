// Ne garde d'un document amont que les champs dont le service se sert, et remplace tout ce qui désigne un
// matériel ou une personne. Le reste n'atteint jamais le disque.
import { pathToFileURL } from 'node:url';

const garder = (o, cles) => Object.fromEntries(cles.filter(c => o?.[c] !== undefined).map(c => [c, o[c]]));
const ble = new Map();
/** Identifiants BLE remplacés, toujours par le même numéro ; les autres identifiants restent. */
export const identifiant = x => x.replace(/ble:[0-9A-Fa-f]{12}/g, m => { if (!ble.has(m)) ble.set(m, `ble:${String(ble.size + 1).padStart(12, '0')}`); return ble.get(m); });

/** Noms qui portent une fin de MAC ou un prénom. */
export function nom(objet, n) {
  const [famille, no] = objet.split(':');
  if (famille === 'tasmota' && /[0-9A-F]{6}/i.test(n)) return `Départ ${no}`;
  if (objet === 'matter:2') return 'Lampe de la chambre 1';
  if (objet === 'matter:6') return 'Lampe de la chambre 2';
  return n;
}

/** Les noms de ces deux lampes contiennent un prénom, repris ailleurs (nom d'un automatisme) : remplacés partout. */
export function prenoms(objets) {
  const l = ['matter:2', 'matter:6'].flatMap(id => { const n = objets.find(o => o.id === id)?.nom; return n ? [[n, nom(id, n)], [n.split(' ').at(-1), 'chambre']] : []; });
  return t => l.filter(([a]) => a !== 'Lumière').reduce((t, [a, b]) => t.replaceAll(a, b), t);
}

const VOIE = ['power_w', 'output', 'voltage_v', 'current_a', 'energy_wh'];
const SORTIE = ['ac_output_power_w', 'ac_output_voltage_v', 'ac_output_current_a', 'ac_out_frequency_hz', 'state', 'timestamp'];
const REGLES = ['suspended', 'decision', 'until', 'action', 'mode', 'shed', 'room_temp_c', 'room_src', 'raison'];
export const documents = {
  registre: d => ({ points: d.points.map(p => ({
    ...garder(p, ['cle', 'type', 'unite', 'nature', 'valeurs', 'maj', 'fraicheur_s']), id: identifiant(p.id), objet: identifiant(p.objet),
    nom: `${nom(p.objet, p.nom.split(' · ')[0])} · ${p.nom.split(' · ').slice(1).join(' · ')}`,
    source: garder(p.source, ['serie']), ...(p.commande && { commande: garder(p.commande, ['actions']) }),
  })) }),
  valeurs: d => ({ valeurs: d.valeurs.map(v => ({ ...garder(v, ['ts', 'disponible', 'qualite']), point: identifiant(v.point),
    valeur: v.valeur && typeof v.valeur === 'object' ? garder(v.valeur, REGLES) : v.valeur })) }),
  objets: d => d.map(o => ({ ...garder(o, ['genre', 'protege']), id: identifiant(o.id), nom: nom(o.id, o.nom) })),
  lieux: d => ({ ...garder(d, ['etages', 'zones']), affectations: Object.fromEntries(Object.entries(d.affectations).map(([k, v]) => [identifiant(k), v])) }),
  matter: d => ({ nodes: d.nodes.map(n => ({ ...garder(n, ['node_id', 'available', 'sleepy', 'kind']), values: garder(n.values, ['ct_min_mireds', 'ct_max_mireds']) })) }),
  automatismes: d => ({ automatismes: d.automatismes.map(a => ({
    ...garder(a, ['id', 'nom', 'etat', 'genre', 'prioritaire', 'suspendu', 'derniere_erreur', 'dernier_ms', 'declencheurs']), brouillon: a.brouillon ? {} : null,
    objets: Object.fromEntries(Object.entries(a.objets).map(([k, v]) => [k, identifiant(String(v))])),
  })) }),
  alertes: d => garder(d, ['resume', 'alarmes']),
  temperatures: d => ({ temperatures: d.temperatures.map(t => garder(t, ['connected', 'temp_c', 'humidity_percent', 'temp_type', 'timestamp'])) }),
  plan: d => garder(d, ['emis_ts', 'ts', 'pv_w', 'conso_w', 'chauffe_w', 'batterie_w', 'soc_pct', 'ecrete_w', 'etat', 'lave_linge', 'shorai', 'resume', 'parametres']),
  prevision: d => ({ pas_s: d.pas_s, passe: garder(d.passe, ['ts', 'pv_reel', 'pv_veille', 'conso_reel', 'soc']), futur: garder(d.futur, ['ts', 'pv', 'conso', 'emise_ts']) }),
  ombre: d => ({ jours: d.jours.map(j => ({ jour: j.jour, energie: garder(j.energie, ['ecrete_estime_kwh']) })) }),
  qualite: d => ({ notes: d.notes.filter(n => n.serie === 'pv').map(n => garder(n, ['jour', 'serie', 'prevue_kwh', 'reelle_kwh', 'quarts'])) }),
  linge: d => ({ valeurs: d.valeurs.map(v => garder(v, ['ts', 'valeur'])) }),
  ...Object.fromEntries([1, 2, 3].map(n => [`bms${n}`, d => ({
    ...garder(d, ['Name', 'timestamp', 'InstalledCapacity', 'Capacity', 'BmsCapacity', 'Soc', 'Soh', 'Balancing', 'Balances', 'Voltages']), AlarmDetails: d.AlarmDetails.map(x => garder(x, ['Label', 'Level'])), Dc: garder(d.Dc, ['Power', 'Voltage', 'Current']), History: garder(d.History, ['ChargeCycles']),
    System: garder(d.System, ['MinVoltageCellId', 'MinCellVoltage', 'MaxVoltageCellId', 'MaxCellVoltage', 'MinCellTemperature', 'MaxCellTemperature', 'MOSTemperature']), Io: garder(d.Io, ['AllowToCharge', 'AllowToDischarge']) })])),
  mppt: d => ({ mppts: d.mppts.map(m => garder(m, ['instance', 'power_w', 'yield_today_kwh', 'max_power_today_w', 'pv_voltage_v', 'dc_current_a', 'state', 'timestamp'])) }),
  multiplus: d => ({ inverter: garder(d.inverter, SORTIE) }),
  rs: d => ({ inverter_rs: garder(d.inverter_rs, [...SORTIE, 'alarms']) }),
  ats: d => ({ data: garder(d.data, ['active_source', 'fault', 'sw1_closed', 'sw2_closed', 'v1a', 'v2a', 'cnt1', 'cnt2', 'timestamp']) }),
  compteurs: d => ({ et112: d.et112.map(x => ({ mqtt_index: x.mqtt_index, snapshot: garder(x.snapshot, ['power_w', 'voltage_v', 'current_a', 'frequency_hz', 'apparent_power_va', 'energy_import_wh', 'energy_export_wh', 'timestamp']) })) }),
  departs: d => ({ tasmota: d.tasmota.map(x => ({ ...garder(x, ['id', 'network']), snapshot: garder(x.snapshot, ['power_w', 'energy_today_kwh', 'power_on', 'voltage_v', 'current_a', 'apparent_power_va', 'energy_yesterday_kwh', 'energy_total_kwh', 'timestamp']) })) }),
  shelly: d => ({ shelly: d.shelly.map(x => ({ id: x.id, snapshot: { channel_0: garder(x.snapshot.channel_0, VOIE), channel_1: garder(x.snapshot.channel_1, VOIE), timestamp: x.snapshot.timestamp } })) }),
  regles: d => ({ water_heater: { ...garder(d.water_heater, ['mode', 'current_temp_c', 'target_temp_c', 'last_read_ts', 'soc_min_pct', 'irradiance_min_wm2', 'temp_max_c']), rule: garder(d.water_heater.rule, ['reason', 'fallback']) }, deye: { ...garder(d.deye, ['on', 'mppt_full', 'freq_hz']), reglages: { en_service: garder(d.deye.reglages.en_service, ['freq_high_hz']) } } }),
  toshiba: d => ({ units: d.units.map(u => ({ ...garder(u, ['node', 'availability']), state: garder(u.state, ['power', 'mode', 'target_temp', 'current_temp', 'outdoor_temp', 'preset', 'pwr_level', 'fan', 'swing', 'self_clean']) })) }),
  toshiba_regles: d => ({ config: { ...garder(d.config, ['budget_w', 'start_below_w']), units: Object.fromEntries(Object.entries(d.config.units).map(([k, u]) => [k, garder(u, ['mode', 'priority', 'suspended', 'slots'])])) },
    status: { ...garder(d.status, ['power_w', 'avg15_w', 'season', 'settle_left_s', 'ts']), budget: garder(d.status.budget, ['decision']), units: Object.fromEntries(Object.entries(d.status.units).map(([k, u]) => [k, garder(u, REGLES)])) } }),
  lecteur: d => ({ ...garder(d, ['etat', 'volume', 'volume_max', 'autre', 'position_ms', 'duree_ms', 'aleatoire', 'repetition']), titre: d.titre && garder(d.titre, ['id', 'titre', 'artiste', 'album', 'pochette', 'favori']) }),
  // Réglages des programmes : les blocs que l'interface montre, numérotés dans leur ordre.
  programmes: d => Object.fromEntries(Object.entries(d).map(([id, x]) => [id, { blocks: Object.fromEntries(Object.entries(x.blocks).filter(([, b]) => ['Slider', 'Checkbox'].includes(b.name)).sort(([a], [b]) => (a < b ? -1 : 1))
    .map(([, b], i) => [`00000000-0000-4000-8000-${String(i + 1).padStart(12, '0')}`, { name: b.name, label: b.label, outputs: { out: { value: b.outputs.out.value } }, editor: { widget: { config: garder(b.editor.widget.config, ['min', 'max', 'step', 'unit', 'value']) } } }])) }])),
  eau: d => ({ data: { result: d.data.result.map(r => ({ values: r.values })) } }),
};

/** Ce qui ne doit figurer dans aucun jeu. Rend la liste des fautes. */
export function fautes(texte, cle = '') {
  const l = [];
  const chercher = (quoi, re) => { const m = texte.match(re); if (m) l.push(`${quoi} : ${m[0].slice(0, 6)}…`); };
  chercher('adresse MAC', /(?:[0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}/);
  chercher('identifiant BLE', /ble:(?!0{8})[0-9A-Fa-f]{12}/);
  chercher('identifiant matériel', /"(?:[^"]*[^0-9A-Fa-f"])?(?!0{8})(?=[0-9A-Fa-f]*[A-Fa-f])[0-9A-Fa-f]{12,}/);
  chercher('fin de MAC', /Tongou [0-9A-F]{6}/i);
  chercher('adresse IP', /\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/);
  chercher('champ interdit', /"(?:ext_?address|extended_address|scope_id|bssid|mac|ip|serial|custom_name|tasmota_id|shelly_id|sujet)"/i);
  // « Label » avec une capitale : texte d'une alarme du BMS, sans identifiant.
  // Dans un programme, « label » est le nom d'un réglage.
  if (cle !== 'programmes') chercher('champ interdit', /"label"/);
  return l;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const { equal, deepEqual } = await import('node:assert/strict');
  // Exemples inventés, assemblés ici : le contrôle du dépôt refuse tout ce qui ressemble à un identifiant.
  const MAC = 'A1B2C3D4E5' + 'F6', DEUX_POINTS = MAC.match(/../g).join(':'), DISJONCTEUR = 'Tongou ' + MAC.slice(0, 6), BLE = 'ble:' + MAC;
  equal(identifiant(`${BLE}/motion`), 'ble:000000000001/motion');
  equal(identifiant(BLE), 'ble:000000000001');
  equal(nom('tasmota:9', DISJONCTEUR), 'Départ 9');
  equal(nom('tasmota:3', 'General'), 'General');
  equal(prenoms([{ id: 'matter:6', nom: 'Lumière Camille' }])('Molette → Lumière Camille, Camille'), 'Molette → Lampe de la chambre 2, chambre');
  const o = documents.objets([{ id: 'shelly:1', nom: 'DEYE', genre: 'energie', source: `shelly-${MAC.toLowerCase()}`, etat: { ip: '192.0.2.4' } }]);
  deepEqual(o, [{ genre: 'energie', id: 'shelly:1', nom: 'DEYE' }]);
  deepEqual(fautes(JSON.stringify(o)), []);
  for (const t of [`{"a":"${DEUX_POINTS}"}`, `"${BLE}"`, `"shelly-${MAC.toLowerCase()}"`, `"${DISJONCTEUR}"`, '"192.0.2.4"', '{"serial":1}']) equal(fautes(t).length > 0, true, t);
  console.log('anonymisation : conforme');
}
