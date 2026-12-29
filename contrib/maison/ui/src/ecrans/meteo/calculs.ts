import type { Meteo, MeteoHeure, MeteoJour } from '../../types';

type Ciel = MeteoHeure['ciel'];
const ICONES: Record<Ciel, [jour: string, nuit: string]> = {
  clair: ['sun', 'moon'], eclaircies: ['cloud-sun', 'cloud-moon'], couvert: ['cloud', 'cloud'], brume: ['cloud-fog', 'cloud-fog'],
  bruine: ['cloud-drizzle', 'cloud-drizzle'], pluie: ['cloud-rain', 'cloud-rain'], neige: ['cloud-snow', 'cloud-snow'], orage: ['cloud-lightning', 'cloud-lightning'],
};
export const iconeCiel = (c: Ciel, nuit = false) => ICONES[c][nuit ? 1 : 0];
export const nomCiel = (c: Ciel) => ({ clair: 'Clair', eclaircies: 'Éclaircies', couvert: 'Couvert', brume: 'Brume', bruine: 'Bruine', pluie: 'Pluie', neige: 'Neige', orage: 'Orage' })[c];

const ROSE = ['nord', 'nord-est', 'est', 'sud-est', 'sud', 'sud-ouest', 'ouest', 'nord-ouest'];
/** Le vent porte le nom du côté d'où il vient. */
export const direction = (deg: number | null) => (deg === null ? null : ROSE[Math.round((((deg % 360) + 360) % 360) / 45) % 8]);

export function uvEnMots(uv: number | null): string | null {
  return uv === null ? null : uv < 3 ? 'faible' : uv < 6 ? 'modéré' : uv < 8 ? 'fort' : uv < 11 ? 'très fort' : 'extrême';
}

/** Place d'un jour sur l'échelle de tous les jours montrés, en pour cent. */
export function place(j: MeteoJour, jours: MeteoJour[]): { gauche: number; largeur: number } | null {
  const bas = Math.min(...jours.map((x) => x.min_c ?? Infinity)), haut = Math.max(...jours.map((x) => x.max_c ?? -Infinity));
  if (j.min_c === null || j.max_c === null || !Number.isFinite(bas) || haut <= bas) return null;
  const pct = (v: number) => (100 * (v - bas)) / (haut - bas), largeur = Math.max(6, pct(j.max_c) - pct(j.min_c));
  return { gauche: Math.min(pct(j.min_c), 100 - largeur), largeur };
}

/** Ce qui manque, et ce qu'il faut faire ; `null` quand la météo répond. */
export const MANQUE: Record<Meteo['etat'], string | null> = {
  ok: null, attente: 'La météo n’a pas encore répondu.', muette: 'OpenWeatherMap ne répond pas.',
  sans_cle: 'La clé OpenWeatherMap n’est pas encore posée sur le Pi5.', sans_position: 'La position de la maison manque dans la configuration du Pi5.',
  cle_refusee: 'OpenWeatherMap refuse la clé. Une clé neuve met jusqu’à deux heures à marcher.',
};
