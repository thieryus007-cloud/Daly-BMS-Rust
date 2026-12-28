import { useState } from 'react';
import { useMaintenant } from '../crochets';
import type { Conseil } from '../types';
import { Carte } from './Carte';
import { Icone } from './Icone';
import { Puce } from './TuileVue';

const cle = (c: Conseil) => `maison.conseil.${c.genre}`;
const ferme = (c: Conseil): number => { try { return Number(localStorage.getItem(cle(c))) || 0; } catch { return 0; } };

/** Le premier conseil de la liste qui n'est pas fermé ; fermé, il ne revient pas avant la fin de sa fenêtre. */
export function Conseils({ liste, ordre, classe }: { liste: Conseil[]; ordre?: number; classe?: string }) {
  const [, refaire] = useState(0), maintenant = useMaintenant(60000), c = liste.find((x) => ferme(x) <= maintenant);
  return c ? <ConseilCarte key={c.genre} c={c} ordre={ordre} classe={classe} fermer={() => { try { localStorage.setItem(cle(c), String(c.fin_ts)); } catch { /* navigation privée */ } refaire((n) => n + 1); }} /> : null;
}
function ConseilCarte({ c, ordre, classe, fermer }: { c: Conseil; ordre?: number; classe?: string; fermer: () => void }) {
  const [ouvert, setOuvert] = useState(false);
  return (
    <Carte ordre={ordre} classe={classe}>
      <div className="conseil">
        <div className="ligne"><Icone nom={c.genre === 'aerer' ? 'wind' : 'washing-machine'} /><h2>{c.titre}</h2><button className="fermer pousse" aria-label="Fermer ce conseil" onClick={fermer}><Icone nom="x" /></button></div>
        <div className="petit att">{c.detail}</div>
        {ouvert && <ul className="petit att">{c.pourquoi.map((p) => <li key={p}>{p}</li>)}</ul>}
        <div className="ligne">{c.genre === 'aerer' ? <Puce texte="Calcul" qualite="estimee" /> : <Puce texte="Prévision" qualite="prevue" />}<button className="lien pousse" aria-expanded={ouvert} onClick={() => setOuvert(!ouvert)}>{ouvert ? 'Moins de détails' : 'Pourquoi ?'}</button></div>
      </div>
    </Carte>
  );
}
