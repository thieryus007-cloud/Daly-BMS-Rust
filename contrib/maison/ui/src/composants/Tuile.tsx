import { useMaintenant, useObjet, usePoints } from '../crochets';
import { LUS, presenter } from '../presenter';
import type { Objet } from '../types';
import { TuileVue } from './TuileVue';

/** Tuile d'un appareil : tout vient du registre et de ses points. */
export function Tuile({ objet }: { objet: string }) {
  const o = useObjet(objet);
  return o ? <Vue o={o} /> : null;
}
function Vue({ o }: { o: Objet }) {
  const lire = usePoints(o.id, LUS[o.genre]), maintenant = useMaintenant(10000);
  return <TuileVue p={presenter(o, lire, maintenant)} />;
}
