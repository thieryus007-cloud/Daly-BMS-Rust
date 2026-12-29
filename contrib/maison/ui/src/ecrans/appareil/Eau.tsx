import { EtatEau } from '../../composants/CarteEau';
import { Pourquoi } from '../../composants/Pourquoi';
import { Segments, useChoix } from '../../composants/Segments';
import { Courbe } from '../../dessins/Courbe';
import { consigne } from '../../format';
import type { Objet } from '../../types';
import { Automatismes } from './Communs';
import { DUREES } from './Temperature';

const degres = (v: number) => `${v}°`;
/** Chauffe-eau : son état, puis la température de la cuve et celle qui est visée. */
export function Eau({ o }: { o: Objet; joignable: boolean }) {
  const [duree, setDuree] = useChoix('maison.temperature', DUREES);
  return (
    <>
      <EtatEau />
      <Pourquoi o={o} />
      <section>
        <div className="titre"><h2>Température de la cuve</h2><Segments classe="pousse" libelle="Durée des courbes" valeurs={DUREES} actif={duree} surChoix={setDuree} /></div>
        <Courbe points={[{ point: `${o.id}/temp_c`, nom: 'Eau', couleur: '--m-chaud' }, { point: `${o.id}/cible_c`, nom: 'Cible', couleur: '--m-frais' }]} heures={Number(duree)} libelle="Température de la cuve" format={consigne} axeY={degres} libre />
      </section>
      <Automatismes objet={o.id} />
    </>
  );
}
