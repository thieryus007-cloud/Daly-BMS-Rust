/** Ce que montre la tuile d'un appareil : fonction pure, d'après ses points (docs/dashboards/04-composants.md § 3). */
import { REPOS, type EtatCommande } from './commande';
import type { Presentation } from './composants/TuileVue';
import { nomCouleur } from './couleurs';
import type { Actives } from './crochets';
import { ABSENT, age, consigne, heure, irradiance, nombre, pourcent, puissance, temperature } from './format';
import type { Genre, Objet, Valeur } from './types';

export type Lire = (cle: string) => Valeur | undefined;
/** Commandes d'une lampe ou d'une prise, et ce qu'on sait d'elles. */
export interface Pilotage { actives: Actives; marche: EtatCommande; niveau: EtatCommande; teinte?: EtatCommande; automatique?: boolean }
const SANS: Pilotage = { actives: 'non', marche: REPOS, niveau: REPOS };
/** Ce que la tuile permet : `marche` et `niveau` disent la valeur voulue pendant la demande, la valeur relue sinon. */
export interface Permis { marche: boolean; niveau: number | null; desactive: boolean; reessayer: string | null }

/** Les départs du tableau répètent leur état à chaque relevé : son heure n'est pas celle d'un changement. */
export const estDate = (o: Objet) => !/^(tasmota|shelly):/.test(o.id);
/** Points lus par genre ; le premier qui existe dit la qualité de la tuile. */
export const LUS: Record<Genre, string[]> = {
  lampe: ['on', 'brightness_pct', 'color_temp_k', 'color_mode', 'hue_deg', 'saturation_pct'], prise: ['on', 'relais', 'power_w'], presence: ['occupied', 'people'], climat: ['temperature_c', 'humidity_pct'],
  fumee: ['smoke', 'co', 'testing', 'device_fault', 'end_of_life'], fuite: ['leak', 'freeze', 'rain'], air: ['co2_ppm', 'pm25_ugm3', 'air_quality'],
  bouton: ['battery_pct'], mouvement: ['motion'], enceinte: ['lecture', 'titre', 'etat'], clim: ['power', 'mode', 'target_temp'], eau: ['temp_c', 'power_w'], batterie: ['soc_pct'],
  solaire: ['power_w', 'pv_w', 'irradiance_wm2'], energie: ['maison_w', 'power_w', 'source'], acces: [], camera: [],
};
const ICONES: Record<Genre, string> = {
  lampe: 'lightbulb', prise: 'plug', presence: 'footprints', climat: 'thermometer', fumee: 'flame', fuite: 'droplets', air: 'wind', bouton: 'disc-3', mouvement: 'door-closed', enceinte: 'music-2', clim: 'power', eau: 'droplets',
  batterie: 'battery-charging', solaire: 'sun', energie: 'zap', acces: 'lock', camera: 'cctv',
};
/** Appareils qui ont leur propre icône (02-donnees.md § 2). */
const PROPRES: Record<string, string> = {
  'matter:26': 'moon', 'matter:3': 'washing-machine', 'matter:21': 'coffee', 'matter:32': 'cooking-pot', 'matter:33': 'cooking-pot', 'matter:8': 'refrigerator', 'matter:25': 'refrigerator', 'matter:5': 'circle-dot', 'toshiba:budget': 'gauge',
};
const CLIM: Record<string, [verbe: string, icone: string, couleur: string]> = {
  heat: ['Chauffe', 'flame', '--m-chaud'], cool: ['Refroidit', 'snowflake', '--m-frais'], dry: ['Assèche', 'droplet', '--m-frais'], fan_only: ['Ventile', 'fan', '--s-proc-marche'],
  heat_cool: ['Automatique', 'refresh-cw', '--m-chaud'],
};
const MARCHE_W = 10, CHAUFFE_EAU_W = 150;

const BLANCS: [number, number[]][] = [[2200, [255, 168, 74]], [2700, [255, 188, 92]], [3500, [255, 214, 150]], [4500, [236, 236, 240]], [5500, [190, 210, 255]], [6500, [150, 184, 255]]];
/** Triplet RVB du halo d'une lampe ; `undefined` : lueur par défaut. */
export function couleurLampe(lire: Lire): string | undefined {
  const n = (c: string) => { const v = lire(c)?.v; return typeof v === 'number' ? v : null; }, h = n('hue_deg'), s = n('saturation_pct'), k = n('color_temp_k');
  if (lire('color_mode')?.v === 'hs' && h !== null) {
    const a = (Math.min(100, s ?? 100) / 100) * 0.34, f = (x: number) => { const m = (x + h / 30) % 12; return Math.round(255 * (0.66 - a * Math.max(-1, Math.min(m - 3, 9 - m, 1)))); };
    return `${f(0)} ${f(8)} ${f(4)}`;
  }
  if (k === null || k <= 0) return undefined;
  const i = BLANCS.findIndex(([x]) => k <= x);
  if (i === 0) return BLANCS[0][1].join(' ');
  if (i < 0) return BLANCS[BLANCS.length - 1][1].join(' ');
  const [a, ca] = BLANCS[i - 1], [b, cb] = BLANCS[i], p = (k - a) / (b - a);
  return ca.map((x, j) => Math.round(x + (cb[j] - x) * p)).join(' ');
}

