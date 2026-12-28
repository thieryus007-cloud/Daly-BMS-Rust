import { lazy, Suspense } from 'react';
import { Barriere } from './composants/Barriere';
import { Cadre } from './composants/Cadre';
import { Entete } from './composants/Entete';
import { Attente } from './composants/Silhouette';
import { ecranDe, Lien, useRoute, useTitre } from './routes';

const FeuilleAppareil = lazy(() => import('./ecrans/FeuilleAppareil'));

export function App() {
  const { chemin, parametres } = useRoute(), appareil = parametres.get('appareil'), ecran = ecranDe(chemin), Page = ecran?.page;
  useTitre(ecran ? (ecran.chemin === '/' ? '' : ecran.titre) : 'Adresse inconnue');
  return (
    <Cadre>
      <Barriere ecran key={ecran?.chemin ?? ''}>
        <Suspense fallback={<Attente />}>
          {Page ? <Page /> : <Entete titre="Cet écran n’existe pas." phrase={<Lien vers="/">Revenir au début</Lien>} />}
        </Suspense>
      </Barriere>
      {/* La feuille d'un appareil s'ouvre par-dessus n'importe quel écran. */}
      {ecran && appareil && <Barriere key={appareil}><Suspense fallback={null}><FeuilleAppareil id={appareil} /></Suspense></Barriere>}
      <div id="annonces" className="hors-vue" aria-live="polite" />
    </Cadre>
  );
}
