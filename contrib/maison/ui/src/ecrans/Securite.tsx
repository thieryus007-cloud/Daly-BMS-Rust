import { useMemo, useState } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Segments } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Tuile } from '../composants/Tuile';
import { TuileVue, type Presentation } from '../composants/TuileVue';
import { Vide } from '../composants/Vide';
import { useHistorique, useMaintenant, usePoints, useSujet, useValeurs } from '../crochets';
import { jourCourt } from '../dates';
import { Bandes } from '../dessins/Bandes';
import { Etincelle } from '../dessins/Etincelle';
import { moments } from '../dessins/moments';
import { heure, minuit, puissance } from '../format';
import { useRoute } from '../routes';
import type { Acces, Objet, Registre, Synthese } from '../types';
import { Cameras } from './cameras/Cameras';
import { bornesNuit, demarrage, montrerNuit, phraseNuit, phraseSecurite, presences, type Serie } from './securite/calculs';
import { useEtats, useJournal } from './securite/donnees';
import { Lignes } from './securite/Journal';
import { JournalMaison } from './securite/JournalMaison';

/** `/securite` : y a-t-il quelqu'un, est-il passé quelqu'un, tout est-il fermé et alimenté ? (ecrans/07-securite.md) */
export default function Securite() {
  const r = useSujet('registre'), s = useSujet('synthese'), { chemin } = useRoute();
  if (!r || !s) return <><Entete titre="Sécurité" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  return chemin.startsWith('/securite/journal') ? <JournalMaison r={r} /> : <Ecran r={r} s={s} />;
}

const REGARDES = ['fumee', 'fuite', 'presence', 'mouvement', 'acces', 'camera'];
function Ecran({ r, s }: { r: Registre; s: Synthese }) {
  const maintenant = useMaintenant(10000), l = useMemo(() => presences(r), [r]), lire = useValeurs(l.map((p) => `${p.id}/occupied`)), froid = r.objets.filter((o) => o.protege);
  const vivants = l.map((p) => ({ ...p, v: lire(`${p.id}/occupied`) })).filter((p) => p.v?.d && p.v.q !== 'perimee'), ici = vivants.filter((p) => p.v!.v === true).map((p) => p.nom);
  const dernier = vivants.filter((p) => p.v!.v === false && p.v!.ts).sort((a, b) => b.v!.ts! - a.v!.ts!)[0], points = s.a_traiter.filter((e) => { const o = r.objets.find((x) => x.id === e.objet); return o && (o.protege || REGARDES.includes(o.genre)); });
  return (
    <>
      <Entete titre="Sécurité" phrase={phraseSecurite(points, ici, dernier ? { nom: dernier.nom, ts: dernier.v!.ts! } : null, maintenant)} />
      <div className="grille fusion">
        <div className="g-12 pile"><Cameras ordre={1} /></div>
        <div className="g-7 pile"><Passages l={l} /></div>
        <div className="g-5 pile">
          <Detecteurs r={r} />
          <Portes r={r} />
          {montrerNuit(maintenant) && <Nuit l={l} />}
          {froid.length > 0 && <Carte titre="Toujours alimentés" ordre={5}><div className="froids">{froid.map((o) => <Froid key={o.id} o={o} alarme={s.a_traiter.some((e) => e.objet === o.id)} />)}</div></Carte>}
        </div>
        <div className="g-12 pile"><Recents r={r} /></div>
      </div>
    </>
  );
}

type Capteurs = ReturnType<typeof presences>;
const PERIODES = [['jour', 'Aujourd’hui'], ['semaine', '7 jours']] as const, compter = (n: number) => (n ? `${n} passage${n > 1 ? 's' : ''}` : 'aucun');
function Passages({ l }: { l: Capteurs }) {
  const [periode, setPeriode] = useState<'jour' | 'semaine'>('jour');
  return <Carte titre="Passages" ordre={2} plus={<Segments classe="pousse" libelle="Période" valeurs={PERIODES} actif={periode} surChoix={setPeriode} />}>{periode === 'jour' ? <Jour l={l} /> : <Semaine l={l} />}</Carte>;
}
function Jour({ l }: { l: Capteurs }) {
  const minute = useMaintenant(60000), maintenant = useMaintenant(10000), debut = minuit(minute), { lire, pret, erreur } = useEtats(l.map((p) => `${p.id}/occupied`), debut, minute + 60000);
  if (!pret) return erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={300} />;
  return <Bandes libelle="Passages d’aujourd’hui" maintenant={maintenant} lignes={l.map((p, i) => { const m = moments(lire(`${p.id}/occupied`), debut, maintenant); return { nom: p.nom, groupe: p.etage !== l[i - 1]?.etage ? p.etage : undefined, debut, fin: minuit(debut, 1), moments: m, bout: compter(m.length) }; })} />;
}
function Semaine({ l }: { l: Capteurs }) {
  const [choix, setChoix] = useState(() => (l.find((p) => p.nom === 'Escalier 1') ?? l[0])?.id ?? ''), minute = useMaintenant(60000), maintenant = useMaintenant(10000), debut = minuit(minute, -6), { lire, pret, erreur } = useEtats(choix ? [`${choix}/occupied`] : [], debut, minute + 60000), v: Serie = lire(`${choix}/occupied`);
  return (
    <>
      <select className="saisie" aria-label="Capteur" value={choix} onChange={(e) => setChoix(e.target.value)} style={{ marginBottom: 14 }}>{l.map((p) => <option key={p.id} value={p.id}>{p.nom}</option>)}</select>
      {!pret ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={210} />)
        : <Bandes libelle="Passages sur 7 jours" maintenant={maintenant} lignes={Array.from({ length: 7 }, (_, i) => { const a = minuit(minute, -i), b = minuit(minute, 1 - i), m = moments(v, a, Math.min(b, maintenant)); return { nom: i ? jourCourt(a) : 'Aujourd’hui', debut: a, fin: b, moments: m, bout: compter(m.length) }; })} />}
    </>
  );
}

