import { Suspense } from 'react';
import { Barriere } from './composants/Barriere';
import { Cadre } from './composants/Cadre';
import { Entete } from './composants/Entete';
import { Attente } from './composants/Silhouette';
import { ecranDe, Lien, useRoute, useTitre } from './routes';

export function App() {
  const { chemin } = useRoute(), ecran = ecranDe(chemin), Page = ecran?.page;
  useTitre(ecran ? (ecran.chemin === '/' ? '' : ecran.titre) : 'Adresse inconnue');
  return (
    <Cadre>
      <Barriere ecran key={ecran?.chemin ?? ''}>
        <Suspense fallback={<Attente />}>
          {Page ? <Page /> : <Entete titre="Cet écran n’existe pas." phrase={<Lien vers="/">Revenir au début</Lien>} />}
        </Suspense>
      </Barriere>
      <div id="annonces" className="hors-vue" aria-live="polite" />
    </Cadre>
  );
}
