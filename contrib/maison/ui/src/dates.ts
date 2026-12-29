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

export const cleMois = (ts: number): string => cleJour(ts).slice(0, 7);
/** Premier jour d'un mois écrit « 2026-12 » ; `null` si ce n'en est pas un. */
export const moisDe = (cle: string): number | null => jourDe(`${cle}-01`);
/** « Décembre 2026 » */
export const moisLong = (ts: number) => majuscule(ecrire(ts, { month: 'long', year: 'numeric' }));
/** « déc. », « mai » */
export const moisCourt = (ts: number) => new Date(ts).toLocaleDateString('fr-FR', { month: 'short' });
/** Nom entier d'un jour ou d'un mois d'après sa clé. */
export const nomEntier = (cle: string) => (cle.length === 7 ? moisLong(moisDe(cle)!) : jourLong(jourDe(cle)!));

export type Genre = 'semaine' | 'mois' | 'annee' | '12mois';
export interface Periode {
  genre: Genre; debut: number; fin: number; titre: string; // `fin` : premier instant de la période suivante
  jours: string[];                 // jours, ou mois d'une année ou de douze mois glissants
  avant: string[];                 // les mêmes, un an, un mois ou une semaine plus tôt
  precedente: string; suivante: string | null; // début, pour l'adresse ; `null` : la période est en cours
}
/** Semaine du lundi au dimanche, mois civil ou année civile, qui contient le jour `cle` (aujourd'hui à défaut) ; ou les douze mois qui finissent par le sien. */
export function periodeDe(genre: Genre, cle: string | null, maintenant: number): Periode {
  const t = Math.min(jourDe(cle) ?? maintenant, maintenant), d = new Date(t), mois = (n: number) => new Date(d.getFullYear(), d.getMonth() + n, 1).getTime();
  if (genre === 'annee') {
    const a = d.getFullYear(), douze = (n: number) => Array.from({ length: 12 }, (_, i) => `${n}-${deux(i + 1)}`), premier = (n: number) => cleJour(new Date(n, 0, 1).getTime());
    return { genre, debut: new Date(a, 0, 1).getTime(), fin: new Date(a + 1, 0, 1).getTime(), jours: douze(a), titre: String(a), avant: douze(a - 1), precedente: premier(a - 1), suivante: a < new Date(maintenant).getFullYear() ? premier(a + 1) : null };
  }
  if (genre === '12mois') {
    const douze = (fin: number) => Array.from({ length: 12 }, (_, i) => cleMois(mois(fin - 11 + i))), memeAnnee = new Date(mois(-11)).getFullYear() === d.getFullYear();
    return { genre, debut: mois(-11), fin: mois(1), jours: douze(0), titre: `${moisCourt(mois(-11))}${memeAnnee ? '' : ` ${new Date(mois(-11)).getFullYear()}`} – ${moisCourt(mois(0))} ${d.getFullYear()}`, avant: douze(-12), precedente: cleJour(mois(-1)), suivante: mois(1) <= maintenant ? cleJour(mois(1)) : null };
  }
  const debut = genre === 'mois' ? mois(0) : minuit(t, -((d.getDay() + 6) % 7)), suivant = genre === 'mois' ? mois(1) : minuit(debut, 7), precedent = genre === 'mois' ? mois(-1) : minuit(debut, -7);
  const liste = (a: number, b: number) => { const l: string[] = []; for (let x = a; x < b; x = minuit(x, 1)) l.push(cleJour(x)); return l; };
  const fin = minuit(suivant, -1), memeMois = new Date(debut).getMonth() === new Date(fin).getMonth();
  const titre = genre === 'mois' ? moisLong(debut) : `${memeMois ? new Date(debut).getDate() : ecrire(debut, { day: 'numeric', month: 'long' })} – ${ecrire(fin, { day: 'numeric', month: 'long' })}`;
  return { genre, debut, fin: suivant, jours: liste(debut, suivant), titre, avant: liste(precedent, debut), precedente: cleJour(precedent), suivante: suivant <= maintenant ? cleJour(suivant) : null };
}