type Etat = Pick<Presentation, 'etat' | 'couleur' | 'lueur'> & { classes?: string; icone?: string };
const MARCHE = 'marche';

function etatDe(o: Objet, lire: Lire, p: Valeur, maintenant: number): Etat {
  const n = (c: string) => { const v = lire(c)?.v; return typeof v === 'number' ? v : null; }, w = n('power_w');
  switch (o.genre) {
    case 'lampe': {
      if (p.v !== true) return { etat: 'Éteinte' };
      const teinte = lire('color_mode')?.v === 'hs' ? (nomCouleur(n('hue_deg'), n('saturation_pct')) ?? 'blanc') : n('color_temp_k') === null ? '' : `${nombre(Math.round(n('color_temp_k')! / 100) * 100)}\u00a0K`;
      return { classes: 'lampe marche', lueur: couleurLampe(lire), etat: [n('brightness_pct') === null ? '' : pourcent(n('brightness_pct')), teinte].filter(Boolean).join(' · ') || 'Allumée' };
    }
    case 'prise': {
      if (p.v === false) return { etat: 'Coupée' };
      const tourne = (w ?? 0) >= MARCHE_W, classes = MARCHE;
      if (o.id === 'matter:3') return { classes, etat: tourne ? `En marche · ${puissance(w)}` : 'Prêt' };
      if (o.id === 'matter:21') return { classes, etat: tourne ? `Chauffe · ${puissance(w)}` : 'Prête' };
      return { classes, etat: o.protege ? `${puissance(w)} · toujours alimenté` : puissance(w) };
    }
    case 'presence': return p.v ? { classes: MARCHE, etat: (n('people') ?? 0) > 1 ? `${n('people')} personnes` : 'Quelqu’un' } : { etat: `Personne depuis ${heure(p.ts, maintenant)}` };
    case 'mouvement': return p.v ? { classes: MARCHE, etat: 'Bouge' } : { etat: `Calme depuis ${heure(p.ts, maintenant)}` };
    case 'climat': return { etat: [temperature(n('temperature_c')), n('humidity_pct') === null ? '' : pourcent(n('humidity_pct'))].filter(Boolean).join(' · ') };
    case 'fumee': {
      const [feu, co] = [lire('smoke')?.v === true, lire('co')?.v === true];
      if (feu || co) return { classes: 'echec', etat: `${feu ? 'Fumée détectée' : 'Monoxyde de carbone détecté'} depuis ${heure((feu ? lire('smoke') : lire('co'))!.ts, maintenant)}` };
      return { etat: lire('testing')?.v === true ? 'Essai en cours' : lire('device_fault')?.v === true ? 'En panne' : lire('end_of_life')?.v === true ? 'À remplacer' : 'Rien à signaler' };
    }
    case 'fuite': return lire('leak')?.v === true ? { classes: 'echec', etat: `Fuite depuis ${heure(lire('leak')!.ts, maintenant)}` } : lire('freeze')?.v === true ? { classes: 'echec', etat: 'Gel détecté' } : { etat: lire('rain')?.v === true ? 'Il pleut' : 'Au sec' };
    case 'air': return { etat: [n('co2_ppm') === null ? '' : `${nombre(n('co2_ppm')!)}\u00a0ppm de CO₂`, n('co2_ppm') === null && n('pm25_ugm3') !== null ? `${nombre(n('pm25_ugm3')!)}\u00a0µg/m³ de particules` : ''].filter(Boolean).join(' · ') || ABSENT };
    case 'bouton': return { etat: `Pile ${pourcent(n('battery_pct'))}` };
    case 'enceinte': {
      const e = lire('etat')?.v, t = lire('titre')?.v;
      if (p.v) return { classes: MARCHE, etat: typeof t === 'string' && t ? t : 'En lecture' };
      return e === 'absente' || e === 'absent' ? { classes: 'absent', etat: 'Non connectée' } : { etat: e === 'arrêt' || e === 'arret' ? 'Rien ne joue' : 'En pause' };
    }
    case 'clim': {
      if (!p.v) return { etat: 'Arrêtée' };
      const [verbe, icone, couleur] = CLIM[String(lire('mode')?.v)] ?? ['En marche', 'power', '--s-proc-marche'], ventile = lire('mode')?.v === 'fan_only';
      return { classes: MARCHE, icone, couleur, etat: ventile || n('target_temp') === null ? verbe : `${verbe} · ${consigne(n('target_temp'))}` };
    }
    case 'eau': return (w ?? 0) >= CHAUFFE_EAU_W ? { classes: MARCHE, couleur: '--m-eau', etat: `Chauffe · ${consigne(n('temp_c'))}` } : { etat: consigne(n('temp_c')) };
    case 'batterie': return { classes: MARCHE, couleur: '--m-batterie', etat: pourcent(n('soc_pct')) };
    case 'solaire': return n('irradiance_wm2') !== null ? { etat: irradiance(n('irradiance_wm2')) } : { classes: (w ?? n('pv_w') ?? 0) >= 15 ? MARCHE : '', couleur: '--m-solaire', etat: puissance(w ?? n('pv_w')) };
    default: {
      const libelle = o.points.find((d) => d.cle === 'source')?.libelles?.[String(lire('source')?.v)];
      return { etat: libelle ? libelle[0].toUpperCase() + libelle.slice(1) : puissance(n('maison_w') ?? w) };
    }
  }
}

