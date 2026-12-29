/** Ce que dit une caméra (docs/dashboards/05-cameras-portier.md § 4 et 5) : fonctions pures. */
import type { CSSProperties } from 'react';
import { duree, heure } from '../../format';
import type { Camera } from '../../types';

/** « il y a 4 s » ; au-delà d'une minute, l'heure dit mieux. */
export function etatImage(c: Camera, maintenant: number): string {
  if (c.image_ts === null) return c.en_ligne ? '' : 'Pas encore d’image';
  if (!c.en_ligne) return `Pas d’image depuis ${heure(c.image_ts, maintenant)}`;
  const s = Math.max(0, Math.round((maintenant - c.image_ts) / 1000));
  return s < 60 ? `il y a ${s}\u00a0s` : `il y a ${duree(maintenant - c.image_ts)}`;
}
export const adresseImage = (c: Camera): string | null => (c.image_ts === null ? null : `/api/v1/maison/cameras/${c.id}/image?t=${c.image_ts}`);
export const texteImage = (c: Camera, maintenant: number): string => (c.image_ts === null ? `${c.nom}, pas d’image` : `${c.nom}, image de ${heure(c.image_ts, maintenant)}`);
/** « En direct · 2 écrans » */
export const enDirect = (n: number): string => (n > 1 ? `En direct · ${n} écrans` : 'En direct');
/** Pour l'écran de l'entrée : celle du portier, sinon la première qui a une place. Sans place, une caméra est en essai. */
export const cameraEntree = (l: Camera[]): Camera | undefined => l.find((c) => c.portier && c.image_ts !== null) ?? l.find((c) => c.lieu !== null && c.image_ts !== null);

export const PAS = 45;
/** Angle suivant, toujours entre 0 et 315. */
export const tourner = (angle: number, de: number): number => (((angle + de) % 360) + 360) % 360;
/** Une image tournée tient toujours entière dans son cadre : `--x` et `--y` disent la place qu'elle prend, en largeurs d'image. */
export function pose(angle: number): CSSProperties | undefined {
  if (!angle) return undefined;
  const r = (angle * Math.PI) / 180, c = Math.abs(Math.cos(r)), s = Math.abs(Math.sin(r));
  return { '--r': `${angle}deg`, '--x': (c + s * 0.75).toFixed(4), '--y': (s + c * 0.75).toFixed(4) } as CSSProperties;
}
