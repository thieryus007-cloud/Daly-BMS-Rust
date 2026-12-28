import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { useTaille } from '../crochets';
import { nombre } from '../format';

const HAUT = 100, Y = 46, DE = 10, A = 30, MIN = 17, MAX = 30, SEUIL_PX = 6, PROCHE_PX = 40;
const borner = (t: number) => Math.min(MAX, Math.max(MIN, Math.round(t)));
export interface Reglette { nom: string; piece: number | null; consigne: number | null; bas?: number | null; haut?: number | null; marche: boolean; mode: string | null; desactive?: boolean; surChoix: (consigne: number) => void }

/** Ce que l'unité doit combler : de la pièce à la consigne, dans le sens où elle travaille. */
export function ecartAComble(piece: number | null, consigne: number | null, marche: boolean, mode: string | null): 'chaud' | 'frais' | null {
  if (!marche || piece === null || consigne === null || piece === consigne) return null;
  const monte = consigne > piece;
  if (mode === 'heat') return monte ? 'chaud' : null;
  if (mode === 'cool' || mode === 'dry') return monte ? null : 'frais';
  return mode === 'heat_cool' ? (monte ? 'chaud' : 'frais') : null;
}

/** La pièce, la consigne et la règle sur une même échelle de 10 à 30 °C ; la consigne se glisse, de 17 à 30. */
export function RegleThermique({ nom, piece, consigne, bas, haut, marche, mode, desactive, surChoix }: Reglette) {
  const [ref, { l }] = useTaille<HTMLDivElement>(), [local, setLocal] = useState<number | null>(null), geste = useRef<{ x: number; pris: boolean } | null>(null), choisir = useRef(surChoix);
  useEffect(() => { choisir.current = surChoix; });
  const X = (t: number) => 14 + ((l - 28) * (Math.min(A, Math.max(DE, t)) - DE)) / (A - DE), v = local ?? consigne, ecart = ecartAComble(piece, v, marche, mode);
  const lire = (e: PointerEvent<SVGElement>) => { const r = ref.current!.getBoundingClientRect(); return borner(DE + ((e.clientX - r.left - 14) / (l - 28)) * (A - DE)); };
  const prendre = (e: PointerEvent<SVGElement>) => { if (desactive || e.button !== 0) return; geste.current = { x: e.clientX, pris: e.pointerType === 'mouse' }; e.currentTarget.setPointerCapture(e.pointerId); };
  const bouger = (e: PointerEvent<SVGElement>) => { const g = geste.current; if (!g) return; if (!g.pris && Math.abs(e.clientX - g.x) > SEUIL_PX) g.pris = true; if (g.pris) setLocal(lire(e)); };
  const lacher = (e: PointerEvent<SVGElement>) => { const g = geste.current; geste.current = null; if (g?.pris) { const x = lire(e); setLocal(null); if (x !== consigne) choisir.current(x); } };
  const touche = (e: KeyboardEvent) => { const d = ({ ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 } as Record<string, number>)[e.key]; if (!d || desactive || consigne === null) return; e.preventDefault(); const x = borner(consigne + d); if (x !== consigne) surChoix(x); };

  const serre = piece !== null && v !== null && Math.abs(X(piece) - X(v)) < PROCHE_PX, aGauche = serre && piece! <= v!, xp = piece === null ? 0 : serre ? (aGauche ? Math.min(X(piece), X(v!) - 20) : Math.max(X(piece), X(v!) + 20)) : Math.min(l - 34, Math.max(34, X(piece)));
  const hors = piece === null ? null : piece < DE ? 'M4 -5l-5 5 5 5' : piece > A ? 'M-4 -5l5 5 -5 5' : null;
  return (
    <div ref={ref} className="thermo" style={{ height: HAUT }}>
      {l > 0 && (
        <svg viewBox={`0 0 ${l} ${HAUT}`} height={HAUT}>
          <rect x="14" y={Y - 7} width={l - 28} height="14" rx="7" fill="var(--s-surface-2)" stroke="var(--s-bordure)" />
          {ecart && <rect x={Math.min(X(piece!), X(v!))} y={Y - 7} width={Math.abs(X(v!) - X(piece!))} height="14" fill={`var(--m-${ecart})`} opacity=".85" />}
          {typeof bas === 'number' && typeof haut === 'number' && <g className="seuils"><path d={`M${X(bas)} ${Y + 13}v6H${X(haut)}v-6`} fill="none" stroke="var(--s-texte-attenue)" strokeWidth="1.5" /><text x={(X(bas) + X(haut)) / 2} y={Y + 33} textAnchor="middle" fontSize="11.5" fontWeight="600" fill="var(--s-texte)">règle {nombre(bas, bas % 1 ? 1 : 0)}–{nombre(haut, haut % 1 ? 1 : 0)}°</text></g>}
          {[10, 15, 20, 25, 30].map((t) => <text key={t} x={X(t)} y={HAUT - 4} textAnchor="middle" fontSize="11" fill="var(--s-texte-attenue)">{t}°</text>)}
          {piece !== null && <g><g transform={`translate(${X(piece)} ${Y})`}><circle r="8" fill="var(--s-texte)" stroke="var(--s-surface)" strokeWidth="3" />{hors && <path d={hors} fill="none" stroke="var(--s-surface)" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />}</g><text x={xp} y={Y - 21} textAnchor={serre ? (aGauche ? 'end' : 'start') : 'middle'} fontSize="12.5" fontWeight="650" fill="var(--s-texte)">pièce {nombre(piece, 1)}°</text></g>}
          {v !== null && (
            <g className="poignee" transform={`translate(${X(v)} ${Y})`} opacity={desactive ? 0.5 : 1} role="slider" tabIndex={desactive ? -1 : 0} aria-label={`${nom}, consigne`} aria-disabled={desactive || undefined} aria-valuemin={MIN} aria-valuemax={MAX} aria-valuenow={v}
              aria-valuetext={`${v} degrés${piece === null ? '' : `, pièce à ${nombre(piece, 1)} degrés`}`} onPointerDown={prendre} onPointerMove={bouger} onPointerUp={lacher} onPointerCancel={() => { geste.current = null; setLocal(null); }} onKeyDown={touche}>
              <rect x="-24" y="-24" width="48" height="48" fill="transparent" />
              <rect className="carre" x="-17" y="-17" width="34" height="34" rx="12" fill="var(--s-surface)" stroke={marche ? `var(--m-${mode === 'cool' || mode === 'dry' ? 'frais' : 'chaud'})` : 'var(--s-proc-normal)'} strokeWidth="2.5" />
              <text y="5" textAnchor="middle" fontSize="14" fontWeight="700" fill="var(--s-texte)">{nombre(v)}</text>
            </g>
          )}
        </svg>
      )}
    </div>
  );
}
