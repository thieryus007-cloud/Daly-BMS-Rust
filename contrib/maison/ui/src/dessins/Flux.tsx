import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { Icone } from '../composants/Icone';
import { useTaille } from '../crochets';
import { energie as kwh, hhmm, nombre, pourcent, puissance, puissancePaire, type Paire } from '../format';
import { Lien } from '../routes';
import type { Energie, Nombre } from '../types';
import { USAGES } from '../usages';

/** Épaisseur d'un lien et temps de parcours d'un point (03-systeme-visuel.md § 6). */
export const epaisseur = (w: number) => Math.min(8, 1.5 + 6 * Math.sqrt(Math.abs(w) / 3000));
/** Au demi-pas de 0,5 s : une puissance qui bouge un peu ne fait pas sauter les points. */
export const parcours = (w: number) => Math.max(0.9, Math.round((6 - 5 * Math.min(1, Math.abs(w) / 3000)) * 2) / 2);
const ACTIF_W = 15, CIBLE = '/energie/usages';

function Fleche({ d, w, c, pale }: { d: string; w: Nombre; c: string; pale?: boolean }) {
  if (w === null || w < ACTIF_W) return <path d={d} fill="none" stroke="var(--s-bordure)" strokeWidth="1.5" strokeLinecap="round" opacity={pale ? 0.3 : 1} />;
  const e = epaisseur(w), t = parcours(w);
  return (
    <g opacity={pale ? 0.3 : 1} fill={`var(${c})`} style={{ '--d': `path("${d}")`, '--t': `${t}s` } as CSSProperties}>
      <path d={d} fill="none" stroke={`var(${c})`} strokeOpacity=".3" strokeWidth={e.toFixed(1)} strokeLinecap="round" />
      {[0, 1, 2].map((k) => <circle key={k} className="grain" r={(e * 0.62 + 1).toFixed(1)} style={{ '--r': `${((-t * k) / 3).toFixed(2)}s` } as CSSProperties} />)}
      <path className="chevron" d="M-4 -5L3 0L-4 5" fill="none" stroke={`var(${c})`} strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" />
    </g>
  );
}
function Noeud({ x, y, r, c, icone, v: [v, u], nom, part }: { x: number; y: number; r: number; c: string; icone: string; v: Paire; nom: string; part?: Nombre }) {
  const C = 2 * Math.PI * (r - 4);
  return (
    <g transform={`translate(${x} ${y})`}>
      <circle r={r} fill="var(--s-surface)" />
      <circle r={r - 4} fill="none" stroke={`var(${c})`} strokeOpacity={part === undefined ? 1 : 0.22} strokeWidth="5" />
      {part !== undefined && part !== null && part > 0 && <circle r={r - 4} fill="none" stroke={`var(${c})`} strokeWidth="5" strokeDasharray={`${(C * part) / 100} ${C}`} transform="rotate(-90)" strokeLinecap="round" />}
      <g transform={`translate(-10 ${-r + 16})`} style={{ color: `var(${c})` }}><Icone nom={icone} /></g>
      <text y="9" textAnchor="middle" fontSize="24" fontWeight="640" letterSpacing="-.6" fill="var(--s-texte)">{v}{u && <tspan fontSize="13" fontWeight="600" fill="var(--s-texte-attenue)" letterSpacing="0"> {u}</tspan>}</text>
      <text y="28" textAnchor="middle" fontSize="12.5" fontWeight="600" fill="var(--s-texte-attenue)">{nom}</text>
    </g>
  );
}
const Texte = ({ x, y, t, fort, a = 'start' }: { x: number; y: number; t: string | null; fort?: boolean; a?: 'start' | 'middle' | 'end' }) =>
  t ? <text x={x} y={y} textAnchor={a} fontSize={fort ? 13.5 : 12.5} fontWeight={fort ? 650 : 400} fill={fort ? 'var(--s-texte)' : 'var(--s-texte-attenue)'}>{t}</text> : null;

