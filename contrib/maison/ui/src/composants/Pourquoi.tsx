import { useState } from 'react';
import { useMaintenant } from '../crochets';
import { heure } from '../format';
import { useLecture } from '../lecture';
import { pageExistante } from '../routes';
import type { Objet, Pourquoi as Reponse } from '../types';
import { Icone } from './Icone';
import { Silhouette } from './Silhouette';
import { Vide } from './Vide';

const JOURS = 30, deux = (n: number) => String(n).padStart(2, '0');
const champ = (ts: number) => { const d = new Date(ts); return `${d.getFullYear()}-${deux(d.getMonth() + 1)}-${deux(d.getDate())}T${deux(d.getHours())}:${deux(d.getMinutes())}`; };

/** La chaîne qui a mené un appareil à son état, maintenant ou à un moment choisi (ecrans/06-appareils.md § 5).
 *  `relire` : la réponse se relit quand il change. */
export function Pourquoi({ o, relire = 0 }: { o: Pick<Objet, 'id' | 'page'>; relire?: number }) {
  const [instant, setInstant] = useState<number | null>(null), [choix, setChoix] = useState(false), maintenant = useMaintenant(60000);
  const { donnees: d, erreur } = useLecture<Reponse>(`pourquoi?objet=${encodeURIComponent(o.id)}${instant ? `&instant=${instant}` : ''}`, 5, relire);
  return (
    <section className="pourquoi">
      <div className="titre"><h2>{d?.question ?? 'Pourquoi ?'}</h2></div>
      {!d ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={110} />) : (
        <>
          {d.etapes.length > 0 && <ol>{d.etapes.map((e, i) => <li key={i}><Icone nom={e.icone} /><span>{e.texte}</span>{e.ts !== null && <span className="petit att tab">{heure(e.ts, maintenant)}</span>}</li>)}</ol>}
          {d.note && <p className="petit att">{d.note}</p>}
        </>
      )}
      <div className="ligne pied">
        {choix ? <input type="datetime-local" className="saisie" aria-label="Moment à expliquer" min={champ(maintenant - JOURS * 86400000)} max={champ(maintenant)} defaultValue={champ(instant ?? maintenant)} onChange={(e) => { const t = new Date(e.target.value).getTime(); if (t <= maintenant + 60000 && t > maintenant - JOURS * 86400000) setInstant(t); }} />
          : <button type="button" className="lien" onClick={() => setChoix(true)}>À un autre moment</button>}
        {choix && <button type="button" className="lien" onClick={() => { setChoix(false); setInstant(null); }}>Maintenant</button>}
        {o.page && <a className="lien pousse" href={pageExistante(o.page)}>Voir la trace complète<Icone nom="external-link" /></a>}
      </div>
    </section>
  );
}
