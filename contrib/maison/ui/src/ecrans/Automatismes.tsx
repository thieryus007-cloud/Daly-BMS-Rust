import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Segments, useChoix } from '../composants/Segments';
import { Attente } from '../composants/Silhouette';
import { useVersFeuille } from '../composants/Tuile';
import { Vide } from '../composants/Vide';
import { useMaintenant, useSujet } from '../crochets';
import { heure } from '../format';
import { Lien, pageExistante } from '../routes';
import type { Automatisme } from '../types';
import { Marche, Puces, usePause } from './automatismes/Pause';
import { enPause, groupes, phraseAutomatismes, VUES } from './automatismes/calculs';

/** Ce que la maison fait seule ; les pauses permises d'ici, le reste dans la page Automatismes (ecrans/09-automatismes.md). */
export default function Automatismes() {
  const l = useSujet('automatismes'), resume = useSujet('synthese')?.resumes.automatismes, [vue, setVue] = useChoix('maison.automatismes', VUES);
  if (!l) return <Attente />;
  const g = groupes(l, vue);
  return (
    <>
      <Entete titre="Automatismes" phrase={resume && phraseAutomatismes(resume, l)} droite={<a className="btn pousse ouvrir" href={pageExistante(':8092/#/automatismes')} aria-label="Ouvrir l’éditeur"><span>Ouvrir l’éditeur</span><Icone nom="external-link" /></a>} />
      <div className="filtres"><Segments libelle="Automatismes montrés" valeurs={VUES} actif={vue} surChoix={setVue} /></div>
      {!g.length && <Vide icone="workflow" texte={vue === 'arret' ? 'Aucune version en réserve.' : 'Aucun automatisme.'} />}
      <div className="colonnes">{g.map((x) => <Carte key={x.theme} titre={<><Icone nom={x.icone} />{x.nom}</>} classe="theme-a"><div className="liste autos nus">{x.liste.map((a) => <UnRang key={a.id} a={a} />)}</div></Carte>)}</div>
    </>
  );
}
function UnRang({ a }: { a: Automatisme }) {
  const vers = useVersFeuille(), maintenant = useMaintenant(60000), p = usePause(a);
  return (
    <div className="rang">
      <span className="col" style={{ gap: 2, minWidth: 0 }}>
        <Lien className="fort etire" vers={vers(a.id, 'automatisme')}>{a.nom}</Lien>
        <span className="petit att">{!p.marche && a.pause ? a.pause : a.phrase}</span>
        {a.erreur !== null && <span className="petit defaut">{a.erreur || 'En erreur'}</span>}
        {p.echec && <span className="petit defaut" role="alert">{p.echec}</span>}
        <Puces a={a} pause={a.pausable ? !p.marche : enPause(a)} />
      </span>
      <span className="col droite-a"><Marche a={a} p={p} />{a.dernier !== null && <span className="mini att tab">Dernier : {heure(a.dernier, maintenant)}</span>}</span>
    </div>
  );
}
