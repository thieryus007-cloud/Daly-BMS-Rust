/** Écran Système : seuils et phrases (docs/dashboards/ecrans/11-systeme.md, 02-donnees.md § 10). */
import { age, heure } from '../../format';
import type { EtatVie, Instant, Nombre, Sauvegarde } from '../../types';

export const MESURES = [
  { cle: 'cpu_pct', nom: 'Processeur', unite: '%' }, { cle: 'cpu_c', nom: 'Température', unite: '°C' },
  { cle: 'memoire_pct', nom: 'Mémoire', unite: '%' }, { cle: 'disque_pct', nom: 'Disque système', unite: '%' },
  { cle: 'nvme_pct', nom: 'Disque NVMe', unite: '%' },
] as const;
/** [attention, fort] : le processeur et la mémoire peuvent être pleins un moment sans que rien n'aille mal. */
const SEUILS: Partial<Record<(typeof MESURES)[number]['cle'], [number, number]>> = { cpu_c: [70, 80], disque_pct: [80, 90], nvme_pct: [80, 90] };
export function niveau(cle: (typeof MESURES)[number]['cle'], v: Nombre): '' | 'attention' | 'fort' {
  const s = SEUILS[cle];
  return !s || v === null || v < s[0] ? '' : v > s[1] ? 'fort' : 'attention';
}

/** « Répond, vu il y a 2 s », « Muet depuis 18:42 », « Inconnu ». */
export function direVie(etat: EtatVie, vu: Instant, detail: string, maintenant: number): string {
  if (etat === 'inconnu') return 'Inconnu pour le moment';
  if (etat === 'muet') return vu === null ? 'Ne répond pas' : `Muet depuis ${heure(vu, maintenant)}`;
  return [detail ? detail[0].toUpperCase() + detail.slice(1) : 'Répond', vu === null ? '' : `vu ${age(vu, maintenant)}`].filter(Boolean).join(', ');
}

/** Place prise par les copies, et place une fois chaque rotation pleine (d'après la plus grosse copie de chaque sorte). */
export function place(l: Pick<Sauvegarde, 'garder' | 'copies'>[]): { prise: number; pleine: number } {
  const tailles = l.map((x) => x.copies.map((c) => c.octets));
  return { prise: tailles.flat().reduce((a, b) => a + b, 0), pleine: l.reduce((s, x, i) => s + x.garder * Math.max(0, ...tailles[i]), 0) };
}
/** Copies que la prochaine sauvegarde effacera parce que le nombre gardé a baissé ; 0 : rotation ordinaire. */
export const effacees = (x: Pick<Sauvegarde, 'garder' | 'copies'>): number => (x.copies.length > x.garder ? x.copies.length + 1 - x.garder : 0);
