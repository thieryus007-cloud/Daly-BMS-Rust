/** Mots et réglages d'un climatiseur : fonctions pures (docs/dashboards/ecrans/04-confort.md § 2 et 3). */
import type { EtatCommande } from '../../commande';
import { ABSENT, nombre, pourcent } from '../../format';
import type { UniteClim } from '../../types';

export type Choix = readonly (readonly [valeur: string, texte: string])[];
export const MODES = [['off', 'Arrêt', 'power'], ['heat', 'Chaud', 'flame'], ['cool', 'Froid', 'snowflake'], ['dry', 'Sec', 'droplet'], ['fan_only', 'Ventilation', 'fan'], ['heat_cool', 'Auto', 'refresh-cw']] as const;
const VERBES: Record<string, string> = { heat: 'Chauffe', cool: 'Refroidit', dry: 'Assèche', fan_only: 'Ventile', heat_cool: 'Automatique' };
export const PREREGLAGES: Choix = [['eco', 'Éco'], ['standard', 'Standard'], ['hi_power', 'Fort']];
export const RARES: Choix = [['silent_1', 'Silence 1'], ['silent_2', 'Silence 2'], ['sleep', 'Nuit'], ['comfort', 'Confort'], ['floor', 'Sol'], ['fireplace_1', 'Cheminée 1'], ['fireplace_2', 'Cheminée 2']];
export const HORS_GEL: Choix = [['eight_deg', 'Hors gel 8 °C']];
export const NIVEAUX: Choix = [['50', '50 %'], ['75', '75 %'], ['100', '100 %']];
export const VENTILATIONS: Choix = [['auto', 'Auto'], ['quiet', 'Silence'], ['low', '1'], ['low_medium', '2'], ['medium', '3'], ['medium_high', '4'], ['high', '5']];
export const BALAYAGES: Choix = [['off', 'Fixe'], ['vertical', 'Vertical'], ['horizontal', 'Horizontal'], ['both', 'Les deux']];
export const POSITIONS: Choix = [['pos1', 'Position 1'], ['pos2', 'Position 2'], ['pos3', 'Position 3'], ['pos4', 'Position 4'], ['pos5', 'Position 5']];
export const mot = (l: Choix, v: string | null): string | undefined => l.find(([x]) => x === v)?.[1];

/** Champs d'une commande `reglage`, comme l'unité les nomme. */
export interface Reglage { power?: boolean; mode?: string; target_temp?: number; preset?: string; pwr_level?: number; fan?: string; swing?: string }
/** L'unité telle qu'elle sera, dès le geste. */
export function appliquer(u: UniteClim, c: EtatCommande): UniteClim {
  if (c.etape !== 'demande') return u;
  const r = c.voulu as Reglage;
  return {
    ...u, marche: r.power ?? u.marche, mode: (r.power === false ? 'off' : (r.mode ?? u.mode)) as UniteClim['mode'], consigne_c: r.target_temp ?? u.consigne_c, preset: r.preset ?? u.preset, niveau_pct: r.pwr_level ?? u.niveau_pct,
    ventilation: r.fan ?? u.ventilation, balayage: r.swing ?? u.balayage,
  };
}
/** Un mode choisi allume l'unité avec la consigne affichée. */
export const choisirMode = (mode: string, consigne: number | null): Reglage => (mode === 'off' ? { power: false } : { power: true, mode, ...(consigne !== null && mode !== 'fan_only' && { target_temp: consigne }) });

/** « Chauffe · Éco 50 % », « Arrêtée jusqu’à 00:00 » */
export function etatUnite(u: UniteClim): string {
  if (u.marche === null) return ABSENT;
  if (!u.marche) return u.regle.pilotage === 'auto' && u.regle.jusqua ? `Arrêtée jusqu’à ${u.regle.jusqua}` : 'Arrêtée';
  const verbe = VERBES[u.mode ?? ''] ?? 'En marche', pre = mot([...PREREGLAGES, ...RARES, ...HORS_GEL], u.preset);
  return [verbe, [pre, u.niveau_pct === null ? null : pourcent(u.niveau_pct)].filter(Boolean).join(' ')].filter(Boolean).join(' · ');
}
/** Une puce au plus, la plus utile. */
export function situation(u: UniteClim): { texte: string; icone: string; qualite?: 'estimee' | 'perimee' } | null {
  const { suspendue, jusqua, delestee } = u.regle;
  if (!u.en_ligne) return { texte: 'Injoignable', icone: 'cloud-off', qualite: 'perimee' };
  if (suspendue) return { texte: suspendue === 'next_slot' && jusqua ? `Manuel jusqu’à ${jusqua}` : 'Manuel, sans fin', icone: 'hand' };
  if (delestee) return { texte: 'En attente : budget', icone: 'gauge' };
  if (u.autonettoyage) return { texte: 'Nettoyage', icone: 'wind' };
  return u.piece_source ? null : { texte: 'Sonde de l’unité', icone: 'thermometer', qualite: 'estimee' };
}
/** Ce qu'il advient d'un réglage fait à la main. Hors saison, les règles sont en pause : rien ne le reprend. */
export function mention(u: UniteClim, saison: boolean | null = true): string {
  const { pilotage, suspendue, jusqua, delestee } = u.regle;
  if (suspendue) return suspendue === 'next_slot' && jusqua ? `En manuel jusqu’à ${jusqua}.` : 'En manuel, sans fin prévue.';
  if (delestee) return 'En attente : l’unité extérieure est à son budget. Un réglage manuel passe outre.';
  if (pilotage === 'auto' && saison !== false) return `Ce réglage tient ${jusqua ? `jusqu’à ${jusqua} (prochain créneau)` : 'jusqu’au prochain créneau'}. L’automatique reprend ensuite.`;
  return 'Cette unité n’est pas pilotée : le réglage reste.';
}
/** Ce que la consigne commande maintenant : rien en ventilation ni en hors gel. */
export const sansConsigne = (u: UniteClim) => u.preset === 'eight_deg' && u.marche === true;

/** « Chaud, 20 °C, Éco » : journal des commandes. */
export function direReglage(r: Reglage): string {
  if (r.power === false) return 'Arrêt';
  const l = [MODES.find(([m]) => m === r.mode)?.[1] ?? (r.power ? 'Marche' : null), r.target_temp === undefined ? null : `${nombre(r.target_temp)}\u00a0°C`, r.preset && mot([...PREREGLAGES, ...RARES, ...HORS_GEL], r.preset), r.pwr_level && pourcent(r.pwr_level),
    r.fan && `ventilation ${mot(VENTILATIONS, r.fan)?.toLowerCase()}`, r.swing && `balayage ${mot([...BALAYAGES, ...POSITIONS], r.swing)?.toLowerCase()}`].filter((x): x is string => !!x);
  return l.length ? l.map((x, i) => (i ? x : x[0].toUpperCase() + x.slice(1))).join(', ') : 'Réglage';
}
