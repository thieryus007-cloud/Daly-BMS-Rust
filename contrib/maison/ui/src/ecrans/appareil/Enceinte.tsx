import { Icone } from '../../composants/Icone';
import { Pourquoi } from '../../composants/Pourquoi';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useActives, useSujet } from '../../crochets';
import { Lien } from '../../routes';
import type { Objet } from '../../types';
import { Automatismes } from './Communs';
import { Empeche } from './Lampe';
import { Lecteur } from './Lecteur';

/** Feuille de l'enceinte : le lecteur, puis ce qui l'a lancée ou arrêtée. */
export function Enceinte({ o }: { o: Objet; joignable: boolean }) {
  const l = useSujet('musique'), actives = useActives();
  if (!l) return <Silhouette hauteur={240} />;
  if (l.etat === 'absente') return <><Vide icone="cloud-off" texte="L’enceinte n’est pas connectée." /><Automatismes objet={o.id} /></>;
  return (
    <>
      <Lecteur l={l} />
      <Empeche joignable actives={actives} />
      <Lien className="lien" vers="/musique">Lancer une liste ou un album<Icone nom="chevron-right" /></Lien>
      <Pourquoi o={o} relire={l.etat === 'lecture' ? 1 : 0} />
      <Automatismes objet={o.id} />
    </>
  );
}
