import { Carte } from '../../composants/Carte';
import { useMaintenant, useSujet } from '../../crochets';
import { Lien } from '../../routes';
import type { Radar } from '../../types';
import { etatRadar } from './calculs';
import { Plan } from './Plan';

export const objetRadar = (id: string) => `radar:${id}`;
export const useRadarsDe = (lieu: string): Radar[] => (useSujet('radars') ?? []).filter((r) => r.lieu === lieu);

/** Le ou les radars d'une pièce, sur sa page ; avec plusieurs, chaque carte porte le nom du sien. */
export function RadarsDe({ l, ordre }: { l: Radar[]; ordre?: number }) {
  const maintenant = useMaintenant(10000);
  return <>{l.map((r) => <Carte key={r.id} titre={l.length > 1 ? `Présence · ${r.nom}` : 'Présence'} ordre={ordre} lien={{ texte: etatRadar(r, maintenant), vers: `/presence/${r.id}` }} classe="carte-r"><Lien vers={`/presence/${r.id}`} aria-label={`Plan en direct, ${r.nom}`}><Plan r={r} mini /></Lien></Carte>)}</>;
}
