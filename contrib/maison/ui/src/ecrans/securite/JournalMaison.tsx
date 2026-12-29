import { Carte } from '../../composants/Carte';
import { Entete } from '../../composants/Entete';
import { Icone } from '../../composants/Icone';
import { Segments, useChoix } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useMaintenant } from '../../crochets';
import { cleJour, jourDe, jourLong } from '../../dates';
import { minuit } from '../../format';
import { Lien, remplacer, useRoute } from '../../routes';
import type { Registre } from '../../types';
import { useJournal } from './donnees';
import { Lignes } from './Journal';

const FILTRES = [['tout', 'Tout'], ['passages', 'Passages'], ['portes', 'Portes'], ['alarmes', 'Alarmes'], ['changements', 'Changements']] as const, JOURS = 30;

/** `/securite/journal` : une journée à la fois, sur 30 jours. */
export function JournalMaison({ r }: { r: Registre }) {
  const { parametres } = useRoute(), maintenant = useMaintenant(60000), auj = minuit(maintenant), plancher = minuit(maintenant, 1 - JOURS), debut = Math.max(plancher, Math.min(jourDe(parametres.get('jour')) ?? auj, auj)), [filtre, setFiltre] = useChoix('maison.journal', FILTRES);
  const { lignes, pret, erreur } = useJournal(r, debut, minuit(debut, 1), filtre), aller = (ts: number) => remplacer(ts >= auj ? '/securite/journal' : `/securite/journal?jour=${cleJour(ts)}`);
  return (
    <>
      <Entete surtitre={<Lien className="lien" vers="/securite"><Icone nom="chevron-left" />Sécurité</Lien>} titre="Journal de la maison" phrase={debut === auj ? 'Aujourd’hui' : jourLong(debut)}
        droite={<div className="ligne"><button type="button" className="btn rond" aria-label="Jour précédent" disabled={debut <= plancher} onClick={() => aller(minuit(debut, -1))}><Icone nom="chevron-left" /></button><button type="button" className="btn rond" aria-label="Jour suivant" disabled={debut >= auj} onClick={() => aller(minuit(debut, 1))}><Icone nom="chevron-right" /></button></div>} />
      <div className="filtres defile"><Segments libelle="Ce que montre le journal" valeurs={FILTRES} actif={filtre} surChoix={setFiltre} /></div>
      <Carte>
        {!pret ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={320} />) : lignes.length ? <Lignes liste={lignes} /> : <Vide texte="Rien ce jour-là." />}
        {pret && maintenant - debut >= 14 * 86400000 && <p className="petit att">Les passages sont gardés 14 jours.</p>}
      </Carte>
    </>
  );
}
