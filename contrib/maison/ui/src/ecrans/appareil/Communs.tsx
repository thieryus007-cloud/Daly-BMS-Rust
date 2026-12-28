import { useMemo, useState, type ReactNode } from 'react';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { Segments } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { commandes, useActives, useCommande, useHistorique, useMaintenant, usePoints, useSujet } from '../../crochets';
import { Bandes } from '../../dessins/Bandes';
import { moments, total } from '../../dessins/moments';
import { jourCourt } from '../../dates';
import { age, duree, heure, minuit } from '../../format';
import { geste, issue } from '../../gestes';
import { useLecture } from '../../lecture';
import { pageExistante } from '../../routes';
import type { Automatisme, CommandeFaite, Objet } from '../../types';
import { ecrire, nommer } from './valeurs';

/** Message d'échec d'une commande, avec un nouvel essai. */
export function Echec({ objet, cles }: { objet: string; cles: string[] }) {
  return <>{cles.map((c) => <UnEchec key={c} objet={objet} cle={c} />)}</>;
}
function UnEchec({ objet, cle }: { objet: string; cle: string }) {
  const [e] = useCommande(objet, cle);
  if (e.etape !== 'echec') return null;
  return <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{e.message}</span><button className="btn" onClick={() => commandes.reessayer(objet, cle)}>Réessayer</button></div>;
}

export function Partie({ titre, children }: { titre: string; children: ReactNode }) { return <section><h2>{titre}</h2>{children}</section>; }

/** « Aujourd’hui » et « 7 jours » d'un état : bandes, et ce qu'elles totalisent. */
const PERIODES = [['jour', 'Aujourd’hui'], ['semaine', '7 jours']] as const;
export function Passe({ point, dire, lueur }: { point: string; dire: (ms: number, fois: number) => string; lueur?: string }) {
  const [periode, setPeriode] = useState<'jour' | 'semaine'>('jour'), minute = useMaintenant(60000), jours = periode === 'jour' ? 1 : 7, debut = minuit(minute, 1 - jours);
  const { donnees: d, erreur } = useHistorique([point], (minute + 60000 - debut) / 3600000);
  const valeurs = useMemo(() => (d?.series[0]?.valeurs ?? []) as [number, unknown][], [d]);
  const lignes = useMemo(() => Array.from({ length: jours }, (_, i) => { const a = minuit(minute, -i), b = minuit(minute, 1 - i); return { nom: jours > 1 ? (i ? jourCourt(a) : 'Aujourd’hui') : undefined, debut: a, fin: b, moments: moments(valeurs, a, Math.min(b, minute)) }; }), [valeurs, jours, minute]);
  return (
    <section>
      <div className="titre"><h2>Historique</h2><Segments classe="pousse" libelle="Période" valeurs={PERIODES} actif={periode} surChoix={setPeriode} /></div>
      {!d ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={jours * 26 + 22} />) : !d.series.length ? <Vide texte="Pas encore de relevé." /> : (
        <><Bandes lignes={lignes} libelle="Historique" maintenant={minute} lueur={lueur} /><p className="petit att" style={{ margin: '8px 0 0' }}>{dire(total(valeurs, debut, minute), moments(valeurs, debut, minute).length)}</p></>
      )}
    </section>
  );
}
export const enTout = (mot: string) => (ms: number, fois: number) => (fois ? `${mot} ${duree(ms)} en tout.` : `Jamais ${mot[0].toLowerCase()}${mot.slice(1)} sur cette période.`);

/** Automatismes en service qui touchent cet appareil ; certains se mettent en pause d'ici. */
export function Automatismes({ objet, pause }: { objet: string; pause?: string }) {
  const l = useSujet('automatismes')?.filter((a) => a.objets.includes(objet) && (a.etat === 'actif' || a.pausable)) ?? [];
  if (!l.length) return null;
  return <Partie titre="Automatismes liés"><div className="liste">{l.map((a) => <UnAutomatisme key={a.id} a={a} />)}</div>{pause && l.some((a) => a.pausable && a.etat !== 'actif') && <p className="petit att">{pause}</p>}</Partie>;
}
function UnAutomatisme({ a }: { a: Automatisme }) {
  const [c, envoyer] = useCommande(`automatisme:${a.id}`, 'etat'), actives = useActives(), marche = c.etape === 'demande' ? c.voulu === 'actif' : a.etat === 'actif';
  return (
    <div className="rang">
      <Icone nom="workflow" /><span className="col" style={{ gap: 0 }}><span>{a.nom}</span>{c.etape === 'echec' ? <span className="petit defaut" role="alert">{c.message}</span> : !marche && <span className="petit att">En pause</span>}</span>
      {a.pausable && actives !== 'non' ? <Interrupteur marche={marche} libelle={a.nom} desactive={actives === 'coupe'} surChoix={(v) => envoyer(v ? 'actif' : 'inactif')} /> : <span />}
    </div>
  );
}

export function Repli({ titre, children }: { titre: string; children: () => ReactNode }) {
  const [ouvert, setOuvert] = useState(false);
  return <details className="repli" onToggle={(e) => setOuvert(e.currentTarget.open)}><summary>{titre}<Icone nom="chevron-right" /></summary>{ouvert && children()}</details>;
}
export function Plis({ o }: { o: Objet }) {
  return (
    <div className="plis">
      {(o.genre === 'clim' || o.points.some((p) => p.actions.length > 0)) && !o.protege && <Repli titre="Dernières commandes">{() => <Dernieres o={o} />}</Repli>}
      <Repli titre="Détails techniques">{() => <Details o={o} />}</Repli>
    </div>
  );
}
function Dernieres({ o }: { o: Objet }) {
  const { donnees: l, erreur } = useLecture<CommandeFaite[]>(`commandes?objet=${encodeURIComponent(o.id)}&limite=12`, 1), maintenant = useMaintenant(60000);
  if (!l) return erreur ? <Vide texte={erreur} /> : <Silhouette hauteur={90} />;
  if (!l.length) return <Vide texte="Aucune commande depuis ces écrans." />;
  return <div className="liste">{l.map((c) => <div key={c.id} className="rang paire"><span className="col" style={{ gap: 0 }}><span className="fort">{geste(o.genre, c.cle, c.valeur)}</span><span className="petit att">{issue(c)} · {c.par}</span></span><span className="petit att tab">{heure(c.ts, maintenant)}</span></div>)}</div>;
}
const QUALITES = { mesuree: '', estimee: 'calculée', prevue: 'prévue', perimee: 'ancienne', absente: 'jamais reçue' };
function Details({ o }: { o: Objet }) {
  const lire = usePoints(o.id, o.points.map((p) => p.cle)), maintenant = useMaintenant(10000);
  return (
    <>
      <div className="liste">
        {o.points.map((p) => { const v = lire(p.cle); return <div key={p.cle} className="rang paire"><span className="col" style={{ gap: 0 }}><span>{nommer(p)}</span><span className="petit att">{[p.cle, v && QUALITES[v.q], v?.ts ? age(v.ts, maintenant) : ''].filter(Boolean).join(' · ')}</span></span><span className="fort tab">{ecrire(p, v?.v)}</span></div>; })}
        <div className="rang paire"><span>Identifiant</span><span className="petit att">{o.id.startsWith('ble:') ? 'Capteur Bluetooth' : o.id}</span></div>
      </div>
      {o.page && <a className="lien" href={pageExistante(o.page)}>Fiche complète<Icone nom="external-link" /></a>}
    </>
  );
}
