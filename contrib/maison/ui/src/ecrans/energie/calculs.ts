/** Phrases et regroupements de l'écran Énergie : fonctions pures (docs/dashboards/ecrans/02-energie.md). */
import { energie as kwh, hhmm, minuit, nombre, pourcent, puissance } from '../../format';
import { moisDe, moisLong, type Genre } from '../../dates';
import type { JourEnergie } from '../../lecture';
import type { Batteries, Energie, Nombre, Plan, Reelle, Ruban, Solaire, Usage, Usure } from '../../types';
import { USAGES, type Origine } from '../../usages';

const QUART = 900000, NB = '\u00a0';

export function phraseEnergie(e: Energie, bridees: Nombre): string {
  const { soleil_w: s, maison_w: m, batterie_w: b } = e;
  if (s === null || m === null || b === null || e.soc_pct === null) return 'Une mesure manque : dernières valeurs connues.';
  if (s < 100) return `La maison vit sur la batterie : ${puissance(Math.max(0, -b))}.`;
  if (b < -100) return `Le soleil couvre ${pourcent((100 * (e.flux?.soleil_maison ?? Math.min(s, m))) / Math.max(1, m))} de la maison, la batterie fournit le reste.`;
  if ((bridees ?? 0) >= 1) return 'La batterie est pleine : une partie du soleil reste sans emploi.';
  return b > 100 ? 'Le soleil couvre toute la maison et remplit la batterie.' : 'Le soleil couvre toute la maison.';
}

/** « environ 3 jours à ce rythme », « environ 14 h à ce rythme ». */
export function autonomie(minutes: Nombre): string | null {
  if (minutes === null || minutes <= 0) return null;
  const h = minutes / 60;
  return `environ ${h >= 36 ? `${nombre(h / 24)}${NB}jours` : h >= 1.5 ? `${nombre(h)}${NB}h` : `${nombre(minutes)}${NB}min`} à ce rythme`;
}

// ── Les prochaines 48 heures ────────────────────────────────────────────────────────────

export interface Annonce { icone: string; titre: string; texte: string }
/** « vers 14:30 », « demain vers 09:45 ». */
const vers = (ts: number, maintenant: number) => `${ts >= minuit(maintenant, 1) ? 'demain ' : ''}vers ${hhmm(ts)}`;
const creneau = (c: { debut_ts: number; fin_ts: number }, maintenant: number) => `${c.debut_ts >= minuit(maintenant, 1) ? 'demain ' : ''}${hhmm(c.debut_ts)} – ${hhmm(c.fin_ts)}`;

function remplissage(p: Plan, e: Energie, maintenant: number): Annonce {
  const icone = 'battery-charging', pleine = (e.soc_pct ?? 0) >= 99, quand = pleine ? maintenant : e.pleine_ts;
  if (quand !== null) {
    const soir = minuit(quand, 1), perdu = p.ts.reduce((s, t, i) => (t > quand && t <= soir ? s + p.perdu_w[i] / 4000 : s), 0);
    return { icone, titre: pleine ? 'Batterie pleine' : `Batterie pleine ${vers(quand, maintenant)}`, texte: perdu >= 0.2 ? `puis environ ${kwh(perdu)} de soleil sans emploi` : 'puis tout le soleil est utilisé' };
  }
  // Le soir, « aujourd'hui » n'apprend plus rien : on parle de demain.
  const reste = p.ts.some((t, i) => t > maintenant && t <= minuit(maintenant, 1) && p.soleil_w[i] > 100), a = reste ? maintenant : minuit(maintenant, 1), b = minuit(maintenant, reste ? 1 : 2);
  const vus = p.ts.map((t, i) => ({ t, v: p.soc_pct[i] })).filter((x) => x.t > a && x.t <= b), haut = vus.length ? vus.reduce((x, y) => (y.v > x.v ? y : x)) : null;
  return { icone, titre: `La batterie n’atteindra pas 100${NB}% ${reste ? 'aujourd’hui' : 'demain'}`, texte: haut ? `au plus haut ${pourcent(haut.v)} vers ${hhmm(haut.t)}` : '' };
}

