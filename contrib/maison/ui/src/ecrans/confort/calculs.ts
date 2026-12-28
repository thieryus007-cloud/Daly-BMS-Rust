/** Phrases de l'écran Confort et de l'eau chaude : fonctions pures (docs/dashboards/ecrans/04-confort.md). */
import { heure, irradiance, nombre, pourcent } from '../../format';
import type { Clim, Creneau, Eau, Nombre, Objet, Registre, Synthese } from '../../types';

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

/** La raison de la règle en phrase ; une raison inconnue reste lisible telle quelle. */
export function raisonEau(e: Eau, maintenant: number): string | null {
  const r = e.raison?.trim();
  if (!r) return null;
  const autre = e.prochain && e.prochain.debut_ts > maintenant ? ` : ${creneauEau(e.prochain, maintenant)}` : '';
  const phrases: Record<string, string> = {
    'SOC bas': e.soc_min_pct === null ? 'Attend que la batterie se remplisse.' : `Attend que la batterie atteigne ${pourcent(e.soc_min_pct)}.`,
    'irradiance faible': `Attend plus de soleil${e.irradiance_min_wm2 === null ? '' : ` (${irradiance(e.irradiance_min_wm2)} au moins)`}.`,
    'cuve à température cible': 'L’eau est à la température voulue.', 'batterie en décharge': 'Attend que le soleil couvre la maison.', 'batterie pleine': 'La batterie est pleine : le soleil en trop chauffe l’eau.',
    'conditions OK': 'Le soleil suffit : l’eau chauffe.', 'hors créneau du plan': `Le plan a choisi un autre moment${autre}.`, 'réseau connecté': 'Réseau électrique connecté : la chauffe attend.',
    'données manquantes : mode conservé': 'Une mesure manque : dernier mode gardé.',
  };
  return phrases[r] ?? r[0].toUpperCase() + r.slice(1) + (/[.!?]$/.test(r) ? '' : '.');
}

/** Décision du budget en phrase : première lettre en capitale. */
export const decisionBudget = (t: string | null) => (t ? t[0].toUpperCase() + t.slice(1) : null);

export interface Case { cle: string; sur: string; nom: string; point: string; temperature: Nombre; humidite: Nombre; sonde: boolean; q: string; lieu: string | null }
/** Pièces mesurées, par étage du haut vers le bas ; le capteur mobile, puis le dehors, en dernier. */
export function mesurees(r: Registre, s: Synthese, clim: Clim | undefined, lire: (point: string) => { v: unknown; q: string; d: boolean } | undefined): Case[] {
  const etage = (lieu: string | null) => r.etages.find((e) => e.id === r.zones.find((z) => z.id === lieu)?.etage), num = (x: unknown): Nombre => (typeof x === 'number' ? x : null);
  const mesure = (o: Objet): Case => { const t = lire(`${o.id}/temperature_c`); return { cle: o.id, sur: o.hors_piece ? 'Capteur mobile' : (etage(o.lieu)?.nom ?? ''), nom: o.hors_piece ? o.court : (r.zones.find((z) => z.id === o.lieu)?.nom ?? o.court), point: `${o.id}/temperature_c`, temperature: num(t?.v), humidite: num(lire(`${o.id}/humidity_pct`)?.v), sonde: false, q: t?.q ?? 'absente', lieu: o.hors_piece ? null : o.lieu }; };
  const capteurs = r.objets.filter((o) => o.genre === 'climat' && !o.masque && o.points.some((p) => p.cle === 'temperature_c')), fixes = capteurs.filter((o) => !o.hors_piece && o.lieu), suivies = new Set(fixes.map((o) => o.lieu));
  const sondes = (clim?.unites ?? []).filter((u) => u.lieu && !suivies.has(u.lieu)).map((u): Case => ({ cle: u.id, sur: etage(u.lieu)?.nom ?? '', nom: r.zones.find((z) => z.id === u.lieu)?.nom ?? nomUnite(u.id), point: `${u.id}/current_temp`, temperature: u.piece_c, humidite: null, sonde: u.piece_source === null, q: u.q, lieu: u.lieu }));
  const rang = (c: Case) => -(etage(c.lieu)?.niveau ?? 0), dedans = [...fixes.map(mesure), ...sondes].sort((a, b) => rang(a) - rang(b) || a.nom.localeCompare(b.nom, 'fr'));
  return [...dedans, ...capteurs.filter((o) => o.hors_piece).map(mesure), { cle: 'dehors', sur: 'Dehors', nom: 'Terrain', point: 'dehors/temperature_c', temperature: s.dehors.temperature_c, humidite: s.dehors.humidite_pct, sonde: false, q: s.dehors.q, lieu: null }];
}
/** « 75 % d’humidité », et en toutes lettres quand c'est trop ou trop peu. */
export function humiditeEnMots(h: Nombre, dehors = false): [texte: string, avis: string | null] {
  if (h === null) return ['humidité non mesurée', null];
  return [`${pourcent(h)} d’humidité`, dehors ? null : h > 70 ? 'Humide' : h < 30 ? 'Air sec' : null];
}
/** Valeur d'une courbe la plus haute, et son heure. */
export const auPlus = (l: [number, unknown][]): [ts: number, v: number] | null => l.reduce<[number, number] | null>((m, [t, v]) => (typeof v === 'number' && (!m || v > m[1]) ? [t, v] : m), null);
export const etendue = (l: [number, unknown][]): string | null => { const v = l.map((x) => x[1]).filter((x): x is number => typeof x === 'number'); return v.length ? `${nombre(Math.min(...v), 1)} à ${nombre(Math.max(...v), 1)}\u00a0°C` : null; };
