import { Jauge } from '../composants/Chiffre';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { direct, useMaintenant, useSujet } from '../crochets';
import { ABSENT, duree, heure, nombre } from '../format';
import { geste, issue } from '../gestes';
import { useLecture } from '../lecture';
import { pageExistante } from '../routes';
import type { CommandeFaite, EtatService, EtatVie, Instant, Systeme as Document } from '../types';
import { direVie, MESURES, niveau } from './systeme/calculs';
import { Appareils } from './systeme/Appareils';
import { Reseau } from './systeme/Reseau';
import { Sauvegardes } from './systeme/Sauvegardes';

const PAGES = [['Moniteur', ':8080/dashboard/monitor'], ['Console', ':8080/dashboard/console'], ['Journaux', ':8080/dashboard/logs'], ['Réglages', ':8080/dashboard/settings'], ['Matter', ':8080/dashboard/matter'], ['Bluetooth', ':8080/dashboard/ble'], ['Grafana', ':3000']] as const;
const RADIOS = [['matter', 'Matter'], ['thread', 'Routeurs Thread'], ['ble', 'Relais Bluetooth']] as const;

/** Rien ne se redémarre d'ici ; seuls les sauvegardes et l'accès au Pi5 se règlent (ecrans/11-systeme.md). */
export default function Systeme() {
  const s = useSujet('systeme');
  if (!s) return <Attente />;
  return (
    <>
      <Entete titre="Système" phrase={s.phrase} />
      <div className="grille systeme">
        <div className="g-6 pile"><Pi5 p={s.pi5} />{s.sauvegardes && <Sauvegardes s={s.sauvegardes} />}<Carte titre="Réseaux radio" ordre={4}>{s.radio.length ? RADIOS.map(([genre, nom]) => { const l = s.radio.filter((r) => r.genre === genre); return l.length > 0 && <div key={genre} className="groupe-radio"><div className="petit att fort">{nom}</div><div className="liste">{l.map((r) => <Vie key={r.nom} {...r} nom={[r.nom, r.lieu].filter(Boolean).join(' · ')} />)}</div></div>; }) : <Vide icone="cloud-off" texte="Les réseaux radio n’ont pas encore répondu." />}</Carte></div>
        <div className="g-6 pile"><Carte titre="Les services" ordre={3}><div className="liste">{s.services.map((x) => <Vie key={x.nom} {...x} detail="" />)}</div></Carte>{s.reseau && <Reseau r={s.reseau} />}{s.appareils.length > 0 && <Appareils liste={s.appareils} />}<CesEcrans /></div>
      </div>
    </>
  );
}

function Pi5({ p }: { p: Document['pi5'] }) {
  if (p.q === 'absente') return <Carte titre="Le Pi5" ordre={1}><Vide icone="cloud-off" texte="Le Pi5 n’a pas encore donné ses mesures." /></Carte>;
  return (
    <Carte titre="Le Pi5" ordre={1}>
      <div className={p.q === 'perimee' ? 'mesures-pi5 perime' : 'mesures-pi5'}>
        {MESURES.map(({ cle, nom, unite }) => {
          const v = p[cle], n = niveau(cle, v);
          return <div key={cle} className={n}><div className="ligne"><span>{nom}</span><span className="pousse fort tab">{v === null ? ABSENT : `${nombre(v)} ${unite}`}</span></div>{v !== null && <Jauge libelle={`${nom}, en ${unite === '%' ? 'pour cent' : 'degrés'}`} valeur={v} classe="large" />}{n && <span className="petit fort">{n === 'fort' ? (cle === 'cpu_c' ? 'Trop chaud' : 'Presque plein') : cle === 'cpu_c' ? 'Chaud' : 'Se remplit'}</span>}</div>;
        })}
      </div>
      <p className="petit att" style={{ margin: '16px 0 0' }}>{p.q === 'perimee' ? 'Dernières mesures connues.' : `${p.depuis_s === null ? '' : `En marche depuis ${duree(p.depuis_s * 1000)}. `}${p.charge.length ? `Charge : ${p.charge.map((x) => nombre(x, 2)).join(' · ')}.` : ''}`}</p>
    </Carte>
  );
}

function Vie({ nom, etat, vu_ts, detail }: { nom: string; etat: EtatVie; vu_ts: Instant; detail: string }) {
  const maintenant = useMaintenant(1000);
  return <div className={`rang paire vie ${etat}`}><span className="ligne" style={{ gap: 10 }}><i className="point" /><span className="fort">{nom}</span></span><span className="petit tab droite">{direVie(etat, vu_ts, detail, maintenant)}</span></div>;
}

function CesEcrans() {
  const { donnees: e, erreur } = useLecture<EtatService>('etat', 1), { donnees: l } = useLecture<CommandeFaite[]>('commandes?limite=20', 1), r = useSujet('registre'), noms = useSujet('automatismes'), maintenant = useMaintenant(60000);
  const objet = (id: string) => r?.objets.find((o) => o.id === id), nom = (id: string) => objet(id)?.court ?? noms?.find((a) => `automatisme:${a.id}` === id)?.nom ?? (id.startsWith('alarme:') ? 'Alarme' : id.startsWith('silence:') ? 'Alarme en sommeil' : 'Appareil');
  return (
    <Carte titre="Ces écrans" ordre={5}>
      <div className="liste">
        <div className="rang paire"><span>Version</span><span className="tab att">{e?.commit ?? direct.version ?? ABSENT}</span></div>
        <div className="rang paire"><span>Écrans ouverts</span><span className="tab att">{e?.pages ?? (erreur ? ABSENT : '')}</span></div>
        <div className="rang paire"><span>Commandes vers les appareils</span><span className="att">{e ? (e.commandes ? 'Activées' : 'Désactivées') : ''}</span></div>
      </div>
      <h3>Dernières commandes</h3>
      {!l ? <Silhouette hauteur={160} /> : !l.length ? <Vide texte="Aucune commande depuis ces écrans." /> : <div className="liste">{l.map((c) => <div key={c.id} className="rang paire"><span className="col" style={{ gap: 0 }}><span><span className="fort">{nom(c.objet)}</span> : {geste(objet(c.objet)?.genre ?? 'prise', c.cle, c.valeur).toLowerCase()}</span><span className={c.etat === 'refusee' || c.etat === 'sans_confirmation' ? 'petit defaut' : 'petit att'}>{issue(c)} · {c.par}</span></span><span className="petit att tab">{heure(c.ts, maintenant)}</span></div>)}</div>}
      <h3>Diagnostic</h3>
      <div className="liens-diag">{PAGES.map(([texte, a]) => <a key={a} className="lien" href={pageExistante(a)}>{texte}<Icone nom="external-link" /></a>)}</div>
    </Carte>
  );
}