export function prochaines(p: Plan | undefined, e: Energie, demain: Solaire['demain'], reserve: number, maintenant: number): Annonce[] {
  const l: Annonce[] = [];
  if (p) l.push(remplissage(p, e, maintenant));
  if (e.bas) {
    const loin = e.bas.soc_pct >= 2 * reserve ? `loin de la réserve de ${pourcent(reserve)}` : e.bas.soc_pct >= reserve ? `la réserve est à ${pourcent(reserve)}` : `sous la réserve de ${pourcent(reserve)}`;
    l.push({ icone: 'moon', titre: `Au plus bas : ${pourcent(e.bas.soc_pct)}`, texte: `${vers(e.bas.ts, maintenant)}, ${loin}` });
  }
  if (demain) l.push({ icone: 'sun', titre: `Demain : ${nombre(demain.kwh)}${NB}kWh de soleil`, texte: `entre ${nombre(demain.bas_kwh)} et ${nombre(demain.haut_kwh)}${NB}kWh selon les nuages` });
  if (!p) return l;
  const eau = p.chauffe.find((c) => c.fin_ts > maintenant), linge = p.lave_linge.find((c) => c.depart_ts >= maintenant), chauffage = p.prechauffage.find((c) => c.fin_ts > maintenant);
  l.push(eau ? { icone: 'droplets', titre: `Eau chaude : ${creneau(eau, maintenant)}`, texte: 'créneau choisi par le plan' } : { icone: 'droplets', titre: 'Eau chaude : aucune chauffe prévue', texte: 'dans les 48 heures du plan' });
  if (linge) l.push({ icone: 'washing-machine', titre: `Lave-linge : départ conseillé ${linge.depart_ts >= minuit(maintenant, 1) ? 'demain ' : ''}à ${hhmm(linge.depart_ts)}`, texte: `${pourcent(linge.solaire_pct)} solaire${linge.economise_wh >= 50 ? `, ${kwh(linge.economise_wh / 1000)} de soleil récupéré` : ''}` });
  if (chauffage) l.push({ icone: 'flame', titre: `Préchauffage : ${creneau(chauffage, maintenant)}`, texte: 'avec le soleil en trop' });
  return l;
}

export interface HeurePlan { debut: number; soleil: number; maison: number; batterie: number; soc: number; etat: string }
/** Plan heure par heure : moyennes, charge en fin d'heure, état le plus fréquent. Les heures passées sont ôtées. */
export function heuresDuPlan(p: Plan, maintenant: number): HeurePlan[] {
  const h = new Map<number, number[]>();
  p.ts.forEach((t, i) => { const d = new Date(t - QUART); d.setMinutes(0, 0, 0); const k = d.getTime(); if (k + 4 * QUART > maintenant) h.set(k, [...(h.get(k) ?? []), i]); });
  return [...h].map(([debut, l]) => {
    const moyenne = (v: number[]) => l.reduce((s, i) => s + v[i], 0) / l.length, frequence = (x: string) => l.filter((i) => p.etat[i] === x).length;
    return { debut, soleil: moyenne(p.soleil_w), maison: moyenne(p.maison_w), batterie: moyenne(p.batterie_w), soc: p.soc_pct[l[l.length - 1]], etat: l.map((i) => p.etat[i]).reduce((a, b) => (frequence(b) > frequence(a) ? b : a)) };
  });
}

// ── Un jour ─────────────────────────────────────────────────────────────────────────────

