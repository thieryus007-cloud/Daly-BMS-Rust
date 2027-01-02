/** Phrases de l'écran Confort et de l'eau chaude : fonctions pures (docs/dashboards/ecrans/04-confort.md). */
import { energie, heure, nombre, pourcent } from '../../format';
import type { Clim, Creneau, Nombre, Objet, PieceChauffee, PiecePrevue, Registre, Synthese } from '../../types';

const PIECES = ['', 'Une pièce est', 'Deux pièces sont', 'Trois pièces sont'];
const pieces = (n: number, quoi: string) => `${PIECES[n] ?? `${n} pièces sont`} ${quoi}${n > 1 ? 's' : ''}.`;
export const nomUnite = (id: string) => id.replace(/^toshiba:/, '');

/** Jusqu'à deux phrases : ce que fait la maison, puis ce qui sort de l'ordinaire ou le budget. */
export function phraseConfort(c: Clim): string {
  const marche = c.unites.filter((u) => u.en_ligne && u.marche), chaud = marche.filter((u) => u.mode === 'heat').length, froid = marche.filter((u) => u.mode === 'cool' || u.mode === 'dry').length, manuel = c.unites.find((u) => u.regle.suspendue), b = c.budget, l: string[] = [];
  if (chaud) l.push(pieces(chaud, 'chauffée'));
  if (froid) l.push(pieces(froid, 'rafraîchie'));
  if (!marche.length) l.push('Aucun climatiseur en marche.');
  else if (!l.length) l.push('Un climatiseur est en marche.');
  if (manuel) l.push(`${nomUnite(manuel.id)} est en manuel${manuel.regle.suspendue === 'next_slot' && manuel.regle.jusqua ? ` jusqu’à ${manuel.regle.jusqua}` : ', sans fin prévue'}.`);
  if (b.q === 'mesuree' && b.moyenne_w !== null && b.budget_w !== null) {
    if (b.moyenne_w > b.budget_w) l.push('L’unité extérieure dépasse son budget.');
    else if (marche.length) l.push('L’unité extérieure reste sous son budget.');
  }
  return l.slice(0, 2).join(' ');
}

export const MODES_EAU: Record<string, [titre: string, sous: string]> = { VACATION: ['En veille', 'Ne chauffe pas'], HEAT_PUMP: ['Pompe à chaleur en marche', 'Chauffe doucement'], TURBO: ['Turbo en marche', 'Chauffe vite : soleil en trop'] };

/** « 12:45 – 14:15 », « jusqu’à 14:15 », « demain 12:30 – 14:00 ». */
export function creneauEau(c: Creneau | null, maintenant: number): string {
  if (!c) return 'Aucun prévu';
  return c.debut_ts <= maintenant ? `jusqu’à ${heure(c.fin_ts, maintenant)}` : `${heure(c.debut_ts, maintenant)} – ${heure(c.fin_ts, maintenant).replace(/^demain /, '')}`;
}

/** Décision du budget en phrase : première lettre en capitale. */
export const decisionBudget = (t: string | null) => (t ? t[0].toUpperCase() + t.slice(1) : null);

