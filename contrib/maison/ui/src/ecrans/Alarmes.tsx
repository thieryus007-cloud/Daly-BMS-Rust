import type { CSSProperties, ReactNode } from 'react';
import { Depuis, GRAVITE, PlusTard, Rate, Traiter, useFigee } from '../composants/ATraiter';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Paires } from '../composants/Listes';
import { Attente, Silhouette } from '../composants/Silhouette';
import { useVersFeuille } from '../composants/Tuile';
import { useActives, useCommande, useMaintenant, useSujet } from '../crochets';
import { duree, heure, minuit } from '../format';
import { useLecture } from '../lecture';
import { Lien, pageExistante } from '../routes';
import type { Alarme, Evenement } from '../types';
import { idAlarme, phraseAlarmes, ranger, terminees } from './alarmes/calculs';

/** `/alarmes` : ce qui ne va pas, depuis quand, et quoi faire (docs/dashboards/ecrans/10-alarmes.md). */
export default function Alarmes() {
  const alarmes = useSujet('alarmes'), traiter = useSujet('synthese')?.a_traiter, maintenant = useMaintenant(60000), [vus, gestes] = useFigee(traiter ?? []);
  const passe = useLecture<Evenement[]>(`evenements?types=alarme_declenchee,alarme_resolue&debut=${minuit(maintenant, -7)}&limite=1000`, 5, (alarmes?.liste.length ?? 0) * 1000 + (alarmes?.resume.a_traiter ?? 0));
  if (!alarmes || !traiter) return <><Entete titre="Alarmes" phrase={<Attente />} /><Silhouette hauteur={300} /></>;
  const { vues, sommeil, masquees } = ranger(alarmes.liste), finies = terminees(passe.donnees ?? [], alarmes.liste), nom = (regle: string) => alarmes.liste.find((a) => a.regle === regle)?.description ?? regle;
  const detail = (id: string) => { const a = alarmes.liste.find((x) => idAlarme(x) === id); return a && <Detail a={a} />; };
  return (
    <>
      <Entete titre="Alarmes" phrase={phraseAlarmes(traiter, alarmes.liste, passe.donnees ? finies : null, maintenant)} />
      <div className="grille">
        {(vus.length > 0 || vues.length > 0 || sommeil.length > 0 || masquees.length > 0) && (
          <div className="g-7 pile">
            {vus.length > 0 && <Carte titre="À traiter" classe="traiter" ton={GRAVITE[vus[0].gravite][1]}><div {...gestes}>{vus.map((e) => <Traiter key={e.id} e={e} plus={detail(e.id) ?? null} />)}</div></Carte>}
            <Section titre="Actives, déjà vues" liste={vues}>{(a) => <PlusTard id={idAlarme(a)} alarme={{ regle: a.regle, instance: a.instance }} />}</Section>
            <Section titre="En sommeil" liste={sommeil} sous={(a) => `jusqu’à ${heure(a.sommeil!.jusqu_ms, maintenant)}${a.sommeil!.motif ? ` · ${a.sommeil!.motif}` : ''}`}>{(a) => <Reveiller a={a} />}</Section>
            <Section titre="Couvertes par une autre" liste={masquees} sous={(a) => `couverte par « ${nom(a.masquee_par!)} »`} />
          </div>
        )}
        <div className="g-5 pile">
          {(finies.length > 0 || passe.erreur || !passe.donnees) && (
            <Carte titre="Terminées depuis 7 jours">
              {!passe.donnees ? (passe.erreur ? <p className="petit att">{passe.erreur}</p> : <Silhouette hauteur={90} />) : (
                <div className="liste">{finies.slice(0, 20).map((e) => <div key={e.id} className="rang paire"><span>{e.nom}</span><span className="petit att tab">{[e.fois > 1 ? `${e.fois} fois` : e.duree_ms === null ? '' : duree(e.duree_ms), heure(e.ts, maintenant)].filter(Boolean).join(' · ')}</span></div>)}</div>
              )}
            </Carte>
          )}
          <a className="lien" href={pageExistante(':8080/dashboard/alerts#indicateurs')}>Règles et indicateurs<Icone nom="external-link" /></a>
        </div>
      </div>
    </>
  );
}

function Detail({ a }: { a: Alarme }) {
  const vers = useVersFeuille();
  return <div className="deplie"><Paires liste={[['Règle', a.regle], a.sujet ? ['Concerne', a.objet ? <Lien className="lien" vers={vers(a.objet)}>{a.sujet}</Lien> : a.sujet] : null, ['Origine', a.origine]]} /></div>;
}
function Reveiller({ a }: { a: Alarme }) {
  const [c, envoyer] = useCommande(idAlarme(a), 'reveiller');
  return <button type="button" className="btn" disabled={useActives() !== 'oui' || c.etape === 'demande'} onClick={() => envoyer({ silence: a.sommeil!.silence })}>Réveiller</button>;
}
function Section({ titre, liste, sous, children }: { titre: string; liste: Alarme[]; sous?: (a: Alarme) => string; children?: (a: Alarme) => ReactNode }) {
  const actives = useActives() !== 'non';
  if (!liste.length) return null;
  return (
    <Carte titre={titre} classe="traiter calme">
      {liste.map((a) => {
        const [icone, couleur, nom] = GRAVITE[a.gravite], id = idAlarme(a);
        return (
          <div key={id} className="item" style={{ '--c': couleur } as CSSProperties}>
            <Icone nom={a.sommeil ? 'bell-off' : icone} />
            <div>
              <div className="fort"><span className="hors-vue">{nom} : </span>{a.description}</div>
              <div className="petit att">{[a.sujet, a.mesure].filter(Boolean).join(' · ')}</div>
              {sous && <div className="petit att">{sous(a)}</div>}
              {actives && children && <div className="actions">{children(a)}</div>}
              <Rate objet={id} cle="sommeil" /><Rate objet={id} cle="reveiller" />
            </div>
            <Depuis ts={a.depuis} />
          </div>
        );
      })}
    </Carte>
  );
}