export interface Fait { ts: number; icone: string; texte: string }
/** Blocs passés et instants remarquables d'un jour, dans l'ordre. */
export function faits(r: Ruban, [a, b]: [number, number], maintenant: number, duree: (ms: number) => string): Fait[] {
  const fin = Math.min(b, maintenant), l: Fait[] = [], p = r.passe;
  const quarts = p.ts.map((t, i) => ({ t, soleil: p.soleil_w[i], maison: p.maison_w[i], soc: p.soc_pct[i] })).filter((q) => q.t > a && q.t <= fin);
  for (const x of r.blocs) if (!x.prevu && x.debut_ts >= a && x.debut_ts < fin && (x.usage === 'eau' || x.usage === 'electro')) l.push({ ts: x.debut_ts, icone: x.usage === 'eau' ? 'droplets' : 'washing-machine', texte: `${x.noms[0]}, ${duree(x.fin_ts - x.debut_ts)}` });
  const plein = quarts.find((q) => (q.soc ?? 0) >= 99);
  if (plein) l.push({ ts: plein.t, icone: 'battery-charging', texte: 'Batterie pleine' });
  const extreme = (cle: 'soc' | 'maison', mieux: (x: number, y: number) => boolean) => quarts.reduce<(typeof quarts)[number] | null>((m, q) => (q[cle] !== null && (m === null || mieux(q[cle]!, m[cle]!)) ? q : m), null);
  const bas = extreme('soc', (x, y) => x < y), pointe = extreme('maison', (x, y) => x > y);
  if (bas) l.push({ ts: bas.t, icone: 'moon', texte: `Batterie au plus bas : ${pourcent(bas.soc)}` });
  if (pointe) l.push({ ts: pointe.t - QUART, icone: 'zap', texte: `Pointe de la maison : ${puissance(pointe.maison)}` });
  const clairs = quarts.filter((q) => (q.soleil ?? 0) > 50), dernier = clairs[clairs.length - 1];
  if (dernier) {
    l.push({ ts: clairs[0].t - QUART, icone: 'sun', texte: 'Premier soleil' });
    // Le jour en cours : une heure sans soleil avant de le dire fini.
    if (fin - dernier.t > 4 * QUART) l.push({ ts: dernier.t, icone: 'sun', texte: 'Dernier soleil' });
  }
  return l.sort((x, y) => x.ts - y.ts);
}

// ── Une période ─────────────────────────────────────────────────────────────────────────

export const valeur = (j: JourEnergie | undefined, cle: string): Nombre => j?.valeurs[cle] ?? null;
/** Somme des jours connus ; `null` si aucun ne l'est. */
export const somme = (l: (JourEnergie | undefined)[], cle: string): Nombre => { const v = l.map((j) => valeur(j, cle)).filter((x): x is number => x !== null); return v.length ? v.reduce((a, b) => a + b, 0) : null; };
/** Jours de la période, dans l'ordre ; `undefined` : pas de relevé. */
export const ranger = (cles: string[], jours: JourEnergie[]): (JourEnergie | undefined)[] => cles.map((c) => jours.find((j) => j.jour === c && valeur(j, 'maison_kwh') !== null));
/** La charge recomptée, quand elle s'éloigne assez de l'affichage pour compter. */
export function ecartReel(affichee: Nombre, r: Reelle | null): string | null {
  if (!r || affichee === null || Math.abs(affichee - r.pct) < r.marge + 3) return null;
  return `Charge recomptée : ${pourcent(r.pct)}, à ${r.marge} points près. L’affichage ${affichee > r.pct ? 'est trop haut' : 'est trop bas'} ; une pleine charge le recale.`;
}
export const autonomieSolaire = (pv: Nombre, maison: Nombre): Nombre => (pv === null || !maison ? null : Math.min(100, (100 * pv) / maison));
export function plusBas(l: (JourEnergie | undefined)[]): { pct: number; jour: string } | null {
  return l.reduce<{ pct: number; jour: string } | null>((m, j) => { const v = valeur(j, 'soc_min_pct'); return v !== null && (m === null || v < m.pct) ? { pct: v, jour: j!.jour } : m; }, null);
}

/** Jour où `cle` a été la plus haute. */
export function plusHaut(l: (JourEnergie | undefined)[], cle: string): { v: number; jour: string } | null {
  return l.reduce<{ v: number; jour: string } | null>((m, j) => { const v = valeur(j, cle); return v !== null && (m === null || v > m.v) ? { v, jour: j!.jour } : m; }, null);
}
/** Consommation du jour ou du mois, en kWh, partagée selon son origine. Parts du bilan mesuré (production − charge, décharge, réseau),
 *  qui compte aussi les pertes, ramenées à la consommation ; `null` : une mesure manque. */
