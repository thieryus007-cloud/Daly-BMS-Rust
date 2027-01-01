import { lazy, Suspense } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Onglets } from '../composants/Onglets';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useMaintenant, useSujet } from '../crochets';
import { Coupe } from '../dessins/Coupe';
import { Lien, useRoute } from '../routes';
import { UnePiece } from './pieces/UnePiece';
import { phraseMaison } from './pieces/calculs';
import { adresse, niveauDe, useSommaire } from './pieces/etages';

const Maquette = lazy(() => import('./pieces/Maquette')), Plans = lazy(() => import('./pieces/Plans'));

const VUES = [['tout', 'Tout'], ['temperature', 'Température'], ['lumieres', 'Lumières']] as const;

/** `/pieces` : la maison en coupe ; `/pieces/<zone>` : une pièce (docs/dashboards/ecrans/03-pieces.md) ; `/pieces/maquette` et
 *  `/pieces/plans`, si le Pi5 en a (ecrans/16-maquette.md). */
export default function Pieces() {
  const { chemin, parametres } = useRoute(), id = decodeURIComponent(chemin.split('/')[2] ?? ''), registre = useSujet('registre'), s = useSujet('synthese'), maintenant = useMaintenant(60000), [vue, setVue] = useChoix('maison.coupe', VUES), { donnees: plans, erreur } = useSommaire();
  if (!registre || !s) return <><Entete titre="Pièces" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  const volume = id === 'maquette' || id === 'plans';
  if (id && !volume) {
    const z = registre.zones.find((x) => x.id === id);
    return z ? <UnePiece key={z.id} z={z} r={registre} p={s.pieces[z.id]} /> : <Entete titre="Cette pièce n’existe pas." phrase={<Lien vers="/pieces">Voir toutes les pièces</Lien>} />;
  }
  const niveau = plans && niveauDe(plans, parametres.get('niveau')), onglets = [['/pieces', 'En coupe'], [adresse('maquette', niveau?.id), 'Maquette 3D'], [adresse('plans', niveau?.id), 'Plans']] as const;
  return (
    <>
      <Entete titre="Pièces" phrase={phraseMaison(registre, s.pieces, maintenant)} />
      {!!plans?.niveaux.length && <Onglets liste={onglets} actif={onglets[id === 'maquette' ? 1 : id === 'plans' ? 2 : 0][0]} libelle="Façons de voir la maison" />}
      {volume && (!plans ? (erreur ? <Carte><Vide icone="cloud-off" texte={erreur} /></Carte> : <Silhouette hauteur={520} />) : !plans.niveaux.length ? <Carte><Vide icone="layers" texte="Il n’y a pas de maquette sur ce service." action={<Lien className="btn" vers="/pieces">Voir la maison en coupe</Lien>} /></Carte>
        : <Suspense fallback={<Silhouette hauteur={520} />}>{id === 'maquette' ? <Maquette s={plans} niveau={niveau} registre={registre} pieces={s.pieces} /> : <Plans s={plans} niveau={niveau} />}</Suspense>)}
      {!volume && <Carte titre="La maison" plus={<Segments classe="pousse" libelle="Ce que montre la coupe" valeurs={VUES} actif={vue} surChoix={setVue} />}><Coupe registre={registre} pieces={s.pieces} vue={vue} grande /></Carte>}
    </>
  );
}
