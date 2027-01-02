import { useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { useActives, useCommande, useMaintenant } from '../crochets';
import { duree, heure } from '../format';
import { useListe } from '../preferences';
import { Lien, livre, pageExistante } from '../routes';
import type { ATraiter as Element } from '../types';
import { Carte } from './Carte';
import { Icone } from './Icone';
import { useVersFeuille } from './Tuile';

export const GRAVITE: Record<Element['gravite'], [icone: string, couleur: string, nom: string]> = {
  critique: ['octagon-alert', 'var(--s-alarme-critique)', 'Critique'], haute: ['triangle-alert', 'var(--s-alarme-haute)', 'Haute'],
  moyenne: ['circle-alert', 'var(--s-alarme-moyenne)', 'Moyenne'], basse: ['info', 'var(--s-alarme-basse)', 'Basse'],
};
const PROPRE: Partial<Record<Element['genre'], string>> = { injoignable: 'cloud-off', source: 'cloud-off', pile: 'battery-low', pause: 'hand', reseau: 'shield', derive: 'activity' };
const SOMMEILS = [[3600, '1 h'], [28800, '8 h'], [86400, '24 h']] as const;
/** Durées d'une mise en sommeil avec motif, et d'une maintenance. */
export const DUREES = [[1800, '30 min'], [3600, '1 h'], [14400, '4 h'], [28800, '8 h'], [86400, '24 h'], [259200, '3 jours'], [604800, '7 jours']] as const;
const MONTRES = 3;

/** Depuis quand, à droite d'une ligne. */
export function Depuis({ ts }: { ts: number | null }) {
  const maintenant = useMaintenant(10000);
  if (!ts) return <span />;
  const ms = maintenant - ts;
  return <span className="petit att tab" title={`depuis ${heure(ts, maintenant)}`}>depuis {ms < 86400000 ? duree(Math.max(0, ms)) : heure(ts, maintenant)}</span>;
}

/** Rien ne bouge sous le doigt : la liste affichée attend la fin du geste pour changer. */
export function useFigee<T>(l: T): [T, { onPointerDown: () => void; onPointerUp: () => void; onPointerCancel: () => void; onPointerLeave: () => void }] {
  const [geste, setGeste] = useState(false), vue = useRef(l), fin = () => { setTimeout(() => setGeste(false), 250); };
  if (!geste) vue.current = l;
  return [vue.current, { onPointerDown: () => setGeste(true), onPointerUp: fin, onPointerCancel: fin, onPointerLeave: fin }];
}

/** « Plus tard » : la durée se choisit sur la ligne ; `complet` ajoute les autres durées et le motif (écran Alarmes). */
export function PlusTard({ id, alarme, complet }: { id: string; alarme: { regle: string; instance: string }; complet?: boolean }) {
  const [ouvert, setOuvert] = useState<'non' | 'court' | 'long'>('non'), [c, envoyer] = useCommande(id, 'sommeil'), fige = useActives() !== 'oui' || c.etape === 'demande';
  const partir = (duree_s: number, motif?: string) => { envoyer({ ...alarme, duree_s, ...(motif && { motif }) }); setOuvert('non'); };
  if (ouvert === 'non' && c.etape !== 'demande') return <button type="button" className="btn" disabled={fige} onClick={() => setOuvert('court')}>Plus tard</button>;
  if (ouvert === 'long') {
    return (
      <form className="sommeil-l" aria-label="Mettre en sommeil" onSubmit={(e) => { e.preventDefault(); const d = new FormData(e.currentTarget); partir(Number(d.get('duree')), String(d.get('motif')).trim()); }}>
        <Durees defaut={3600} /><input className="saisie" name="motif" aria-label="Motif" maxLength={200} autoComplete="off" autoFocus placeholder="Motif, par exemple « capteur en panne »" />
        <div className="actions"><button type="submit" className="btn plein" disabled={fige}>Mettre en sommeil</button><button type="button" className="btn" onClick={() => setOuvert('non')}>Annuler</button></div>
      </form>
    );
  }
  return (
    <span className="choix-libre" role="group" aria-label="Ne plus en parler pendant">
      {SOMMEILS.map(([s, t]) => <button key={s} type="button" className="btn" disabled={fige} onClick={() => partir(s)}>{t}</button>)}
      {complet && <button type="button" className="btn" disabled={fige} onClick={() => setOuvert('long')}>Autre…</button>}
      <button type="button" className="btn nu" aria-label="Annuler" disabled={fige} onClick={() => setOuvert('non')}><Icone nom="x" /></button>
    </span>
  );
}
export const Durees = ({ defaut, id }: { defaut: number; id?: string }) => <select id={id} className="saisie" name="duree" aria-label={id ? undefined : 'Durée'} defaultValue={defaut}>{DUREES.map(([s, t]) => <option key={s} value={s}>{t}</option>)}</select>;
export function Rate({ objet, cle }: { objet: string; cle: string }) {
  const [c] = useCommande(objet, cle);
  return c.etape === 'echec' ? <div className="petit defaut" role="alert">{c.message}</div> : null;
}

export function Vu({ id, critique, alarme }: { id: string; critique?: boolean; alarme: { regle: string; instance: string } }) {
  const [c, envoyer] = useCommande(id, 'acquitter');
  return <button type="button" className={critique ? 'btn plein' : 'btn'} disabled={useActives() !== 'oui' || c.etape === 'demande'} onClick={() => envoyer(alarme)}>J’ai vu</button>;
}
/** Une unité suspendue sans fin revient à ses créneaux. */
function Reprendre({ objet }: { objet: string }) {
  const [c, envoyer] = useCommande(objet, 'suspension');
  return <button type="button" className="btn" disabled={useActives() !== 'oui' || c.etape === 'demande'} onClick={() => envoyer('none')}>Reprendre l’automatique</button>;
}
function Habituel({ objet }: { objet: string }) {
  const { liste, changer } = useListe('intermittents'), [message, setMessage] = useState<string | null>(null);
  return <><button type="button" className="btn" disabled={!liste} onClick={() => void changer((l) => (l.includes(objet) ? l : [...l, objet])).then(setMessage)}>C’est habituel</button>{message && <span className="petit defaut" role="alert">{message}</span>}</>;
}

/** Un élément et ce qu'on peut en faire. `plus` : détail replié sous le titre (écran Alarmes). */
export function Traiter({ e, plus }: { e: Element; plus?: ReactNode }) {
  const [icone, couleur, nom] = GRAVITE[e.gravite], actives = useActives() !== 'non', feuille = useVersFeuille(), [ouvert, setOuvert] = useState(false);
  const ici = plus !== undefined, voir = e.objet ? feuille(e.objet) : ici && e.lien === '/alarmes' ? null : e.lien;
  return (
    <div className="item" style={{ '--c': couleur } as CSSProperties}>
      <Icone nom={PROPRE[e.genre] ?? icone} />
      <div>
        {plus ? <button type="button" className="fort titre-pli" aria-expanded={ouvert} onClick={() => setOuvert(!ouvert)}><span className="hors-vue">{nom} : </span>{e.titre}<Icone nom="chevron-right" /></button> : <div className="fort"><span className="hors-vue">{nom} : </span>{e.titre}</div>}
        {e.detail && <div className="petit att">{e.detail}</div>}
        {ouvert && plus}
      </div>
      <Depuis ts={e.depuis} />
      <div className="suite-item">
        <div className="actions">
          {actives && e.alarme && e.actions.includes('acquitter') && <Vu id={e.id} critique={e.gravite === 'critique'} alarme={e.alarme} />}
          {actives && e.alarme && e.actions.includes('sommeil') && <PlusTard id={e.id} alarme={e.alarme} complet={ici} />}
          {actives && e.objet && e.actions.includes('reprendre') && <Reprendre objet={e.objet} />}
          {e.objet && e.actions.includes('normal') && <Habituel objet={e.objet} />}
          {voir && !(e.alarme && !ici) && (livre(voir) ? <Lien className="btn" vers={voir}>Voir</Lien> : <a className="btn" href={pageExistante(voir)}>Voir</a>)}
        </div>
        {e.alarme && <><Rate objet={e.id} cle="acquitter" /><Rate objet={e.id} cle="sommeil" /></>}
        {e.objet && e.actions.includes('reprendre') && <Rate objet={e.objet} cle="suspension" />}
      </div>
    </div>
  );
}

/** N'existe que s'il y a quelque chose à faire. */
export function ATraiter({ liste, ordre }: { liste: Element[]; ordre?: number }) {
  const [vus, gestes] = useFigee(liste), reste = vus.length - MONTRES;
  if (!vus.length) return null;
  return (
    <Carte titre="À traiter" classe="traiter" ton={GRAVITE[vus[0].gravite][1]} ordre={ordre} lien={{ texte: 'Alarmes', vers: '/alarmes' }}>
      <div {...gestes}>{vus.slice(0, MONTRES).map((e) => <Traiter key={e.id} e={e} />)}</div>
      {reste > 0 && <Lien className="lien suite" vers="/alarmes">{reste === 1 ? 'Et un autre' : `Et ${reste} autres`}<Icone nom="chevron-right" /></Lien>}
    </Carte>
  );
}
