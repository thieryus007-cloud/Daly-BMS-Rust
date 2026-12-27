import { useMemo } from 'react';
import { useTaille } from '../crochets';
import { minuit } from '../format';
import type { Nombre } from '../types';
import { aire, trait } from './echelles';

/** Petite courbe de la journée, de minuit à minuit, sans axe : sa forme suffit, les nombres sont à côté. */
export function Etincelle({ valeurs, max, couleur, maintenant, libelle }: { valeurs: [number, Nombre][]; max: number; couleur: string; maintenant: number; libelle: string }) {
  const [ref, { l: W }] = useTaille<HTMLDivElement>(), H = 44, a = minuit(maintenant), b = minuit(maintenant, 1);
  const pts = useMemo(() => valeurs.filter(([t]) => t >= a).map(([t, v]) => ({ t, v })), [valeurs, a]);
  const X = (t: number) => (W * (t - a)) / (b - a), Y = (v: number) => H - 1 - ((H - 4) * Math.min(v, max)) / (max || 1);
  return (
    <div ref={ref} style={{ height: H }}>
      {W > 0 && (
        <svg viewBox={`0 0 ${W} ${H}`} width={W} height={H} role="img" aria-label={libelle} style={{ display: 'block' }}>
          <line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} stroke="var(--s-bordure)" />
          <path d={aire(pts, X, Y, H - 1)} fill={`var(${couleur})`} opacity=".24" />
          <path d={trait(pts, X, Y)} fill="none" stroke={`var(${couleur})`} strokeWidth="1.75" strokeLinejoin="round" />
        </svg>
      )}
    </div>
  );
}
