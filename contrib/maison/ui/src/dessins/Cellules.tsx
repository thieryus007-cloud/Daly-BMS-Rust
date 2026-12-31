import type { CSSProperties } from 'react';
import { echelleCellules } from '../ecrans/energie/calculs';
import { ecart, nombre, tensionCellule } from '../format';
import type { Pack } from '../types';

/** 16 barres, dans l'ordre des cellules ; échelle resserrée, sinon 13 mV ne se verraient pas. */
export function Cellules({ p }: { p: Pack }) {
  const e = echelleCellules(p.cellules_v);
  if (!e) return <div className="petit att">Cellules : pas encore de relevé.</div>;
  const part = (v: number) => `${((100 * (v - e[0])) / (e[1] - e[0])).toFixed(1)}%`;
  return (
    <div className="cellules" role="img" aria-label={`Cellules, échelle resserrée, écart ${ecart(p.ecart_mv)}`}>
      {p.cellules_v.map((v, i) => <i key={i} title={`C${i + 1} ${tensionCellule(v)}`} className={i + 1 === p.cellule_max ? 'c-max' : i + 1 === p.cellule_min ? 'c-min' : undefined} style={{ '--h': v === null ? '0%' : part(v) } as CSSProperties} />)}
    </div>
  );
}

/** Les 16 tensions en chiffres ; la plus haute, la plus basse et celles qui s'équilibrent se voient. */
export function Tensions({ p }: { p: Pack }) {
  if (p.cellules_v.every((v) => v === null)) return null;
  return (
    <ol className="tensions" aria-label={`Tensions des cellules de ${p.court}, en volts`}>
      {p.cellules_v.map((v, i) => {
        const n = i + 1, egal = p.cellules_equilibrees.includes(n), role = n === p.cellule_max ? 'c-max' : n === p.cellule_min ? 'c-min' : '';
        return <li key={n} className={`${role}${egal ? ' c-eq' : ''}`} title={`C${n} ${tensionCellule(v)}${n === p.cellule_max ? ', la plus haute' : n === p.cellule_min ? ', la plus basse' : ''}${egal ? ', en équilibrage' : ''}`}><span>{n}</span><b className="tab">{nombre(v, 3)}</b></li>;
      })}
    </ol>
  );
}
