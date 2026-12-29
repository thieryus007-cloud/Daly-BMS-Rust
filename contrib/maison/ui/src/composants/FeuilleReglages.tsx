import { useSujet } from '../crochets';
import { pageExistante, remplacer, useRoute } from '../routes';
import { Feuille } from './Feuille';
import { Icone } from './Icone';
import { Reglages } from './Reglages';

const TITRES: Record<string, string> = { 'chauffe-eau-programme': 'Eau chaude', 'toshiba-reglages-programme': 'Climatiseurs' };

/** Réglages d'un programme, ouverts par l'adresse (`?reglages=`) sur n'importe quel écran. */
export default function FeuilleReglages({ id }: { id: string }) {
  const { chemin, parametres } = useRoute(), a = useSujet('automatismes')?.find((x) => x.id === id);
  const fermer = () => { const q = new URLSearchParams(parametres); q.delete('reglages'); const s = q.toString(); remplacer(chemin + (s ? `?${s}` : '')); };
  return (
    <Feuille icone="workflow" titre={TITRES[id] ?? a?.nom ?? 'Réglages'} sous="Réglages de l’automatisme" surFermeture={fermer}>
      <Reglages id={id} />
      <a className="lien" href={pageExistante(`:8092/programmes?id=${encodeURIComponent(id)}`)}>Ouvrir le programme<Icone nom="external-link" /></a>
    </Feuille>
  );
}
