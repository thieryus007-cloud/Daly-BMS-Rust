import { lazy, Suspense, useLayoutEffect } from 'react';
import { Barriere } from './composants/Barriere';
import { Cadre } from './composants/Cadre';
import { Entete } from './composants/Entete';
import { Attente } from './composants/Silhouette';
import { ecranDe, Lien, useRoute, useTitre } from './routes';
import { forcerSombre } from './theme';

const FeuilleAppareil = lazy(() => import('./ecrans/FeuilleAppareil')), FeuilleReglages = lazy(() => import('./composants/FeuilleReglages')), FeuilleAutomatisme = lazy(() => import('./ecrans/FeuilleAutomatisme'));

export function App() {
  const { chemin, parametres } = useRoute(), appareil = parametres.get('appareil'), reglages = parametres.get('reglages'), automatisme = parametres.get('automatisme'), ecran = ecranDe(chemin), Page = ecran?.page;
  useTitre(ecran ? (ecran.chemin === '/' ? '' : ecran.titre) : 'Adresse inconnue');
  useLayoutEffect(() => forcerSombre(!!ecran?.sombre), [ecran]);
  return (
    <Cadre>
      <Barriere ecran key={ecran?.chemin ?? ''}>
        <Suspense fallback={<Attente />}>
          {Page ? <Page /> : <Entete titre="Cet écran n’existe pas." phrase={<Lien vers="/">Revenir au début</Lien>} />}
        </Suspense>
      </Barriere>
      {/* La feuille d'un appareil ou d'un programme s'ouvre par-dessus n'importe quel écran. */}
      {ecran && appareil && <Barriere key={appareil}><Suspense fallback={null}><FeuilleAppareil id={appareil} /></Suspense></Barriere>}
      {ecran && !appareil && reglages && <Barriere key={reglages}><Suspense fallback={null}><FeuilleReglages id={reglages} /></Suspense></Barriere>}
      {ecran && !appareil && !reglages && automatisme && <Barriere key={automatisme}><Suspense fallback={null}><FeuilleAutomatisme id={automatisme} /></Suspense></Barriere>}
      <div id="annonces" className="hors-vue" aria-live="polite" />
    </Cadre>
  );
}
