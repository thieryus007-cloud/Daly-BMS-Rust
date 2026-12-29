import { Fragment, type CSSProperties } from 'react';
import { hhmm } from '../format';
import type { Moment } from './moments';

export interface Bande { nom?: string; debut: number; fin: number; moments: Moment[]; groupe?: string; bout?: string }

/** Titre de groupe avant sa première ligne, total en bout de ligne (« 12 passages »). Une ligne par appareil ou par jour, un rectangle par moment « vrai » ; 24 h de large. `lueur` : bandes d'une lampe. */
export function Bandes({ lignes, libelle, maintenant, lueur }: { lignes: Bande[]; libelle: string; maintenant: number; lueur?: string }) {
  return (
    <div className="bandes" role="group" aria-label={libelle}>
      {lignes.map((b, i) => {
        const place = (t: number) => (100 * (t - b.debut)) / (b.fin - b.debut), dit = b.moments.map(([x, y]) => `${hhmm(x)} à ${y >= maintenant ? 'maintenant' : hhmm(y)}`);
        return (
          <Fragment key={i}>
          {b.groupe && <div className="petit att groupe-b">{b.groupe}</div>}
          <div className={b.nom ? (b.bout === undefined ? 'bande' : 'bande bout') : 'bande seule'}>
            {b.nom && <span className="petit coupe-txt" title={b.nom}>{b.nom}</span>}
            <div className="bandeau-jour" role="img" aria-label={`${b.nom ?? libelle} : ${dit.join(', ') || 'jamais'}`}>
              {b.moments.map(([x, y], k) => <i key={x} className={y >= maintenant ? 'en-cours' : undefined} title={`${b.nom ? `${b.nom}, ` : ''}${dit[k]}`} style={{ left: `${place(x)}%`, width: `${place(y) - place(x)}%`, ...(lueur && { background: `rgb(${lueur})` }) } as CSSProperties} />)}
              {maintenant < b.fin && <b style={{ left: `${place(maintenant)}%` }} />}
            </div>
            {b.bout !== undefined && <span className="petit att tab nb-b">{b.bout.split(' ').map((m, k) => <span key={k}>{k ? ` ${m}` : m}</span>)}</span>}
          </div>
          </Fragment>
        );
      })}
      <div className={lignes[0]?.nom ? `bande echelle${lignes[0].bout === undefined ? '' : ' bout'}` : 'bande seule echelle'}>{lignes[0]?.nom && <span />}<div className="ligne mini att"><span>0 h</span><span className="pousse">6 h</span><span className="pousse">12 h</span><span className="pousse">18 h</span><span className="pousse">24 h</span></div></div>
    </div>
  );
}
