import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';
import { Icone } from '../../composants/Icone';
import { useMaintenant } from '../../crochets';
import type { Radar } from '../../types';
import { direCible, etatRadar, mursDuFond, phraseRadar, projeter } from './calculs';
import { useTraces } from './Plan';

/** La pièce en volume : chaque personne à la hauteur mesurée. Elle se tourne au doigt, à la souris ou aux flèches. */
export function Volume({ r, points }: { r: Radar; points?: [number, number, number, number][] }) {
  const [azimut, setAzimut] = useState(r.quarts * 90 + 32), geste = useRef<{ x: number; de: number } | null>(null), traces = useTraces(r), maintenant = useMaintenant(10000), p = r.piece;
  if (!p || !r.radar) return null;
  const { largeur_m: L, longueur_m: l, hauteur_m: h } = p, pr = projeter(p, azimut), en = (u: number, v: number, z: number) => pr(u, v, z).map((x) => Math.round(x * 100)).join(','), muet = r.etat === 'muet' || r.etat === 'fige';
  const R = Math.hypot(L, l) * 50, haut = R * 0.5 + h * 86.6, m = 20, coins: [number, number][] = [[0, 0], [L, 0], [L, l], [0, l]], fond = mursDuFond(p, azimut), [ru, rv, rh] = r.radar, [rx, ry] = pr(ru, rv, rh).map((x) => x * 100), [px, py] = pr(ru, rv, 0).map((x) => x * 100);
  const entiers = (n: number) => Array.from({ length: Math.ceil(n) - 1 }, (_, i) => i + 1), tour = (d: number) => setAzimut((a) => (((a + d) % 360) + 360) % 360);
  // Les plus loin d'abord : une personne devant en cache une autre, comme dans la pièce.
  const gens = muet ? [] : r.cibles.map((c, i) => ({ c, i, y: pr(c.u, c.v, 0)[1] })).filter((x) => x.c.dedans).sort((a, b) => a.y - b.y);
  const bas = (e: PointerEvent<HTMLDivElement>) => { if (e.button !== 0) return; e.currentTarget.setPointerCapture(e.pointerId); geste.current = { x: e.clientX, de: azimut }; };
  const bouge = (e: PointerEvent) => { const g = geste.current; if (g) setAzimut((((g.de - (e.clientX - g.x) * 0.5) % 360) + 360) % 360); };
  const touche = (e: KeyboardEvent) => { const d = { ArrowLeft: -15, ArrowRight: 15 }[e.key]; if (d) { e.preventDefault(); tour(d); } };
  return (
    <div className={`plan-r volume${muet ? ' muet' : ''}`} role="slider" tabIndex={0} aria-label="Angle de la vue" aria-valuemin={0} aria-valuemax={359} aria-valuenow={Math.round(azimut)} aria-valuetext={`${Math.round(azimut)} degrés`} style={{ '--rapport': (2 * (R + m)) / (haut + R * 0.5 + 2 * m) } as CSSProperties} onPointerDown={bas} onPointerMove={bouge} onPointerUp={() => { geste.current = null; }} onPointerCancel={() => { geste.current = null; }} onKeyDown={touche}>
      <svg viewBox={`${-R - m} ${-haut - m} ${2 * (R + m)} ${haut + R * 0.5 + 2 * m}`} role="img" aria-label={`Vue en volume. ${phraseRadar(r, maintenant)}`}>
        <polygon className="sol-r" points={coins.map(([u, v]) => en(u, v, 0)).join(' ')} />
        {entiers(L).map((u) => <polyline key={`u${u}`} className="trame" points={`${en(u, 0, 0)} ${en(u, l, 0)}`} />)}
        {entiers(l).map((v) => <polyline key={`v${v}`} className="trame" points={`${en(0, v, 0)} ${en(L, v, 0)}`} />)}
        {fond.map(([u1, v1, u2, v2], i) => <polygon key={i} className={`mur-r n${i}`} points={[en(u1, v1, 0), en(u2, v2, 0), en(u2, v2, h), en(u1, v1, h)].join(' ')} />)}
        {r.zones.filter((z) => z.active).map((z, i) => <polygon key={i} className="bord-z" points={[[z.u1, z.v1], [z.u2, z.v1], [z.u2, z.v2], [z.u1, z.v2]].map(([u, v]) => en(Math.min(L, Math.max(0, u)), Math.min(l, Math.max(0, v)), 0)).join(' ')} />)}
        {points?.map(([u, v, z], i) => { const [x, y] = pr(u, v, z); return <circle key={i} className="point-r" cx={x * 100} cy={y * 100} r="3.5" />; })}
        {[...traces].map(([n, t]) => t.length > 1 && <polyline key={n} className="trace-r" points={t.map(([u, v]) => en(u, v, 0)).join(' ')} />)}
        {gens.map(({ c, i }) => {
          const [x, y] = pr(c.u, c.v, 0).map((k) => k * 100), dz = Math.max(0, c.h) * 86.6;
          return (
            <g key={c.id} className="pers" style={{ transform: `translate(${x}px, ${y}px)` }}>
              <title>{`Personne ${i + 1} : ${direCible(c, r)}`}</title>
              <ellipse className="halo" rx="30" ry="15" /><line className="tige" y2={-dz} />
              <g style={{ transform: `translateY(${-dz}px)` }}><circle className="corps" r="16" /><text dy="6">{i + 1}</text></g>
            </g>
          );
        })}
        <polyline className="fil" points={`${rx},${ry} ${px},${py}`} />
        <g className="radar-r" transform={`translate(${rx} ${ry})`}><rect x="-9" y="-6" width="18" height="12" rx="4" /></g>
        <polygon className="plafond" points={coins.map(([u, v]) => en(u, v, h)).join(' ')} />
      </svg>
      {muet ? <div className="voile-r"><Icone nom="cloud-off" /><span>{etatRadar(r, maintenant)}</span></div>
        : <span className="tourner" onPointerDown={(e) => e.stopPropagation()}><button type="button" className="btn carre" aria-label="Tourner vers la gauche" onClick={() => tour(-30)}><Icone nom="rotate-ccw" /></button><button type="button" className="btn carre" aria-label="Tourner vers la droite" onClick={() => tour(30)}><Icone nom="rotate-cw" /></button></span>}
    </div>
  );
}