/** Fumée, monoxyde de carbone, fuite d'eau : la carte n'existe que s'il y a un détecteur. */
function Detecteurs({ r }: { r: Registre }) {
  const l = r.objets.filter((o) => (o.genre === 'fumee' || o.genre === 'fuite') && !o.masque);
  if (!l.length) return null;
  return <Carte titre="Fumée et fuites" plate ordre={3}><div className="tuiles deux">{l.map((o) => <Tuile key={o.id} objet={o.id} />)}</div><p className="petit att">Ils sonnent seuls, même si le Pi5 est arrêté. Essayez-les une fois par mois.</p></Carte>;
}

/** Boîtier du garage : ce qu'il dit de lui, jamais la position d'une porte. */
function decrire(nom: string, icone: string, x: Acces['porte'], maintenant: number): Presentation {
  if (x.etat === 'pret') return { classes: '', icone, nom, etat: 'Prêt · position non mesurée' };
  return { classes: 'absent', icone, nom, etat: x.etat === 'injoignable' ? `Boîtier injoignable${x.dernier ? ` depuis ${/^\d\d\//.test(heure(x.dernier, maintenant)) ? 'le ' : ''}${heure(x.dernier, maintenant)}` : ''}` : 'Pas encore de nouvelles', marque: x.etat === 'injoignable' ? 'cloud-off' : undefined };
}
function Portes({ r }: { r: Registre }) {
  const a = useSujet('acces'), maintenant = useMaintenant(60000), portes = r.objets.filter((o) => o.genre === 'mouvement' && !o.masque);
  // Un seul boîtier tient les deux : muet, il ne prend qu'une tuile.
  const boitier = !a ? [] : a.porte.etat === 'pret' || a.gache.etat === 'pret' ? [decrire('Garage', 'warehouse', a.porte, maintenant), decrire('Gâche', 'lock', a.gache, maintenant)] : [decrire('Garage et gâche', 'warehouse', a.porte, maintenant)];
  return (
    <Carte titre="Portes et accès" plate ordre={3} classe="acces">
      <div className="tuiles deux">
        {portes.map((o) => <Tuile key={o.id} objet={o.id} />)}
        {boitier.map((p) => <TuileVue key={p.nom} p={p} />)}
      </div>
      <p className="petit att">Ces capteurs sentent un mouvement ; ils ne disent pas si une porte est ouverte.</p>
    </Carte>
  );
}
function Nuit({ l }: { l: Capteurs }) {
  const minute = useMaintenant(60000), [a, b] = bornesNuit(minute), { lire, pret, erreur } = useEtats(l.map((p) => `${p.id}/occupied`), a, Math.min(b, minute + 60000));
  return <Carte titre="Cette nuit" ordre={4}>{pret ? <p>{phraseNuit(l.map((p) => ({ nom: p.nom, valeurs: lire(`${p.id}/occupied`) })), minute)}</p> : erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={44} />}</Carte>;
}
function Froid({ o, alarme }: { o: Objet; alarme: boolean }) {
  const lire = usePoints(o.id, ['power_w', 'on']), maintenant = useMaintenant(60000), { donnees: d } = useHistorique([`${o.id}/power_w`], 24, 1500), w = lire('power_w'), v = (d?.series[0]?.valeurs ?? []) as [number, number | null][], t = demarrage(v), coupe = lire('on')?.v === false;
  const etat = !w ? '' : !w.d ? `Injoignable depuis ${heure(w.ts, maintenant)}` : coupe ? 'Sans courant' : t ? `Dernier démarrage ${heure(t, maintenant)}` : 'Aucun démarrage depuis 24 h';
  return (
    <div className="froid">
      <TuileVue p={{ classes: alarme || coupe ? 'echec' : w && !w.d ? 'absent' : '', icone: 'refrigerator', nom: o.court, etat, marque: alarme ? 'triangle-alert' : 'lock' }} action={<span className="fort tab">{puissance(w?.d && typeof w.v === 'number' ? w.v : null)}</span>} vers={`/securite?appareil=${o.id}`} />
      {d ? <Etincelle valeurs={v} max={Math.max(60, ...v.map((x) => x[1] ?? 0))} couleur="--m-froid" maintenant={maintenant} de={d.debut} jusqua={d.fin} libelle={`Puissance sur 24 h, ${o.court}`} /> : <Silhouette hauteur={44} />}
    </div>
  );
}
function Recents({ r }: { r: Registre }) {
  const minute = useMaintenant(60000), debut = minuit(minute), { lignes, pret, erreur } = useJournal(r, debut, minuit(minute, 1));
  return <Carte titre="Ce qui s’est passé" ordre={6} lien={{ texte: 'Voir tout', vers: '/securite/journal' }}>{!pret ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={260} />) : lignes.length ? <Lignes liste={lignes.slice(0, 20)} /> : <Vide texte="Rien aujourd’hui." />}</Carte>;
}
