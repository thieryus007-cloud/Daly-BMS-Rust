import type { CSSProperties } from 'react';
import { echelleCellules } from '../ecrans/energie/calculs';
import { ecart, tensionCellule } from '../format';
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
