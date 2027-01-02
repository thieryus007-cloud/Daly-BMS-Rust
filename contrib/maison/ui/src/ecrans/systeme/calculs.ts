/** Écran Système : seuils et phrases (docs/dashboards/ecrans/11-systeme.md, 02-donnees.md § 10). */
import { age, heure, nombre } from '../../format';
import type { AccesReseau, AppareilSuivi, EtatVie, Instant, Nombre, Sauvegarde } from '../../types';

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

/** Qui entre aujourd'hui, en une phrase. */
export function etatReseau(r: AccesReseau, maintenant: number): string {
  if (r.attend) return 'Votre choix s’applique…';
  if (r.ferme && r.jusqua_ts !== null) return `Fermé à l’essai jusqu’à ${heure(r.jusqua_ts, maintenant)} : vérifiez vos écrans et vos appareils, puis gardez ou rouvrez.`;
  if (r.ferme) return 'Réservé aux appareils connus. Un inconnu ne peut ni lire ni commander.';
  return `${r.essai_expire ? 'L’essai n’a pas été confirmé, tout est rouvert. ' : ''}Ouvert à tous ceux du réseau. Chaque appareil qui se connecte au Pi5 est noté ici.`;
}
/** Ce que fermer couperait : les inconnus vus depuis une semaine. */
export function perdants(r: AccesReseau, maintenant: number): string {
  const l = r.appareils.filter((a) => !a.connu && maintenant - a.dernier_ts < 7 * 86400000);
  if (!l.length) return 'Aucun appareil vu cette semaine ne perdrait l’accès.';
  const noms = l.slice(0, 4).map((a) => `${a.nom}${a.adresse ? ` (${a.adresse})` : ''}`).join(', ');
  return `${l.length === 1 ? 'Un appareil vu cette semaine perdrait' : `${nombre(l.length)} appareils vus cette semaine perdraient`} l’accès : ${noms}${l.length > 4 ? '…' : '.'}`;
}

export const majuscule = (t: string): string => t.charAt(0).toUpperCase() + t.slice(1);
export const minuscule = (t: string): string => t.charAt(0).toLowerCase() + t.slice(1);
/** « 5 appareils en apprentissage : les premiers jugés dans 2 jours. » */
export function apprentissage(l: Pick<AppareilSuivi, 'jours' | 'faut'>[]): string {
  const reste = Math.max(1, Math.min(...l.map((x) => (x.faut ?? 0) - (x.jours ?? 0))));
  return `${l.length} ${l.length > 1 ? 'appareils' : 'appareil'} en apprentissage : encore ${reste} ${reste > 1 ? 'jours' : 'jour'} de mesures au moins.`;
}