/** Le soleil, la batterie, la maison, et où va l'énergie. Les points avancent toujours dans le sens réel. */
export function Flux({ e }: { e: Energie }) {
  const [ref, { l: L }] = useTaille<HTMLDivElement>(), scene = useRef<SVGSVGElement>(null), [vise, setVise] = useState<string | null>(null), [vu, setVu] = useState(true);
  // Hors de la vue, rien ne bouge.
  useEffect(() => {
    if (!scene.current) return;
    const o = new IntersectionObserver(([x]) => setVu(x.isIntersecting));
    o.observe(scene.current);
    return () => o.disconnect();
  }, [L > 0]);
  const etroit = L < 860, W = L >= 560 && etroit ? Math.floor((L - 28) / 2) : L, f = e.flux, sm = f?.soleil_maison ?? null, sb = f?.soleil_batterie ?? null, bm = f?.batterie_maison ?? null;
  const ecrit = (w: Nombre) => (w !== null && w >= ACTIF_W ? puissance(w) : null), usages = USAGES.map((u) => ({ ...u, w: e.usages.find((x) => x.id === u.id)?.w ?? null }));
  const batterie = (e.batterie_w ?? 0) > ACTIF_W && e.pleine_ts ? `pleine vers ${hhmm(e.pleine_ts)}` : e.bas ? `${pourcent(e.bas.soc_pct)} au plus bas` : null, pertes = f && f.pertes >= 50 ? `${puissance(f.pertes)} de pertes` : null;
  const charge: Paire = e.soc_pct === null ? ['—', ''] : [nombre(e.soc_pct), '%'], soleil = puissancePaire(e.soleil_w), maison = puissancePaire(e.maison_w);
  const phrase = f ? `Le soleil donne ${puissance(e.soleil_w)} : ${puissance(sm)} vers la maison, ${puissance(sb)} vers la batterie. La batterie fournit ${puissance(bm)}.${pertes ? ` ${pertes}.` : ''}` : 'Une mesure manque : le flux n’est pas connu.';
  const surUsage = (id: string) => ({ onPointerEnter: () => setVise(id), onPointerLeave: () => setVise(null), onFocus: () => setVise(id), onBlur: () => setVise(null) });
  const liste = (
    <div className="liste">
      {usages.map((u) => <Lien key={u.id} vers={CIBLE} className="rang trace" {...surUsage(u.id)}><span style={{ color: `var(${u.couleur})` }}><Icone nom={u.icone} /></span><span>{u.nom}</span><span className="tab fort">{puissance(u.w)}</span></Lien>)}
    </div>
  );
  let dessin = null;
  if (L > 0 && etroit) {
    const x = W / 2, a = 70, b = 266, ec = Math.min(92, W / 2 - 60), G = x - ec, D = x + ec;
    dessin = (
      <svg ref={scene} viewBox={`0 0 ${W} 352`} width={W} height="352" role="img" aria-label={phrase} className={vu ? 'flux' : 'flux arret'}>
        <Fleche d={`M${x - 34} ${a + 40} C${x - 60} ${a + 100} ${G} ${b - 120} ${G} ${b - 58}`} w={sb} c="--m-solaire" />
        <Fleche d={`M${x + 34} ${a + 40} C${x + 60} ${a + 100} ${D} ${b - 120} ${D} ${b - 58}`} w={sm} c="--m-solaire" />
        <Fleche d={`M${G + 58} ${b} L${D - 58} ${b}`} w={bm} c="--m-batterie" />
        <Noeud x={x} y={a} r={58} c="--m-solaire" icone="sun" v={soleil} nom="Soleil" />
        <Noeud x={G} y={b} r={58} c="--m-batterie" icone="battery-charging" v={charge} nom="Batterie" part={e.soc_pct} />
        <Noeud x={D} y={b} r={58} c="--m-maison" icone="house" v={maison} nom="Maison" />
        <Texte x={G - 34} y={a + 92} t={ecrit(sb)} fort a="middle" /><Texte x={D + 34} y={a + 92} t={ecrit(sm)} fort a="middle" /><Texte x={x} y={b - 14} t={ecrit(bm)} fort a="middle" />
        <Texte x={G} y={b + 78} t={batterie} a="middle" /><Texte x={D} y={b + 78} t={pertes ?? '5 usages'} a="middle" />
      </svg>
    );
  } else if (L > 0) {
    const sx = 92, mx = W * 0.57, by = 300, bx = W * 0.335, ux = W - 218;
    dessin = (
      <svg ref={scene} viewBox={`0 0 ${W} 392`} width={W} height="392" role="group" aria-label={phrase} className={vu ? 'flux' : 'flux arret'}>
        <Fleche d={`M${sx + 58} 104 L${mx - 60} 104`} w={sm} c="--m-solaire" />
        <Fleche d={`M${sx + 40} 148 C${sx + 80} 236 ${bx - 170} ${by} ${bx - 64} ${by}`} w={sb} c="--m-solaire" />
        <Fleche d={`M${bx + 64} ${by} C${mx - 50} ${by} ${mx} 250 ${mx} 164`} w={bm} c="--m-batterie" />
        {usages.map((u, k) => <Fleche key={u.id} pale={vise !== null && vise !== u.id} d={`M${mx + 58} 104 C${mx + 130} 104 ${ux - 90} ${36 + k * 76} ${ux - 4} ${36 + k * 76}`} w={u.w} c={u.couleur} />)}
        {usages.map((u, k) => (
          <g key={u.id} transform={`translate(${ux} ${10 + k * 76})`} opacity={vise !== null && vise !== u.id ? 0.55 : 1}>
            <Lien vers={CIBLE} aria-label={`${u.nom}, ${puissance(u.w)}`} {...surUsage(u.id)}>
              <rect x="1" y="1" width="214" height="52" rx="14" fill="var(--s-surface-2)" stroke={vise === u.id ? 'var(--s-proc-normal)' : 'var(--s-bordure)'} />
              <g transform="translate(15 17)" style={{ color: `var(${u.couleur})` }}><Icone nom={u.icone} /></g>
              <text x="47" y="32" fontSize="13.5" fontWeight="600" fill="var(--s-texte)">{u.nom}</text>
              <text x="201" y="32" textAnchor="end" fontSize="13.5" fill="var(--s-texte)" className="tab">{puissance(u.w)}</text>
            </Lien>
          </g>
        ))}
        <Noeud x={sx} y={104} r={62} c="--m-solaire" icone="sun" v={soleil} nom="Soleil" />
        <Noeud x={bx} y={by} r={66} c="--m-batterie" icone="battery-charging" v={charge} nom="Batterie" part={e.soc_pct} />
        <Noeud x={mx} y={104} r={62} c="--m-maison" icone="house" v={maison} nom="Maison" />
        <Texte x={sx} y={26} t={e.soleil_jour_kwh === null ? null : `${kwh(e.soleil_jour_kwh)} aujourd’hui`} a="middle" /><Texte x={mx} y={26} t={e.maison_jour_kwh === null ? null : `${kwh(e.maison_jour_kwh)} aujourd’hui`} a="middle" />
        <Texte x={(sx + mx) / 2} y={90} t={ecrit(sm)} fort a="middle" /><Texte x={sx + 118} y={by - 62} t={ecrit(sb)} fort /><Texte x={bx + 82} y={by - 14} t={ecrit(bm)} fort />
        <Texte x={bx + 82} y={by + 28} t={batterie} fort /><Texte x={bx + 82} y={by + 47} t={pertes} />
      </svg>
    );
  }
  return <div ref={ref} data-dessin="flux" className={L >= 560 && etroit ? 'flux-cote' : undefined} style={{ minHeight: 352 }}>{dessin}{L > 0 && etroit && liste}</div>;
}
