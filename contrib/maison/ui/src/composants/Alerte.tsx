import { useEffect, useRef } from 'react';
import { annoncer, useActives, useCommande, useSujet } from '../crochets';
import { critiques, idAlarme } from '../ecrans/alarmes/calculs';
import { Lien, useRoute } from '../routes';
import type { Alarme } from '../types';
import { Icone } from './Icone';

/** Alarme critique non vue, sous le titre de chaque écran ; l'Accueil et Alarmes la montrent déjà. */
export function Alerte() {
  const { chemin } = useRoute(), l = critiques(useSujet('alarmes')?.liste ?? []);
  if (!l.length || chemin === '/' || chemin === '/alarmes') return null;
  return (
    <div className="alerte">
      <Icone nom="octagon-alert" /><span className="coupe-txt">{l.length === 1 ? l[0].description : `${l.length} alarmes critiques`}</span>
      <Lien className="btn pousse" vers="/alarmes">Voir</Lien>{l.length === 1 && <Vu a={l[0]} />}
    </div>
  );
}
function Vu({ a }: { a: Alarme }) {
  const actives = useActives(), [c, envoyer] = useCommande(idAlarme(a), 'acquitter');
  return actives === 'non' ? null : <button type="button" className="btn" disabled={actives !== 'oui' || c.etape === 'demande'} onClick={() => envoyer({ regle: a.regle, instance: a.instance })}>J’ai vu</button>;
}
/** Dit une fois chaque alarme critique au lecteur d'écran, quel que soit l'écran affiché. */
export function useAnnonces() {
  const l = useSujet('alarmes')?.liste, dites = useRef(new Set<string>());
  useEffect(() => {
    const ici = critiques(l ?? []), neuves = ici.filter((a) => !dites.current.has(idAlarme(a)));
    dites.current = new Set(ici.map(idAlarme));
    if (neuves.length) annoncer(`Alarme critique : ${neuves.map((a) => a.description).join(', ')}.`);
  }, [l]);
}