export interface Case { cle: string; sur: string; nom: string; point: string; temperature: Nombre; humidite: Nombre; sonde: boolean; q: string; lieu: string | null; dehors: boolean }
/** Pièces mesurées, par étage du haut vers le bas ; puis le capteur mobile, les extérieurs et le dehors. */
export function mesurees(r: Registre, s: Synthese, clim: Clim | undefined, lire: (point: string) => { v: unknown; q: string; d: boolean } | undefined): Case[] {
  const etage = (lieu: string | null) => r.etages.find((e) => e.id === r.zones.find((z) => z.id === lieu)?.etage), num = (x: unknown): Nombre => (typeof x === 'number' ? x : null), auDehors = (o: Objet) => !o.hors_piece && r.zones.some((z) => z.id === o.lieu && z.exterieur);
  const mesure = (o: Objet): Case => { const t = lire(`${o.id}/temperature_c`); return { cle: o.id, sur: o.hors_piece ? 'Capteur mobile' : auDehors(o) ? 'Dehors' : (etage(o.lieu)?.nom ?? ''), nom: o.hors_piece ? o.court : (r.zones.find((z) => z.id === o.lieu)?.nom ?? o.court), point: `${o.id}/temperature_c`, temperature: num(t?.v), humidite: num(lire(`${o.id}/humidity_pct`)?.v), sonde: false, q: t?.q ?? 'absente', lieu: o.hors_piece ? null : o.lieu, dehors: auDehors(o) }; };
  const capteurs = r.objets.filter((o) => o.genre === 'climat' && !o.masque && o.points.some((p) => p.cle === 'temperature_c')), fixes = capteurs.filter((o) => !o.hors_piece && o.lieu), suivies = new Set(fixes.map((o) => o.lieu));
  const sondes = (clim?.unites ?? []).filter((u) => u.lieu && !suivies.has(u.lieu)).map((u): Case => ({ cle: u.id, sur: etage(u.lieu)?.nom ?? '', nom: r.zones.find((z) => z.id === u.lieu)?.nom ?? nomUnite(u.id), point: `${u.id}/current_temp`, temperature: u.piece_c, humidite: null, sonde: u.piece_source === null, q: u.q, lieu: u.lieu, dehors: false }));
  const rang = (c: Case) => -(etage(c.lieu)?.niveau ?? 0), dedans = [...fixes.filter((o) => !auDehors(o)).map(mesure), ...sondes].sort((a, b) => rang(a) - rang(b) || a.nom.localeCompare(b.nom, 'fr'));
  return [...dedans, ...capteurs.filter((o) => o.hors_piece).map(mesure), ...fixes.filter(auDehors).map(mesure), { cle: 'dehors', sur: 'Dehors', nom: 'Terrain', point: 'dehors/temperature_c', temperature: s.dehors.temperature_c, humidite: s.dehors.humidite_pct, sonde: false, q: s.dehors.q, lieu: null, dehors: true }];
}
/** Température prévue d'une pièce : le plus froid et le plus doux des 24 h à venir, dans l'ordre où ils viennent, puis l'erreur habituelle. */
export function prevueEnMots(p: PiecePrevue, maintenant: number): [extremes: string[], erreur: string | null] {
  const dire = (e: PiecePrevue['min'], mot: string) => `${nombre(e.c, 1)}° au plus ${mot}, ${heure(e.ts, maintenant)}`;
  const l = [[p.min.ts, dire(p.min, 'froid')], [p.max.ts, dire(p.max, 'chaud')]] as [number, string][];
  return [l.sort((a, b) => a[0] - b[0]).map((x) => x[1]), p.erreur_c === null ? null : `à ${nombre(p.erreur_c, 1)}° près`];
}
/** Plages d'heures occupées d'un jour : « de 10 h à 16 h », « de 22 h à 7 h et de 12 h à 13 h ». */
export function plages(heures: readonly number[]): string {
  const o = new Set(heures), l = [...o].filter((h) => !o.has((h + 23) % 24)).sort((a, b) => a - b).map((a) => { let f = a; while (o.has(f % 24)) f++; return `de ${a} h à ${f % 24} h`; });
  return l.length < 2 ? (l[0] ?? '') : `${l.slice(0, -1).join(', ')} et ${l[l.length - 1]}`;
}
export function direPresence(p: PieceChauffee): string {
  const o = p.heures.filter((h) => h[2]).map((h) => new Date(h[0]).getHours());
  if (p.presence_jours === null) return 'Présence pas encore relevée : comptée occupée jour et nuit.';
  return `${o.length === 24 ? 'Occupée jour et nuit' : `Quelqu’un y passe ${plages(o)}`}, d’après ${p.presence_jours} jours de relevés.`;
}
/** Gain d'un jour, avec sa fourchette ; en dessous d'un dixième de kWh, il n'y en a pas. */
export const direGain = (p: PieceChauffee) => (p.gain_kwh < 0.1 ? 'Pas d’économie' : `−${energie(p.gain_kwh)} par jour (${nombre(p.gain_bas_kwh, 1)} à ${nombre(p.gain_haut_kwh, 1)})`);
/** Ce que la pièce y perd, et ce que vaut un degré. */
export function direEffet(p: PieceChauffee): string[] {
  const l: string[] = [];
  if (p.ecart_vide_c !== null) l.push(`Aussi chaude à ces heures, ${nombre(Math.abs(p.ecart_vide_c), 1)}° de moins le reste du temps.`);
  else if (p.ecart_bas_c !== null) l.push(`Aussi chaude en moyenne, ${nombre(Math.abs(p.ecart_bas_c), 1)}° de moins au plus froid.`);
  if (p.degre_kwh !== null) l.push(`Un degré de moins toute la journée économiserait ${energie(p.degre_kwh)}.`);
  return l;
}
/** « 75 % d’humidité », et en toutes lettres quand c'est trop ou trop peu. */
export function humiditeEnMots(h: Nombre, dehors = false): [texte: string, avis: string | null] {
  if (h === null) return ['humidité non mesurée', null];
  return [`${pourcent(h)} d’humidité`, dehors ? null : h > 70 ? 'Humide' : h < 30 ? 'Air sec' : null];
}
/** Valeur d'une courbe la plus haute, et son heure. */
export const auPlus = (l: [number, unknown][]): [ts: number, v: number] | null => l.reduce<[number, number] | null>((m, [t, v]) => (typeof v === 'number' && (!m || v > m[1]) ? [t, v] : m), null);
export const etendue = (l: [number, unknown][]): string | null => { const v = l.map((x) => x[1]).filter((x): x is number => typeof x === 'number'); return v.length ? `${nombre(Math.min(...v), 1)} à ${nombre(Math.max(...v), 1)}\u00a0°C` : null; };
