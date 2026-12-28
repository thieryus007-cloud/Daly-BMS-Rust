import type { CSSProperties } from 'react';
import { consigne } from '../format';
import type { Nombre } from '../types';

const BAS = 20, HAUT = 70, part = (t: number) => Math.round(Math.max(0, Math.min(1, (t - BAS) / (HAUT - BAS))) * 100);
/** La cuve : plus l'eau est chaude, plus le chaud descend ; l'encoche est la température visée. */
export function Cuve({ temperature: t, cible }: { temperature: Nombre; cible: Nombre }) {
  return (
    <div className={`cuve${t === null ? ' vide' : ''}`} role="img" aria-label={t === null ? 'Température de l’eau inconnue' : `Eau à ${consigne(t)}${cible === null ? '' : `, cible ${consigne(cible)}`}`} style={{ '--t': `${t === null ? 0 : part(t)}%`, '--cible': `${cible === null ? 0 : part(cible)}%` } as CSSProperties}>
      <i />{cible !== null && <em />}<b className="tab">{t === null ? '—' : `${Math.round(t)}°`}</b>
    </div>
  );
}
