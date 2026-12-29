import { Interrupteur } from '../../composants/Interrupteur';
import { useActives, useCommande } from '../../crochets';
import type { Automatisme } from '../../types';

export interface Pause { marche: boolean; echec: string | null; changer: (marche: boolean) => void }
/** Mettre en pause et remettre en service : l'état demandé se voit tout de suite, puis celui de home-rules. */
export function usePause(a: Automatisme): Pause {
  const [c, envoyer] = useCommande(`automatisme:${a.id}`, 'etat');
  return { marche: c.etape === 'demande' ? c.voulu === 'actif' : a.etat === 'actif', echec: c.etape === 'echec' ? c.message : null, changer: (v) => envoyer(v ? 'actif' : 'inactif') };
}
/** Seuls les automatismes permis dans la configuration ont un interrupteur : jamais un prioritaire. */
export function Marche({ a, p }: { a: Automatisme; p: Pause }) {
  const actives = useActives();
  return a.pausable && actives !== 'non' ? <Interrupteur marche={p.marche} libelle={a.nom} desactive={actives === 'coupe'} surChoix={p.changer} /> : null;
}
export function Puces({ a, pause }: { a: Automatisme; pause: boolean }) {
  const l = [a.prioritaire && 'Prioritaire', pause && 'En pause', a.suspendu !== null && 'Suspendu', a.etat === 'observation' && 'Observe', a.brouillon && 'Brouillon'].filter((x): x is string => !!x);
  return l.length ? <span className="puces">{l.map((x) => <span key={x} className="puce">{x}</span>)}</span> : null;
}
