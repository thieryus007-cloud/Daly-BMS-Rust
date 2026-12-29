/** Lectures ponctuelles du service : jours d'énergie, ruban d'un jour passé. Le direct passe par `crochets.ts`. */
import { useEffect, useMemo, useState } from 'react';
import { useMaintenant } from './crochets';
import type { MoisEnergie } from './types';

/** Un jour ; ou un mois, `jour` vaut alors « 2026-12 » et `compte` dit combien de ses jours ont un relevé. */
export interface JourEnergie { jour: string; complet: boolean; valeurs: Record<string, number | null>; compte?: [number, number] }
export interface Jours { jours: JourEnergie[]; premier: string | null }
export interface Lecture<T> { donnees: T | null; erreur: string | null }

/** Lit `/api/v1/maison/<chemin>`, et recommence toutes les `minutes` ou quand `relire` change ; `null` : rien à lire. L'ancienne réponse reste
 *  à l'écran pendant un nouvel essai, jamais quand l'adresse change. */
export function useLecture<T>(chemin: string | null, minutes = 5, relire = 0): Lecture<T> {
  const [r, setR] = useState<Lecture<T> & { chemin: string | null }>({ donnees: null, erreur: null, chemin: null }), tour = useMaintenant(minutes * 60000);
  useEffect(() => {
    if (!chemin) return;
    const c = new AbortController(), rater = (texte: string) => setR((a) => ({ chemin, donnees: a.chemin === chemin ? a.donnees : null, erreur: texte }));
    fetch(`/api/v1/maison/${chemin}`, { signal: c.signal })
      .then(async (x) => { const j = await x.json(); if (x.ok) setR({ chemin, donnees: j, erreur: null }); else rater(j.erreur ?? 'Lecture impossible.'); })
      .catch(() => { if (!c.signal.aborted) rater('Le service ne répond pas.'); });
    return () => c.abort();
  }, [chemin, tour, relire]);
  return r.chemin === chemin ? r : { donnees: null, erreur: null };
}
/** Jours de `debut` à `fin`, ou mois si ces bornes s'écrivent « 2026-12 ». */
export function useJours(debut: string, fin: string): Lecture<Jours> {
  const l = useLecture<Jours | { mois: MoisEnergie[]; premier: string | null }>(`energie/${debut.length === 7 ? 'mois' : 'jours'}?debut=${debut}&fin=${fin}`), d = l.donnees;
  const donnees = useMemo(() => d && ('mois' in d ? { premier: d.premier, jours: d.mois.map((m) => ({ jour: m.mois, complet: m.jours === m.jours_du_mois, valeurs: m.valeurs, compte: [m.jours, m.jours_du_mois] as [number, number] })) } : d), [d]);
  return { donnees, erreur: l.erreur };
}
