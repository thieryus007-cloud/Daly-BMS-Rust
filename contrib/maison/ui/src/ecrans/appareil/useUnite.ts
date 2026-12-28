import { useActives, useCommande, useSujet } from '../../crochets';
import type { UniteClim } from '../../types';
import { appliquer, type Reglage } from './reglages';

/** Un climatiseur et ses commandes ; les gestes rapprochés partent ensemble (0,7 s). */
export function useUnite(id: string) {
  const c = useSujet('clim'), brute = c?.unites.find((x) => x.id === id), actives = useActives();
  const [reglage, regler] = useCommande(id, 'reglage', 700), [, suspendre] = useCommande(id, 'suspension');
  const u: UniteClim | undefined = brute && appliquer(brute, reglage);
  return {
    charge: c !== undefined, u, saison: c?.budget.saison, actives, fige: actives !== 'oui' || !u?.en_ligne, enVol: reglage.etape === 'demande',
    regler: (r: Reglage) => regler(r), reprendre: () => suspendre('none'),
  };
}
