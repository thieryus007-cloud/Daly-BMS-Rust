import { Feuille } from '../composants/Feuille';
import { Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useSujet } from '../crochets';
import { fermerFeuille } from '../routes';
import { Direct } from './cameras/Direct';
import { Orientation } from './cameras/Orientation';

/** `?camera=<id>` : une caméra en grand, en direct (docs/dashboards/05-cameras-portier.md § 5). */
export default function FeuilleCamera({ id }: { id: string }) {
  const l = useSujet('cameras'), r = useSujet('registre'), c = l?.find((x) => x.id === id), lieu = r?.zones.find((z) => z.id === c?.lieu)?.nom;
  if (l && !c) return <Feuille titre="Cette caméra n’existe pas." surFermeture={fermerFeuille}><Vide texte="Elle a peut-être été retirée." /></Feuille>;
  return (
    <Feuille titre={c?.nom ?? 'Caméra'} surtitre={lieu} icone="cctv" large surFermeture={fermerFeuille}>
      {!c ? <Silhouette hauteur={420} /> : c.coupee ? <Vide icone="cctv" texte="Les caméras sont coupées." /> : <><Direct c={c} /><Orientation c={c} /></>}
      <p className="petit att">Aucun enregistrement. Les images restent dans la maison.</p>
    </Feuille>
  );
}
