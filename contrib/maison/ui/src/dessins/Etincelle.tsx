import { useMemo } from 'react';
import { useTaille } from '../crochets';
import { minuit } from '../format';
import type { Nombre } from '../types';
import { aire, trait } from './echelles';

/** Petite courbe sans axe, de minuit à minuit ou de `de` à `jusqua` : sa forme suffit, les nombres sont à côté. Sans
 *  `min`, elle part de zéro et se remplit. */
export function Etincelle({ valeurs, min, max, couleur, maintenant, de, jusqua, libelle }: { valeurs: [number, Nombre][]; min?: number; max: number; couleur: string; maintenant: number; de?: number; jusqua?: number; libelle: string }) {
  const [ref, { l: W }] = useTaille<HTMLDivElement>(), H = 44, a = de ?? minuit(maintenant), b = jusqua ?? minuit(maintenant, 1), bas = min ?? 0;
  const pts = useMemo(() => valeurs.filter(([t]) => t >= a).map(([t, v]) => ({ t, v })), [valeurs, a]);
  const X = (t: number) => (W * (t - a)) / (b - a), Y = (v: number) => H - 1 - ((H - 4) * (Math.min(v, max) - bas)) / (max - bas || 1);
  return (
    <div ref={ref} style={{ height: H }}>
      {W > 0 && (
        <svg viewBox={`0 0 ${W} ${H}`} width={W} height={H} role="img" aria-label={libelle} style={{ display: 'block' }}>
          <line x1="0" x2={W} y1={H - 0.5} y2={H - 0.5} stroke="var(--s-bordure)" />
          {min === undefined && <path d={aire(pts, X, Y, H - 1)} fill={`var(${couleur})`} opacity=".24" />}
          <path d={trait(pts, X, Y)} fill="none" stroke={`var(${couleur})`} strokeWidth="1.75" strokeLinejoin="round" />
        </svg>
      )}
    </div>
  );
}