export function origines(j: JourEnergie | undefined): Record<Origine, number> | null {
  const pv = valeur(j, 'pv_kwh'), charge = valeur(j, 'charge_kwh'), batterie = valeur(j, 'decharge_kwh'), maison = valeur(j, 'maison_kwh'), reseau = valeur(j, 'reseau_kwh') ?? 0;
  if (pv === null || charge === null || batterie === null || maison === null) return null;
  const soleil = Math.max(0, pv - charge), total = soleil + batterie + reseau;
  return total > 0 ? { soleil: (maison * soleil) / total, batterie: (maison * batterie) / total, reseau: (maison * reseau) / total } : null;
}
/** Somme d'une origine sur la période ; `null` si aucune n'est connue. */
export const sommeOrigine = (l: (JourEnergie | undefined)[], o: Origine): Nombre => { const v = l.map(origines).filter((x) => x !== null); return v.length ? v.reduce((a, x) => a + x[o], 0) : null; };
/** Autonomie d'une période : production sur consommation ; ce qui ne vient pas du réseau, s'il a servi. */
export function autonomiePeriode(l: (JourEnergie | undefined)[]): Nombre {
  const [s, b, r] = (['soleil', 'batterie', 'reseau'] as const).map((o) => sommeOrigine(l, o) ?? 0);
  return r > 0.05 ? (100 * (s + b)) / (s + b + r) : autonomieSolaire(somme(l, 'pv_kwh'), somme(l, 'maison_kwh'));
}
/** Moyenne par mois (365/12 jours), d'après les jours relevés ; `null` avant un mois de relevé. */
export function moyenneMois(l: (JourEnergie | undefined)[], cle: string): Nombre {
  const n = l.reduce((a, j) => a + (valeur(j, cle) === null ? 0 : (j!.compte?.[0] ?? 1)), 0), total = somme(l, cle);
  return total === null || n < 28 ? null : ((total / n) * 365) / 12;
}
/** Quand la consommation vient de Victron VRM : « de janvier à avril 2026 », « pour 2 jours » ; `null` : jamais. */
export function reprise(cles: string[], jours: (JourEnergie | undefined)[]): string | null {
  const l = cles.filter((_, i) => (valeur(jours[i], 'conso_vrm_jours') ?? 0) >= (jours[i]?.compte?.[0] ?? 1) / 2);
  if (!l.length) return null;
  if (l[0].length !== 7) return l.length === jours.filter(Boolean).length ? 'sur toute la période' : `pour ${l.length}${NB}jour${l.length > 1 ? 's' : ''}`;
  const [a, b] = [l[0], l[l.length - 1]].map((c) => moisLong(moisDe(c)!).toLowerCase());
  return a === b ? `en ${a}` : `de ${a.slice(-4) === b.slice(-4) ? a.slice(0, -5) : a} à ${b}`;
}
/** « 9 jours sur 31 » : ce que le relevé d'un mois ou d'une année couvre ; `null` s'il est entier. */
export function couverture(cles: string[], jours: (JourEnergie | undefined)[]): string | null {
  const [n, total] = cles.reduce(([a, b], c, i) => { const [x, y] = jours[i]?.compte ?? (c.length === 7 ? [0, new Date(Number(c.slice(0, 4)), Number(c.slice(5)), 0).getDate()] : [jours[i] ? 1 : 0, 1]); return [a + x, b + y]; }, [0, 0]);
  return n < total ? `${n}${NB}jour${n > 1 ? 's' : ''} sur ${total}` : null;
}

