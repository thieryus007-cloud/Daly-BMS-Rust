import { useState } from 'react';
import { useMaintenant } from '../crochets';
import type { Conseil } from '../types';
import { Carte } from './Carte';
import { Icone } from './Icone';
import { Puce } from './TuileVue';

const cle = (c: Conseil) => `maison.conseil.${c.genre}`;
const ferme = (c: Conseil): number => { try { return Number(localStorage.getItem(cle(c))) || 0; } catch { return 0; } };

/** Un conseil fermé ne revient pas avant la fin de sa fenêtre. */
export function ConseilCarte({ c, ordre }: { c: Conseil; ordre?: number }) {
  const [jusqua, setJusqua] = useState(() => ferme(c)), [ouvert, setOuvert] = useState(false), maintenant = useMaintenant(60000);
  if (jusqua > maintenant) return null;
  const fermer = () => { setJusqua(c.fin_ts); try { localStorage.setItem(cle(c), String(c.fin_ts)); } catch { /* navigation privée */ } };
  return (
    <Carte ordre={ordre}>
      <div className="conseil">
        <div className="ligne"><Icone nom={c.genre === 'aerer' ? 'wind' : 'washing-machine'} /><h2>{c.titre}</h2><button className="fermer pousse" aria-label="Fermer ce conseil" onClick={fermer}><Icone nom="x" /></button></div>
        <div className="petit att">{c.detail}</div>
        {ouvert && <ul className="petit att">{c.pourquoi.map((p) => <li key={p}>{p}</li>)}</ul>}
        <div className="ligne"><Puce texte="Prévision" qualite="prevue" /><button className="lien pousse" aria-expanded={ouvert} onClick={() => setOuvert(!ouvert)}>{ouvert ? 'Moins de détails' : 'Pourquoi ?'}</button></div>
      </div>
    </Carte>
  );
}
