import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { useMaintenant, useSujet } from '../crochets';
import { Coupe } from '../dessins/Coupe';
import { Lien, useRoute } from '../routes';
import { UnePiece } from './pieces/UnePiece';
import { phraseMaison } from './pieces/calculs';

const VUES = [['tout', 'Tout'], ['temperature', 'Température'], ['lumieres', 'Lumières']] as const;

/** `/pieces` : la maison en coupe ; `/pieces/<zone>` : une pièce (docs/dashboards/ecrans/03-pieces.md). */
export default function Pieces() {
  const { chemin } = useRoute(), id = decodeURIComponent(chemin.split('/')[2] ?? ''), registre = useSujet('registre'), s = useSujet('synthese'), maintenant = useMaintenant(60000), [vue, setVue] = useChoix('maison.coupe', VUES);
  if (!registre || !s) return <><Entete titre="Pièces" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  if (id) {
    const z = registre.zones.find((x) => x.id === id);
    return z ? <UnePiece key={z.id} z={z} r={registre} p={s.pieces[z.id]} /> : <Entete titre="Cette pièce n’existe pas." phrase={<Lien vers="/pieces">Voir toutes les pièces</Lien>} />;
  }
  return (
    <>
      <Entete titre="Pièces" phrase={phraseMaison(registre, s.pieces, maintenant)} />
      <Carte titre="La maison" plus={<Segments classe="pousse" libelle="Ce que montre la coupe" valeurs={VUES} actif={vue} surChoix={setVue} />}><Coupe registre={registre} pieces={s.pieces} vue={vue} grande /></Carte>
    </>
  );
}
