/** Rangement et phrases des alarmes : fonctions pures (docs/dashboards/ecrans/10-alarmes.md). */
import { heure } from '../../format';
import type { Alarme, ATraiter, Evenement } from '../../types';

export const idAlarme = (a: Pick<Alarme, 'regle' | 'instance'>) => `alarme:${a.regle}:${a.instance}`;
/** Ni vue, ni en sommeil, ni couverte par une autre : la même règle que « À traiter ». */
export const nonVue = (a: Alarme) => !a.acquittee && !a.sommeil && !a.masquee_par;
export const critiques = (l: Alarme[]) => l.filter((a) => a.gravite === 'critique' && nonVue(a));

export function ranger(l: Alarme[]): { vues: Alarme[]; sommeil: Alarme[]; masquees: Alarme[] } {
  return { sommeil: l.filter((a) => a.sommeil), masquees: l.filter((a) => a.masquee_par && !a.sommeil), vues: l.filter((a) => a.active && a.acquittee && !a.sommeil && !a.masquee_par) };
}

export interface Finie { id: string; nom: string; ts: number; duree_ms: number | null; fois: number }
/** Alarmes finies, une ligne par nom, la plus récente devant ; celle qui dure encore n'y est pas. */
export function terminees(l: Evenement[], presentes: Alarme[]): Finie[] {
  const r = new Map<string, Finie>();
  for (const e of l) {
    if (e.type !== 'alarme_resolue') continue;
    const nom = e.texte.replace(/^Alarme terminée\s*:\s*/, ''), deja = r.get(nom);
    if (presentes.some((a) => a.description === nom)) continue;
    if (deja) deja.fois += 1; else r.set(nom, { id: e.id, nom, ts: e.ts, duree_ms: e.duree_ms, fois: 1 });
  }
  return [...r.values()];
}

const NOMBRES = ['', 'Un point', 'Deux points', 'Trois points', 'Quatre points', 'Cinq points'];
export function phraseAlarmes(traiter: ATraiter[], l: Alarme[], finies: Finie[] | null, maintenant: number): string {
  if (traiter.length) return `${NOMBRES[traiter.length] ?? `${traiter.length} points`} à traiter.`;
  const { vues, sommeil } = ranger(l);
  if (vues.length || sommeil.length) return ['Rien de nouveau.', vues.length && `${vues.length === 1 ? 'Une alarme déjà vue dure' : `${vues.length} alarmes déjà vues durent`} encore.`, sommeil.length && `${sommeil.length === 1 ? 'Une alarme' : `${sommeil.length} alarmes`} en sommeil.`].filter(Boolean).slice(0, 2).join(' ');
  return `Aucune alarme.${finies?.length ? ` La dernière s’est terminée ${/^\d/.test(heure(finies[0].ts, maintenant)) ? 'à ' : ''}${heure(finies[0].ts, maintenant)}.` : ''}`;
}
