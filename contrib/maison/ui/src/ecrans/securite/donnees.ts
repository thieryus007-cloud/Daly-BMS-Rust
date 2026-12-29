import { useMemo } from 'react';
import { useMaintenant, useSujet, useValeurs, type Historique } from '../../crochets';
import { useLecture } from '../../lecture';
import type { Evenement, Registre } from '../../types';
import { lignesEvenements, lignesMoments, presences, recentes, type LigneJournal, type Serie, type Sorte } from './calculs';

const PAR_DEMANDE = 6;
/** États de plusieurs capteurs sur une période ; le direct prolonge ce que la dernière lecture ne sait pas encore. */
export function useEtats(points: string[], debut: number, fin: number): { lire: (point: string) => Serie; pret: boolean; erreur: string | null } {
  const adresse = (i: number) => { const l = points.slice(i * PAR_DEMANDE, (i + 1) * PAR_DEMANDE); return l.length ? `historique?points=${l.join(',')}&debut=${debut}&fin=${fin}&max=400` : null; };
  const lus = [useLecture<Historique>(adresse(0), 1), useLecture<Historique>(adresse(1), 1), useLecture<Historique>(adresse(2), 1)], vif = useValeurs(points), maintenant = useMaintenant(10000);
  const besoin = Math.ceil(points.length / PAR_DEMANDE), series = lus.flatMap((x) => x.donnees?.series ?? []);
  const lire = (point: string): Serie => {
    const l = (series.find((s) => s.point === point)?.valeurs ?? []) as [number, unknown][], v = vif(point), der = l.at(-1);
    return v?.ts && v.d && fin >= maintenant && v.ts > (der?.[0] ?? 0) && Boolean(v.v) !== der?.[1] ? [...l, [v.ts, Boolean(v.v)]] : l;
  };
  return { lire, pret: lus.slice(0, besoin).every((x) => x.donnees), erreur: lus.find((x) => x.erreur)?.erreur ?? null };
}

const TYPES = 'alarme_declenchee,alarme_acquittee,alarme_resolue,changement', GARDE_PRESENCES_MS = 14 * 86400000;
/** Une journée de la maison : passages, portes, alarmes et changements, du plus récent au plus ancien. */
export function useJournal(r: Registre, debut: number, fin: number, sorte: Sorte | 'tout' = 'tout'): { lignes: LigneJournal[]; pret: boolean; erreur: string | null } {
  const minute = useMaintenant(60000), garde = minute - debut < GARDE_PRESENCES_MS, borne = Math.min(fin, minute + 60000), alarmes = useSujet('alarmes');
  const capteurs = useMemo(() => [...presences(r).map((p) => ({ ...p, point: `${p.id}/occupied`, porte: false })), ...r.objets.filter((o) => o.genre === 'mouvement' && !o.masque).map((o) => ({ id: o.id, nom: o.court, point: `${o.id}/motion`, porte: true }))], [r]);
  const e = useEtats(garde ? capteurs.map((c) => c.point) : [], debut, borne), v = useLecture<Evenement[]>(`evenements?types=${TYPES}&debut=${debut}&fin=${fin}&limite=500`, 1, (alarmes?.liste.length ?? 0) * 1000 + (alarmes?.resume.a_traiter ?? 0));
  const l = [...(garde ? capteurs.flatMap((c) => lignesMoments(c.id, c.nom, e.lire(c.point), debut, Math.min(fin, minute), minute, c.porte)) : []), ...lignesEvenements(v.donnees ?? [])];
  return { lignes: recentes(l.filter((x) => sorte === 'tout' || x.sorte === sorte)), pret: e.pret && !!v.donnees, erreur: e.erreur ?? v.erreur };
}