const USAGE: Record<Usage, [sujet: string, pluriel: boolean]> = { eau: ['L’eau chaude', false], clim: ['La climatisation', false], electro: ['L’électroménager', false], froid: ['Le froid', false], autres: ['Les autres usages', true] };
/** Trois phrases au plus, entre jours (ou mois) entiers de même rang ; `null` : pas encore de période à comparer. */
export function comparer(periode: (JourEnergie | undefined)[], avant: (JourEnergie | undefined)[], genre: Genre): string[] | null {
  if (avant.filter(Boolean).length < avant.length / 2) return null;
  const rangs = periode.map((_, i) => i).filter((i) => periode[i]?.complet && avant[i]?.complet);
  if (!rangs.length) return null;
  // Les usages ne se comparent qu'entre jours où ils sont tous mesurés.
  const detailles = rangs.filter((i) => !valeur(periode[i], 'sans_detail_kwh') && !valeur(avant[i], 'sans_detail_kwh'));
  const deux = (cle: string, l = rangs): [number, number] | null => { const x = somme(l.map((i) => periode[i]), cle), y = somme(l.map((i) => avant[i]), cle); return x === null || y === null ? null : [x, y]; };
  const ecart = ([x, y]: [number, number]) => (100 * (x - y)) / y, sens = (x: number) => (x > 0 ? 'plus' : 'moins'), l: string[] = [], de = { semaine: 'que la semaine précédente', mois: 'que le mois précédent', annee: 'que l’année précédente', '12mois': 'qu’un an plus tôt' }[genre];
  const usages = USAGES.map((u) => ({ u: u.id, v: deux(`${u.id}_kwh`, detailles) })).filter((x): x is { u: Usage; v: [number, number] } => x.v !== null && x.v[1] > 0 && Math.abs(x.v[0] - x.v[1]) >= 1 && Math.abs(ecart(x.v)) >= 10)
    .sort((x, y) => Math.abs(y.v[0] - y.v[1]) - Math.abs(x.v[0] - x.v[1]));
  if (usages.length) { const [{ u, v }] = usages, [sujet, pluriel] = USAGE[u]; l.push(`${sujet} ${pluriel ? 'ont' : 'a'} pris ${pourcent(Math.abs(ecart(v)))} de ${sens(ecart(v))} ${de}.`); }
  const pv = deux('pv_kwh');
  if (pv && pv[1] > 0 && Math.abs(ecart(pv)) >= 10) l.push(`Le soleil a donné ${pourcent(Math.abs(ecart(pv)))} de ${sens(ecart(pv))}.`);
  const milieu = (j: JourEnergie | undefined) => { const a = valeur(j, 'ext_min_c'), b = valeur(j, 'ext_max_c'); return a === null || b === null ? null : (a + b) / 2; };
  const dehors = rangs.map((i) => [milieu(periode[i]), milieu(avant[i])]).filter((x): x is [number, number] => x[0] !== null && x[1] !== null), dt = dehors.reduce((s, [x, y]) => s + x - y, 0) / (dehors.length || 1);
  // Le plus froid et le plus chaud d'un mois ne disent pas sa moyenne : rien sur une année ni sur douze mois.
  if (genre !== 'annee' && genre !== '12mois' && Math.abs(dt) >= 1) l.push(`Il a fait ${nombre(Math.abs(dt))}${NB}°C de ${sens(dt)} dehors.`);
  return l;
}

/** Un même courant pour tous serait la part de chaque capacité ; `null` : batterie au repos. */
export function partages(b: Batteries): { id: number; court: string; capacite: number; courant: Nombre }[] {
  const ah = b.packs.reduce((s, p) => s + (p.capacite_ah ?? 0), 0) || 1, total = b.packs.reduce((s, p) => s + (p.courant_a ?? 0), 0), repos = Math.abs(total) < 1 || b.packs.some((p) => p.courant_a === null);
  return b.packs.map((p) => ({ id: p.id, court: p.court, capacite: (100 * (p.capacite_ah ?? 0)) / ah, courant: repos ? null : (100 * p.courant_a!) / total }));
}

/** Échelle resserrée des cellules : 5 mV de marge, 20 mV d'étendue au moins. */
export function echelleCellules(v: Nombre[]): [number, number] | null {
  const l = v.filter((x): x is number => x !== null);
  if (!l.length) return null;
  const a = Math.min(...l) - 0.005, b = Math.max(...l) + 0.005, manque = Math.max(0, 0.02 - (b - a)) / 2;
  return [a - manque, b + manque];
}

const mois = (jour: string): string => new Date(`${jour}T12:00`).toLocaleDateString('fr-FR', { month: 'long', year: 'numeric' });
/** Usure d'une batterie et remplacement : ce qui est mesuré, et rien de plus tant que le recul manque. */
export function direUsure(u: Usure): { usure: string; fin: string | null } {
  if (u.perte_pct === null) return { usure: `connue dès ${mois(u.comparable_des ?? u.depuis)}`, fin: null };
  const perdu = Math.max(0, u.perte_pct), an = (j: string) => j.slice(0, 4), pres = `à ${nombre(u.marge_pct)} points près`;
  const usure = perdu <= (u.marge_pct ?? 0) ? `aucune, ${pres}` : `${pourcent(perdu)} perdus, ${pres}`;
  return { usure, fin: u.pas_avant && (u.vers ? `vers ${an(u.vers)}, pas avant ${an(u.pas_avant)}` : `pas avant ${an(u.pas_avant)}`) };
}
