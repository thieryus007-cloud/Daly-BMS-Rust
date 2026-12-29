import { lazy, Suspense, useLayoutEffect } from 'react';
import { AnnonceExtinction } from './composants/AnnonceExtinction';
import { Barriere } from './composants/Barriere';
import { Cadre } from './composants/Cadre';
import { Entete } from './composants/Entete';
import { Attente } from './composants/Silhouette';
import { useRechercheOuverte } from './raccourcis';
import { ecranDe, Lien, useRoute, useTitre } from './routes';
import { forcerSombre } from './theme';
import { useRetour } from './veille';

const FeuilleAppareil = lazy(() => import('./ecrans/FeuilleAppareil')), FeuilleReglages = lazy(() => import('./composants/FeuilleReglages')), FeuilleAutomatisme = lazy(() => import('./ecrans/FeuilleAutomatisme')), FeuilleCamera = lazy(() => import('./ecrans/FeuilleCamera'));
const Kiosque = lazy(() => import('./ecrans/Kiosque')), Favoris = lazy(() => import('./ecrans/Favoris')), Recherche = lazy(() => import('./composants/Recherche'));

export function App() {
  const { chemin, parametres } = useRoute(), appareil = parametres.get('appareil'), reglages = parametres.get('reglages'), automatisme = parametres.get('automatisme'), favoris = parametres.has('favoris'), camera = parametres.get('camera'), mural = /^\/kiosque\/(salon|entree|chambre)\/?$/.exec(chemin)?.[1] as 'salon' | 'entree' | 'chambre' | undefined, cherche = useRechercheOuverte(), ecran = ecranDe(chemin), Page = ecran?.page;
  useTitre(ecran ? (ecran.chemin === '/' ? '' : ecran.titre) : 'Adresse inconnue');
  useLayoutEffect(() => forcerSombre(!!mural || !!ecran?.sombre), [mural, ecran]);
  useRetour(chemin, !!mural, !!(appareil || reglages || automatisme || camera));
  const dessus = (
    <>
      {/* La feuille d'un appareil ou d'un programme s'ouvre par-dessus n'importe quel écran. */}
      {ecran && appareil && <Barriere key={appareil}><Suspense fallback={null}><FeuilleAppareil id={appareil} /></Suspense></Barriere>}
      {ecran && !appareil && reglages && <Barriere key={reglages}><Suspense fallback={null}><FeuilleReglages id={reglages} /></Suspense></Barriere>}
      {ecran && !appareil && !reglages && automatisme && <Barriere key={automatisme}><Suspense fallback={null}><FeuilleAutomatisme id={automatisme} /></Suspense></Barriere>}
      {ecran && !appareil && !reglages && !automatisme && favoris && <Barriere><Suspense fallback={null}><Favoris /></Suspense></Barriere>}
      {ecran && !appareil && !reglages && !automatisme && !favoris && camera && <Barriere key={camera}><Suspense fallback={null}><FeuilleCamera id={camera} /></Suspense></Barriere>}
      <AnnonceExtinction />
      <div id="annonces" className="hors-vue" aria-live="polite" />
    </>
  );
  // Un écran mural n'a ni menu ni barre.
  if (mural) return <><Barriere ecran key={mural}><Suspense fallback={null}><Kiosque nom={mural} /></Suspense></Barriere>{dessus}</>;
  return (
    <Cadre>
      <Barriere ecran key={ecran?.chemin ?? ''}>
        <Suspense fallback={<Attente />}>
          {Page ? <Page /> : <Entete titre="Cet écran n’existe pas." phrase={<Lien vers="/">Revenir au début</Lien>} />}
        </Suspense>
      </Barriere>
      {dessus}
      {cherche && <Barriere><Suspense fallback={null}><Recherche /></Suspense></Barriere>}
    </Cadre>
  );
}
