import type { ComponentType } from 'react';
import { Barriere } from '../composants/Barriere';
import { Entete } from '../composants/Entete';
import { Onglets } from '../composants/Onglets';
import { Attente, Silhouette } from '../composants/Silhouette';
import { useSujet } from '../crochets';
import { Lien, useRoute } from '../routes';
import Batteries from './energie/Batteries';
import { phraseEnergie } from './energie/calculs';
import EtSi from './energie/EtSi';
import Historique from './energie/Historique';
import Jour from './energie/Jour';
import Maintenant from './energie/Maintenant';
import Solaire from './energie/Solaire';
import Synoptique from './energie/Synoptique';
import Usages from './energie/Usages';

const ONGLETS: [chemin: string, titre: string, page: ComponentType][] = [
  ['/energie', 'Maintenant', Maintenant], ['/energie/jour', 'Jour', Jour], ['/energie/historique', 'Historique', Historique], ['/energie/batteries', 'Batteries', Batteries],
  ['/energie/solaire', 'Solaire', Solaire], ['/energie/usages', 'Usages', Usages], ['/energie/synoptique', 'Synoptique', Synoptique], ['/energie/et-si', 'Et si', EtSi],
];
const LIENS = ONGLETS.map(([c, t]) => [c, t] as const);

/** D'où vient l'énergie, où va-t-elle, et en aurai-je assez ? Écran en lecture seule. */
export default function Energie() {
  const s = useSujet('synthese'), bridees = useSujet('solaire')?.bridees ?? null, { chemin } = useRoute();
  const actif = ONGLETS.find(([c]) => c === chemin.replace(/\/+$/, '')), Page = actif?.[2];
  return (
    <>
      <Entete titre="Énergie" phrase={s ? phraseEnergie(s.energie, bridees) : <Attente />} />
      <Onglets liste={LIENS} actif={actif?.[0] ?? ''} libelle="Énergie" />
      {!Page ? <p>Cette page n’existe pas. <Lien vers="/energie">Voir l’énergie maintenant</Lien></p> : !s ? <Silhouette hauteur={420} /> : <Barriere key={chemin}><Page /></Barriere>}
    </>
  );
}
