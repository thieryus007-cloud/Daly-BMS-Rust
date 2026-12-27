/** Jours et périodes en heure locale. Un jour s'écrit « 2026-12-27 », dans les adresses comme dans le service. */
import { minuit } from './format';

const deux = (n: number) => String(n).padStart(2, '0');
export const cleJour = (ts: number): string => { const d = new Date(ts); return `${d.getFullYear()}-${deux(d.getMonth() + 1)}-${deux(d.getDate())}`; };
/** Minuit de ce jour ; `null` si ce n'est pas une date. */
export function jourDe(cle: string | null): number | null {
  const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(cle ?? '');
  if (!m) return null;
  const t = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime();
  return cleJour(t) === cle ? t : null;
}
const majuscule = (t: string) => t[0].toUpperCase() + t.slice(1);
const ecrire = (ts: number, o: Intl.DateTimeFormatOptions) => new Date(ts).toLocaleDateString('fr-FR', o).replace(/^1 /, '1er ').replace(/ 1 /, ' 1er ');
/** « Samedi 26 décembre » */
export const jourLong = (ts: number) => majuscule(ecrire(ts, { weekday: 'long', day: 'numeric', month: 'long' }));
/** « sam. 26 » */
export const jourCourt = (ts: number) => new Date(ts).toLocaleDateString('fr-FR', { weekday: 'short', day: 'numeric' });
/** « 29 décembre 2026 » */
export const dateLongue = (ts: number) => ecrire(ts, { day: 'numeric', month: 'long', year: 'numeric' });

export type Genre = 'semaine' | 'mois';
export interface Periode {
  genre: Genre; debut: number; jours: string[]; titre: string;
  avant: string[];                 // jours de la période précédente
  precedente: string; suivante: string | null; // début, pour l'adresse ; `null` : la période est en cours
}
/** Semaine du lundi au dimanche, ou mois civil, qui contient le jour `cle` (aujourd'hui à défaut). */
export function periodeDe(genre: Genre, cle: string | null, maintenant: number): Periode {
  const t = Math.min(jourDe(cle) ?? maintenant, maintenant), d = new Date(t), mois = (n: number) => new Date(d.getFullYear(), d.getMonth() + n, 1).getTime();
  const debut = genre === 'mois' ? mois(0) : minuit(t, -((d.getDay() + 6) % 7)), suivant = genre === 'mois' ? mois(1) : minuit(debut, 7), precedent = genre === 'mois' ? mois(-1) : minuit(debut, -7);
  const liste = (a: number, b: number) => { const l: string[] = []; for (let x = a; x < b; x = minuit(x, 1)) l.push(cleJour(x)); return l; };
  const fin = minuit(suivant, -1), memeMois = new Date(debut).getMonth() === new Date(fin).getMonth();
  const titre = genre === 'mois' ? majuscule(ecrire(debut, { month: 'long', year: 'numeric' })) : `${memeMois ? new Date(debut).getDate() : ecrire(debut, { day: 'numeric', month: 'long' })} – ${ecrire(fin, { day: 'numeric', month: 'long' })}`;
  return { genre, debut, jours: liste(debut, suivant), titre, avant: liste(precedent, debut), precedente: cleJour(precedent), suivante: suivant <= maintenant ? cleJour(suivant) : null };
}
