import { useId, useRef, useState, type CSSProperties, type PointerEvent } from 'react';
import { Icone } from '../../composants/Icone';
import { useMaintenant } from '../../crochets';
import type { Radar, ZoneRadar } from '../../types';
import { detourner, direCible, direTemps, etatRadar, force, metres, phraseRadar, rectangle, suivre, taille, tourner, tracer, vitesse, type CartePositions, type Traces } from './calculs';

/** Le dessin compte en centimètres. */
const CM = 100;
export interface Edition { zone: ZoneRadar; surTrace: (z: Pick<ZoneRadar, 'u1' | 'v1' | 'u2' | 'v2'>) => void }
interface Proprietes { r: Radar; mini?: boolean; positions?: CartePositions | null; points?: [number, number, number, number][]; zones?: ZoneRadar[]; edition?: Edition }

export function useTraces(r: Radar): Traces {
  const t = useRef<Traces>(new Map()), vus = useRef<unknown>(null);
  if (vus.current !== r.cibles) { vus.current = r.cibles; t.current = suivre(t.current, r.cibles.filter((c) => c.dedans)); }
  return t.current;
}

/** La pièce vue de dessus : murs, radar et sa portée, personnes et leur traînée. Hachuré : ce que le radar ignore. */
export function Plan({ r, mini, positions, points, zones = r.zones, edition }: Proprietes) {
  const maintenant = useMaintenant(10000), id = useId().replace(/:/g, ''), traces = useTraces(r), p = r.piece;
  if (!p || !r.radar) return <div className="plan-r sans"><Icone nom="radar" /><span className="petit att">Dimensions de la pièce pas encore lues.</span></div>;
  const q = r.quarts, [W, H] = taille(p, q).map((x) => x * CM), t = (u: number, v: number) => tourner(u, v, p, q).map((x) => x * CM) as [number, number], [rx, ry] = t(r.radar[0], r.radar[1]);
  const marge = mini ? 10 : 34, muet = r.etat === 'muet' || r.etat === 'fige', max = Math.max(0, ...(positions?.carres.map((c) => c[2]) ?? []));
  const rects = zones.filter((z) => z.active || edition).flatMap((z) => { const x = rectangle(z, p, q); return x ? [{ x: x.x * CM, y: x.y * CM, w: x.w * CM, h: x.h * CM, vive: z === edition?.zone }] : []; });
  const trou = r.genre_zone === 'surveillee' && rects.length > 0;
  return (
    <div className={`plan-r${mini ? ' mini' : ''}${muet ? ' muet' : ''}${positions ? ' carte-p' : ''}`} style={{ '--rapport': (W + 2 * marge) / (H + 2 * marge) } as CSSProperties}>
      <Dessus r={r} boite={[W, H, marge]} edition={edition} libelle={positions ? 'Temps passé à chaque endroit' : `Plan de la pièce. ${phraseRadar(r, maintenant)}`}>
        <defs>
          <clipPath id={`m${id}`}><rect width={W} height={H} rx="6" /></clipPath>
          <pattern id={`h${id}`} width="12" height="12" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><line className="hachure" y2="12" /></pattern>
        </defs>
        <rect className="sol-r" width={W} height={H} rx="6" />
        <g clipPath={`url(#m${id})`}>
          {!mini && Array.from({ length: Math.ceil(W / CM) - 1 }, (_, i) => <line key={`x${i}`} className="trame" x1={(i + 1) * CM} x2={(i + 1) * CM} y2={H} />)}
          {!mini && Array.from({ length: Math.ceil(H / CM) - 1 }, (_, i) => <line key={`y${i}`} className="trame" y1={(i + 1) * CM} y2={(i + 1) * CM} x2={W} />)}
          {positions?.carres.map(([x, y, s]) => { const c = rectangle({ u1: x * positions.pas_m, v1: y * positions.pas_m, u2: (x + 1) * positions.pas_m, v2: (y + 1) * positions.pas_m }, p, q); return c && <rect key={`${x}:${y}`} className="carre" x={c.x * CM + 1} y={c.y * CM + 1} width={Math.max(0, c.w * CM - 2)} height={Math.max(0, c.h * CM - 2)} rx="3" style={{ fillOpacity: 0.1 + 0.85 * force(s, max) }}><title>{direTemps(s)}</title></rect>; })}
          {!positions && r.portee_m !== null && <circle className="portee" cx={rx} cy={ry} r={r.portee_m * CM} />}
          {trou ? rects.map((x, i) => <path key={i} className="ignore" fill={`url(#h${id})`} fillRule="evenodd" d={`M0 0H${W}V${H}H0ZM${x.x} ${x.y}h${x.w}v${x.h}h${-x.w}Z`} />) : rects.map((x, i) => <rect key={i} className="ignore" fill={`url(#h${id})`} x={x.x} y={x.y} width={x.w} height={x.h} />)}
          {points?.map(([u, v], i) => { const [x, y] = t(u, v); return <circle key={i} className="point-r" cx={x} cy={y} r="3.5" />; })}
        </g>
        {rects.map((x, i) => <rect key={i} className={`bord-z${x.vive ? ' vive' : ''}`} x={x.x} y={x.y} width={x.w} height={x.h} rx="4" />)}
        <rect className="murs" width={W} height={H} rx="6" />
        <g className="radar-r" transform={`translate(${rx} ${ry})`}>{r.etat === 'direct' && !positions && <circle className="onde" r={mini ? 34 : 26} />}<rect x="-8" y="-8" width="16" height="16" rx="4" /></g>
        {!positions && !muet && [...traces].map(([n, l]) => l.length > 1 && <polyline key={n} className="trace-r" points={l.map(([u, v]) => t(u, v).map(Math.round).join(',')).join(' ')} />)}
        {!positions && !muet && r.cibles.map((c, i) => {
          const [x, y] = t(c.u, c.v), [bx, by] = [Math.min(W + marge - 14, Math.max(14 - marge, x)), Math.min(H + marge - 14, Math.max(14 - marge, y))], [ax, ay] = tourner(c.vu, c.vv, { ...p, largeur_m: 0, longueur_m: 0 }, q), va = vitesse(c);
          return (
            <g key={c.id} className={`pers${c.dedans ? '' : ' dehors'}`} style={{ transform: `translate(${bx}px, ${by}px)` }}>
              <title>{`${compterUne(i)} : ${direCible(c, r)}`}</title>
              {c.dedans && <circle className="halo" r={mini ? 34 : 27} />}
              {c.dedans && va > 0.15 && <path className="sens" d="M0 -6L12 0L0 6Z" transform={`rotate(${(Math.atan2(ay, ax) * 180) / Math.PI}) translate(18 0)`} />}
              <circle className="corps" r={mini ? 17 : 14} />
              {!mini && <text dy="5.5">{i + 1}</text>}
            </g>
          );
        })}
        {!mini && <><text className="cote-r" x={W / 2} y={-12}>{metres(W / CM, 2)}</text><text className="cote-r" transform={`translate(${-12} ${H / 2}) rotate(-90)`}>{metres(H / CM, 2)}</text></>}
      </Dessus>
      {muet && <div className="voile-r"><Icone nom="cloud-off" /><span>{etatRadar(r, maintenant)}</span></div>}
    </div>
  );
}
const compterUne = (i: number) => `Personne ${i + 1}`;