const FEMININS: Genre[] = ['lampe', 'prise', 'clim', 'enceinte'];

export const commandable = (o: Objet, cle: string): boolean => o.points.some((p) => p.cle === cle && p.actions.length > 0);

/** Ce qui se commande d'ici ; `null` : rien. Un appareil protégé n'a pas d'interrupteur. */
export function permis(o: Objet, lire: Lire, c: Pilotage): Permis | null {
  const p = lire('on');
  if (c.actives === 'non' || o.protege || !commandable(o, 'on') || !p || p.q === 'absente' || p.v === null || !p.d) return null;
  const { marche, niveau, teinte = REPOS } = c, lu = lire('brightness_pct')?.v, allumee = marche.etape === 'demande' ? marche.voulu === true : niveau.etape === 'demande' ? true : p.v === true;
  const voulu = niveau.etape === 'demande' ? Number(niveau.voulu) : typeof lu === 'number' ? lu : null;
  return { marche: allumee, niveau: commandable(o, 'brightness_pct') ? (allumee ? voulu : 0) : null, desactive: c.actives === 'coupe', reessayer: marche.etape === 'echec' ? 'on' : niveau.etape === 'echec' ? 'brightness_pct' : teinte.etape === 'echec' ? 'color_temp_k' : null };
}

/** Entre le geste et la réponse, puis l'échec : la tuile dit l'action, pas l'état. */
function enCours(o: Objet, lire: Lire, c: Pilotage, base: { nom: string; icone: string }): Presentation | null {
  const lampe = o.genre === 'lampe', on = c.marche, n = c.niveau, echec = on.etape === 'echec' ? on : n.etape === 'echec' ? n : null;
  if (on.etape === 'demande') {
    const v = on.voulu === true;
    return { ...base, classes: `${v ? (lampe ? 'lampe marche ' : 'marche ') : ''}demande`, etat: lampe ? (v ? 'Allumage…' : 'Extinction…') : v ? 'Mise en marche…' : 'Coupure…', lueur: lampe ? couleurLampe(lire) : undefined };
  }
  if (n.etape === 'demande') return { ...base, classes: 'lampe marche demande', etat: `Réglage à ${pourcent(Number(n.voulu))}…`, lueur: couleurLampe(lire) };
  return echec && { ...base, classes: 'echec', etat: echec.message };
}

export const iconeDe = (o: Objet): string => PROPRES[o.id] ?? ICONES[o.genre] ?? 'circle-dot';
export function presenter(o: Objet, lire: Lire, maintenant: number, c: Pilotage = SANS): Presentation {
  const base = { nom: o.court, icone: iconeDe(o) };
  if (!o.points.length) return { ...base, classes: 'absent', etat: 'Jamais vue' };
  const p = LUS[o.genre].map(lire).find((v) => v !== undefined);
  if (!p || p.q === 'absente' || p.v === null) return { ...base, classes: 'absent', etat: ABSENT };
  if (!p.d) return o.intermittent ? { ...base, classes: 'absent', etat: 'Coupée à l’interrupteur' } : { ...base, classes: 'absent', etat: `Injoignable depuis ${heure(p.ts, maintenant)}`, marque: 'cloud-off' };
  const cours = enCours(o, lire, c, base);
  if (cours) return cours;
  const { classes = '', etat: dit, icone, couleur, lueur } = etatDe(o, lire, p, maintenant), etat = c.automatique && p.v === false ? `${dit} · automatique` : dit;
  if (p.q === 'perimee') return { ...base, icone: icone ?? base.icone, classes: 'perime', etat: `${etat}${FEMININS.includes(o.genre) ? ', vue' : ' ·'} ${age(p.ts, maintenant)}`, marque: 'clock-3' };
  return { ...base, icone: icone ?? base.icone, classes, etat, couleur: classes ? couleur : undefined, lueur, ...(o.protege && { marque: 'lock' as const }) };
}
