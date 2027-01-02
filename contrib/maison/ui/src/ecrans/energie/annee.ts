/** Phrase et nombres de la page « Et si ». */
import { energie as kwh } from '../../format';

export interface Bilan { pv_kwh: number; conso_kwh: number; manque_kwh: number; perdu_kwh: number; jours_manque: number; jours_pleins: number; soc_min_pct: number }
export interface Annee { calage: number; maison: { capacite_kwh: number; reserve_pct: number; chauffe_h: number; chauffe_kwh: number }; base: Bilan; essai: Bilan; mois: { mois: string; base: Bilan; essai: Bilan }[] }

export const jours = (n: number) => (n === 0 ? 'aucun jour' : n === 1 ? '1 jour' : `${n} jours`);
/** Rien de changé : la maison d'aujourd'hui. */
export const essaiVide = (pv: string, ah: string, conso: string, h: string) => pv === '0' && ah === '0' && conso === '100' && h === '12';

export function phraseEssai({ base, essai }: Annee, vide: boolean): string {
  const avant = base.jours_manque === 0 ? 'Aujourd’hui, aucun jour de l’année ne manque d’énergie.' : `Aujourd’hui, ${jours(base.jours_manque)} de l’année ${base.jours_manque > 1 ? 'manquent' : 'manque'} d’énergie (${kwh(base.manque_kwh)}).`;
  if (vide) return `${avant} Changez un réglage pour comparer.`;
  const ecart = base.manque_kwh - essai.manque_kwh;
  if (essai.jours_manque === 0) return `${avant} Avec cet essai : ${base.jours_manque ? 'plus aucun' : 'toujours aucun'}.`;
  const mot = Math.abs(ecart) < 5 ? 'presque rien ne change' : ecart > 0 ? `il en reste ${jours(essai.jours_manque)}, et ${kwh(ecart)} de moins à trouver` : `${jours(essai.jours_manque)}, et ${kwh(-ecart)} de plus à trouver`;
  return `${avant} Avec cet essai : ${mot}.`;
}
