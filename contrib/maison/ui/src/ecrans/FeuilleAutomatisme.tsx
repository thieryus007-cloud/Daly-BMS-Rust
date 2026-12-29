import { Feuille } from '../composants/Feuille';
import { Icone } from '../composants/Icone';
import { Reglages } from '../composants/Reglages';
import { Silhouette } from '../composants/Silhouette';
import { Tuile } from '../composants/Tuile';
import { Vide } from '../composants/Vide';
import { useActives, useMaintenant, useSujet } from '../crochets';
import { heure } from '../format';
import { useLecture } from '../lecture';
import { pageExistante, remplacer, useRoute } from '../routes';
import type { Automatisme, EntreeJournal } from '../types';
import { Partie } from './appareil/Communs';
import { Marche, Puces, usePause } from './automatismes/Pause';
import { etatDit, THEMES } from './automatismes/calculs';

/** Feuille d'un automatisme, ouverte par l'adresse (`?automatisme=`) sur n'importe quel écran (ecrans/09-automatismes.md § 3). */
export default function FeuilleAutomatisme({ id }: { id: string }) {
  const { chemin, parametres } = useRoute(), l = useSujet('automatismes'), a = l?.find((x) => x.id === id);
  const fermer = () => { const q = new URLSearchParams(parametres); q.delete('automatisme'); const s = q.toString(); remplacer(chemin + (s ? `?${s}` : '')); };
  if (!l) return null;
  return a ? <Contenu a={a} fermer={fermer} /> : <Feuille titre="Automatisme" icone="workflow" surFermeture={fermer}><Vide texte="Cet automatisme n’existe plus." /></Feuille>;
}

function Contenu({ a, fermer }: { a: Automatisme; fermer: () => void }) {
  const p = usePause(a), actives = useActives(), theme = THEMES.find((t) => t[0] === a.theme)!;
  return (
    <Feuille icone={theme[2]} titre={a.nom} sous={`${theme[1]} · ${etatDit(a).toLowerCase()}`} surFermeture={fermer}>
      <Puces a={a} pause={false} />
      {a.erreur !== null && <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{a.erreur || 'Cet automatisme est en erreur.'}</span></div>}
      {a.suspendu && <div className="note"><Icone nom="info" /><span>{a.suspendu}</span></div>}
      {a.pausable && actives !== 'non' && (
        <div className="col" style={{ gap: 6 }}>
          <div className="ligne"><span className="fort">En service</span><span className="pousse"><Marche a={a} p={p} /></span></div>
          {p.echec ? <span className="petit defaut" role="alert">{p.echec}</span> : !p.marche && a.pause && <span className="petit att">{a.pause} Cela dure jusqu’à ce qu’il soit remis en service.</span>}
        </div>
      )}
      <Partie titre="Ce qu’il fait"><p style={{ margin: 0 }}>{a.phrase}</p>{a.description && <details className="repli"><summary>Description complète<Icone nom="chevron-right" /></summary><p className="petit att description">{a.description}</p></details>}</Partie>
      {a.objets.length > 0 && <Partie titre="Appareils"><div className="tuiles">{a.objets.map((o) => <Tuile key={o} objet={o} />)}</div></Partie>}
      {a.reglages && <Partie titre="Réglages"><Reglages id={a.id} /></Partie>}
      <Partie titre="Derniers déclenchements"><Declenchements id={a.id} /></Partie>
      <a className="lien" href={pageExistante(a.genre === 'programme' ? `:8092/programmes?id=${encodeURIComponent(a.id)}` : `:8092/#/automatisme/${encodeURIComponent(a.id)}`)}>Ouvrir l’éditeur<Icone nom="external-link" /></a>
    </Feuille>
  );
}

function Declenchements({ id }: { id: string }) {
  const { donnees: l, erreur } = useLecture<EntreeJournal[]>(`automatismes/${encodeURIComponent(id)}/journal`, 1), maintenant = useMaintenant(60000);
  if (!l) return erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={160} />;
  if (!l.length) return <Vide texte="Aucun déclenchement depuis 30 jours." />;
  return (
    <div className="liste">
      {l.map((e) => (
        <div key={`${e.ts}-${e.texte}`} className={e.sans_effet ? 'rang paire muet' : 'rang paire'}>
          <span className="col" style={{ gap: 0 }}><span className={e.sans_effet ? 'petit att' : ''}>{e.texte}</span>{e.actions.map((x, i) => <span key={i} className="petit fort">{x}</span>)}{e.erreur && <span className="petit defaut">{e.erreur}</span>}</span>
          <span className="petit att tab">{heure(e.ts, maintenant)}</span>
        </div>
      ))}
    </div>
  );
}