/** Le cadre du dessin ; pendant une édition, un rectangle s'y trace au doigt ou à la souris. */
function Dessus({ r, boite: [W, H, m], edition, libelle, children }: { r: Radar; boite: [number, number, number]; edition?: Edition; libelle: string; children: React.ReactNode }) {
  const ref = useRef<SVGSVGElement>(null), [depart, setDepart] = useState<[number, number] | null>(null), p = r.piece!;
  const lire = (e: PointerEvent): [number, number] => { const s = ref.current!, k = s.createSVGPoint(); k.x = e.clientX; k.y = e.clientY; const l = k.matrixTransform(s.getScreenCTM()!.inverse()); return detourner(l.x / CM, l.y / CM, p, r.quarts); };
  const gestes = edition && {
    onPointerDown: (e: PointerEvent) => { if (e.button !== 0) return; ref.current!.setPointerCapture(e.pointerId); setDepart(lire(e)); },
    onPointerMove: (e: PointerEvent) => { if (depart) edition.surTrace(tracer(depart, lire(e), p)); },
    // Au relâcher, la place du doigt est relue : le dernier mouvement peut ne pas être encore dessiné.
    onPointerUp: (e: PointerEvent) => { if (depart) edition.surTrace(tracer(depart, lire(e), p)); setDepart(null); }, onPointerCancel: () => setDepart(null),
  };
  return <svg ref={ref} viewBox={`${-m} ${-m} ${W + 2 * m} ${H + 2 * m}`} role="img" aria-label={libelle} className={edition ? 'edition' : undefined} {...gestes}>{children}</svg>;
}
