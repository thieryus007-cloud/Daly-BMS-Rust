/** Automatismes : ce qui se range, se dit et se met en pause (docs/dashboards/ecrans/09-automatismes.md). */
import type { NomIcone } from '../../composants/Icone';
import type { Automatisme } from '../../types';

export const THEMES: [Automatisme['theme'], string, NomIcone][] = [
  ['lumieres', 'Lumières', 'lightbulb'], ['climatisation', 'Climatisation', 'thermometer'], ['eau', 'Eau chaude', 'droplets'], ['musique', 'Musique et annonces', 'music-2'],
  ['appareils', 'Appareils', 'plug'], ['energie', 'Énergie', 'zap'], ['surveillance', 'Surveillance', 'shield'],
];
export type Vue = 'service' | 'arret' | 'tous';
export const VUES: readonly (readonly [Vue, string])[] = [['service', 'En service'], ['arret', 'À l’arrêt'], ['tous', 'Tous']];

type Etat = Pick<Automatisme, 'etat' | 'pausable'>;
/** Mis en pause d'ici : il reste dans « En service », pour qu'on le retrouve et qu'on le remette. */
export const enPause = (a: Etat): boolean => a.pausable && a.etat === 'inactif';
/** « À l'arrêt » : versions gardées en réserve. */
export const montrer = (a: Etat, vue: Vue): boolean => vue === 'tous' || (a.etat !== 'inactif' || enPause(a)) === (vue === 'service');

export interface Groupe { theme: Automatisme['theme']; nom: string; icone: NomIcone; liste: Automatisme[] }
export function groupes(l: Automatisme[], vue: Vue): Groupe[] {
  const vus = l.filter((a) => montrer(a, vue));
  return THEMES.map(([theme, nom, icone]) => ({ theme, nom, icone, liste: vus.filter((a) => a.theme === theme).sort((a, b) => a.nom.localeCompare(b.nom, 'fr', { numeric: true })) })).filter((g) => g.liste.length);
}

const majuscule = (t: string): string => t.charAt(0).toUpperCase() + t.slice(1);
/** « 24 en service · prochain : préchauffage à 14:30 » → « 24 en service. Prochain : préchauffage à 14:30. » */
export function phraseAutomatismes(resume: string, l: Etat[]): string {
  const [combien, ...suite] = resume.split(' · '), n = l.filter(enPause).length;
  return [combien, ...(n ? [n === 1 ? 'Un en pause' : `${n} en pause`] : []), ...suite].map((t) => `${majuscule(t)}.`).join(' ');
}

export const etatDit = (a: Automatisme): string => (a.etat === 'actif' ? (a.suspendu ? 'Suspendu' : 'En service') : enPause(a) ? 'En pause' : a.etat === 'observation' ? 'Observe, sans commander' : 'À l’arrêt');
