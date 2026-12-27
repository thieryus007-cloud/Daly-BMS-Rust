import { useId, useMemo, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { Puce } from '../composants/TuileVue';
import { useMaintenant, useTaille } from '../crochets';
import { jourLong } from '../dates';
import { energie as kwh, heure, hhmm, joindre, minuit, pourcent, puissance, puissancePaire } from '../format';
import type { Energie, Ruban as Donnees, Usage } from '../types';
import { USAGES } from '../usages';
import { aire, avenir, bande, BLOCS, depuis, domaine, DROITE, GOUTTIERE, graduations, HAUT, jusqua, lecture, libelle, lignes, lumiere, palier, QUART, rangees, serie, SOC_BAS, SOC_HAUT, trait, ZERO, type Periode } from './echelles';

const COULEUR = Object.fromEntries(USAGES.map((u) => [u.id, u.couleur])) as Record<Usage, string>;
const POINTILLE = { strokeDasharray: '1.5 5', strokeLinecap: 'round' as const, strokeWidth: 2 };

type Direct = Pick<Energie, 'soleil_w' | 'maison_w' | 'soc_pct'>;
const SANS_DIRECT: Direct = { soleil_w: null, maison_w: null, soc_pct: null };

/** La journée d'un coup d'œil : soleil et maison en haut, batterie au milieu, usages en bas. `jour` : minuit d'un jour
 *  passé, sans avenir ni « maintenant » ; `veille` : la prévision faite la veille. */
export function Ruban({ r, energie, periode, jour: passeDe, veille, hauteur = 262 }: { r: Donnees; energie?: Energie; periode: Periode; jour?: number; veille?: boolean; hauteur?: number }) {
  const [ref, { l: W }] = useTaille<HTMLDivElement>(), horloge = useMaintenant(60000), id = useId(), fini = passeDe !== undefined, maintenant = fini ? minuit(passeDe, 1) : horloge;
  // La hauteur en plus va aux puissances ; le reste glisse d'autant.
  const plus = hauteur - 262, zero = ZERO + plus, socHaut = SOC_HAUT + plus, socBas = SOC_BAS + plus, yBlocs = BLOCS + plus, e: Direct = energie ?? SANS_DIRECT;
  const [vise, setVise] = useState<number | null>(null);
  const d = useMemo(() => {
    if (!W) return null;
    const dom: [number, number] = passeDe !== undefined ? [passeDe, maintenant] : domaine(periode, maintenant), etroit = W < 560, X = (t: number) => GOUTTIERE + ((W - GOUTTIERE - DROITE) * (t - dom[0])) / (dom[1] - dom[0]);
    const dedans = (t: number) => t >= dom[0] - QUART && t <= dom[1] + QUART, coupe = (ts: number[], v: (number | null)[], dt?: number) => serie(ts, v, dt).filter((p) => dedans(p.t));
    // Pas de trait posé sur le zéro la nuit.
    const jour = (l: ReturnType<typeof serie>) => l.map((p) => (p.v !== null && p.v <= 5 ? { ...p, v: null } : p));
    const { passe, futur } = r, bas = futur.soleil_bas_w, haut = futur.soleil_haut_w, x = maintenant;
    const soleil = coupe(passe.ts, passe.soleil_w), maison = coupe(passe.ts, passe.maison_w), soc = coupe(passe.ts, passe.soc_pct, 0), prevu = veille ? coupe(passe.ts, passe.soleil_prevu_w) : [];
    const soleilF = coupe(futur.ts, futur.soleil_w), maisonF = coupe(futur.ts, futur.maison_w), socF = coupe(futur.ts, futur.soc_pct, 0);
    const p = palier(Math.max(0, e.soleil_w ?? 0, e.maison_w ?? 0, ...[...soleil, ...maison, ...soleilF, ...maisonF, ...coupe(futur.ts, haut), ...prevu].map((q) => q.v ?? 0)));
    const socs = [...soc, ...socF].map((q) => q.v).filter((v): v is number => v !== null), plancher = Math.min(e.soc_pct ?? 100, ...socs) < 40 ? 0 : 40;
    const Y = (w: number) => zero - ((zero - HAUT) * w) / p, S = (v: number) => socBas - ((socBas - socHaut) * (v - plancher)) / (100 - plancher);
    const blocs = rangees(r.blocs, dom), H = hauteur + (blocs.some((b) => b.rang) ? 24 : 0);
    const vus = soc.filter((q) => q.v !== null && q.t >= dom[0] && q.t < x), min = vus.length ? vus.reduce((a, b) => (b.v! < a.v! ? b : a)) : null;
    const fin = periode === 'jour' ? [...socF].reverse().find((q) => q.t <= dom[1] && q.v !== null) : null;
    return {
      dom, etroit, X, Y, S, p, blocs, H, min, fin, plancher, lumieres: lumiere(r), prevu: jour(prevu),
      soleil: jour(jusqua(soleil, x, e.soleil_w)), maison: jusqua(maison, x, e.maison_w), soc: jusqua(soc, x, e.soc_pct),
      soleilF: jour(depuis(soleilF, x, e.soleil_w)), maisonF: depuis(maisonF, x, e.maison_w), socF: depuis(socF, x, e.soc_pct),
      bande: bande(futur.ts.filter((t) => dedans(t - QUART / 2)), bas.filter((_, i) => dedans(futur.ts[i] - QUART / 2)), haut.filter((_, i) => dedans(futur.ts[i] - QUART / 2)), x, e.soleil_w, X, Y),
      heures: graduations(dom, periode, etroit, X, fini ? -Infinity : x),
    };
  }, [r, e.soleil_w, e.maison_w, e.soc_pct, periode, maintenant, W, passeDe, veille, hauteur]);

  if (!r.passe.ts.length) return <div data-dessin="ruban" ref={ref} className="vide" style={{ minHeight: hauteur }}>Pas encore de relevé.</div>;
  const lu = d && vise !== null ? lecture(r, vise, maintenant) : null, x = d ? d.X(maintenant) : 0, xl = d && lu ? Math.max(GOUTTIERE, Math.min(W - DROITE, d.X(lu.t))) : 0;
  const temps = (ev: PointerEvent<SVGSVGElement>) => { const b = ev.currentTarget.getBoundingClientRect(), [a, z] = d!.dom; return Math.max(a, Math.min(z - 1, a + ((ev.clientX - b.left - GOUTTIERE) / (W - GOUTTIERE - DROITE)) * (z - a))); };
  const clavier = (ev: KeyboardEvent) => {
    const pas = { ArrowLeft: -QUART, ArrowRight: QUART }[ev.key];
    if (ev.key === 'Escape') setVise(null);
    if (!pas || !d) return;
    ev.preventDefault(); setVise(Math.max(d.dom[0] + 1, Math.min(d.dom[1] - 1, (vise ?? maintenant) + pas)));
  };
  const socJour = r.passe.soc_pct.filter((v, i): v is number => v !== null && r.passe.ts[i] >= (passeDe ?? minuit(maintenant)));
  const phrase = `${fini ? `${jourLong(passeDe)} : ${kwh(r.passe.soleil_w.reduce<number>((s, w) => s + (w ?? 0) / 4000, 0))}` : `Aujourd’hui : ${kwh(energie?.soleil_jour_kwh)}`} de soleil${socJour.length ? `, batterie entre ${Math.round(Math.min(...socJour))} et ${pourcent(Math.max(...socJour))}` : ''}${energie?.pleine_ts ? `, pleine vers ${heure(energie.pleine_ts, maintenant)}` : ''}.`;
  return (
    <div data-dessin="ruban" ref={ref} style={{ minHeight: hauteur }}>
      {d && (
        <svg viewBox={`0 0 ${W} ${d.H}`} height={d.H} role="img" aria-label={phrase} tabIndex={0} onKeyDown={clavier} onBlur={() => setVise(null)}
          onPointerMove={(ev) => setVise(temps(ev))} onPointerDown={(ev) => setVise(temps(ev))} onPointerLeave={() => setVise(null)}>
          <defs>
            <linearGradient id={`${id}s`}><stop offset="0" stopColor="var(--m-solaire)" stopOpacity="0" /><stop offset=".5" stopColor="var(--m-solaire)" stopOpacity=".15" /><stop offset="1" stopColor="var(--m-solaire)" stopOpacity="0" /></linearGradient>
            <clipPath id={`${id}c`}><rect x={GOUTTIERE} y="0" width={W - GOUTTIERE - DROITE} height={d.H} /></clipPath>
          </defs>
          <g clipPath={`url(#${id}c)`}>
            {d.lumieres.map(([a, b]) => <rect key={a} x={d.X(a)} y="0" width={d.X(b) - d.X(a)} height={socBas} fill={`url(#${id}s)`} />)}
            {periode === '48h' && d.heures.filter((h) => h.minuit).map((h) => <line key={h.t} x1={d.X(h.t)} x2={d.X(h.t)} y1="4" y2={socBas} stroke="var(--s-bordure)" />)}
          </g>
          {lignes(d.p).map((w) => (
            <g key={w}>
              <line x1={GOUTTIERE} x2={W - DROITE} y1={d.Y(w)} y2={d.Y(w)} stroke="var(--s-bordure)" />
              <text x={GOUTTIERE - 8} y={d.Y(w) + 4} textAnchor="end" fontSize="11" fill="var(--s-texte-attenue)">{w / 1000}{w === d.p ? ' kW' : ''}</text>
            </g>
          ))}
          <g clipPath={`url(#${id}c)`} fill="none" strokeLinejoin="round">
            <path d={aire(d.soleil, d.X, d.Y, zero)} fill="var(--m-solaire)" opacity=".26" />
            <path d={d.bande} fill="var(--m-solaire)" opacity=".14" />
            <path d={trait(d.prevu, d.X, d.Y)} stroke="var(--m-solaire)" strokeWidth="1.5" strokeDasharray="5 4" opacity=".55" />
            <path d={trait(d.soleil, d.X, d.Y)} stroke="var(--m-solaire)" strokeWidth="2.25" />
            <path d={trait(d.soleilF, d.X, d.Y)} stroke="var(--m-solaire)" {...POINTILLE} />
            <path d={trait(d.maison, d.X, d.Y)} stroke="var(--m-maison)" strokeWidth="2" />
            <path d={trait(d.maisonF, d.X, d.Y)} stroke="var(--m-maison)" {...POINTILLE} />
            <path d={aire(d.soc, d.X, d.S, socBas)} fill="var(--m-batterie)" opacity=".26" />
            <path d={trait(d.soc, d.X, d.S)} stroke="var(--m-batterie)" strokeWidth="2.25" />
            <path d={trait(d.socF, d.X, d.S)} stroke="var(--m-batterie)" {...POINTILLE} />
          </g>
          <line x1={GOUTTIERE} x2={W - DROITE} y1={socBas} y2={socBas} stroke="var(--s-bordure)" />
          <Etiquettes d={d} W={W} x={fini ? Infinity : x} base={socBas} />
          {d.blocs.map((b) => {
            const a = Math.max(GOUTTIERE, d.X(b.debut_ts)), l = Math.max(3, Math.min(W - DROITE, d.X(b.fin_ts)) - a), y = yBlocs + b.rang * 24, nom = libelle(b.noms, l), c = `var(${COULEUR[b.usage]})`;
            return (
              <g key={`${b.usage}${b.debut_ts}${b.prevu}`}>
                <title>{`${b.noms[0]}, ${fini ? hhmm(b.debut_ts) : heure(b.debut_ts, maintenant)} à ${hhmm(b.fin_ts)}${b.prevu ? ' (prévu)' : ''}`}</title>
                <rect x={a} y={y} width={l} height="20" rx={Math.min(6, l / 2)} fill={`color-mix(in srgb, ${c} ${b.prevu ? 12 : 30}%, var(--s-surface))`} stroke={c} strokeWidth="1.5" strokeDasharray={b.prevu ? '4 3' : undefined} />
                {nom && <text x={a + l / 2} y={y + 14} textAnchor="middle" fontSize="11.5" fontWeight="600" fill="var(--s-texte)">{nom}</text>}
              </g>
            );
          })}
          {d.heures.map((h) => <text key={h.t} x={d.X(h.t)} y={d.H - 8} textAnchor={d.X(h.t) < GOUTTIERE + 12 ? 'start' : d.X(h.t) > W - DROITE - 12 ? 'end' : 'middle'} fontSize="11.5" fill="var(--s-texte-attenue)">{h.texte}</text>)}
          {!fini && <line x1={x} x2={x} y1="4" y2={d.H - 22} stroke="var(--s-texte)" strokeWidth="1.5" />}
          {([[e.soleil_w, d.Y, '--m-solaire'], [e.maison_w, d.Y, '--m-maison'], [e.soc_pct, d.S, '--m-batterie']] as const).map(([v, y, c]) => v !== null && <circle key={c} cx={x} cy={y(v)} r="5" fill={`var(${c})`} stroke="var(--s-surface)" strokeWidth="2" />)}
          {!fini && <g transform={`translate(${Math.max(23, Math.min(W - 23, x))} ${d.H - 12})`}>
            <rect x="-23" y="-10" width="46" height="20" rx="10" fill="var(--m-marche-fond)" />
            <text y="4" textAnchor="middle" fontSize="11.5" fontWeight="700" fill="var(--m-marche-encre)">{hhmm(maintenant)}</text>
          </g>}
          {lu && <line x1={xl} x2={xl} y1="4" y2={socBas} stroke="var(--s-texte)" strokeDasharray="3 3" />}
        </svg>
      )}
      {lu && (
        <div className="bulle" style={{ left: Math.max(0, Math.min(W - 168, xl > W - 190 ? xl - 180 : xl + 12)) }}>
          <div className="ligne"><b className="tab">{fini ? hhmm(lu.debut) : heure(lu.debut, maintenant)}</b>{lu.prevu && <Puce texte="Prévu" qualite="prevue" />}</div>
          {[['Soleil', joindre(puissancePaire(lu.soleil)), '--m-solaire'], ['Maison', puissance(lu.maison), '--m-maison'], ['Batterie', pourcent(lu.soc), '--m-batterie']].map(([n, v, c]) => (
            <div key={n} className="ligne"><i style={{ background: `var(${c})` }} />{n}<b className="pousse tab">{v}</b></div>
          ))}
        </div>
      )}
      {d?.etroit && !fini && (
        <div className="avenir">
          {avenir(r.blocs, maintenant).filter(({ bloc }) => bloc.debut_ts < d.dom[1]).slice(0, 2).map(({ bloc, enCours }) => (
            <Puce key={bloc.usage + bloc.debut_ts} qualite={enCours ? undefined : 'prevue'} texte={<><i style={{ background: `var(${COULEUR[bloc.usage]})` }} />{bloc.noms[0]} {enCours ? `jusqu’à ${hhmm(bloc.fin_ts)}` : heure(bloc.debut_ts, maintenant)}</>} />
          ))}
        </div>
      )}
    </div>
  );
}

interface Cadre { X: (t: number) => number; S: (v: number) => number; min: { t: number; v: number | null } | null; fin: { t: number; v: number | null } | null | undefined; plancher: number }
/** Nom de la bande, minimum passé, niveau prévu à minuit ; la moins utile s'efface devant une autre. */
function Etiquettes({ d, W, x, base }: { d: Cadre; W: number; x: number; base: number }) {
  const bas = (v: number) => { const y = d.S(v); return y > base - 16 ? y - 7 : y + 16; };
  const xm = d.min ? Math.max(GOUTTIERE + 16, Math.min(W - DROITE - 16, d.X(d.min.t))) : 0, minimum = d.min?.v != null && Math.abs(xm - x) > 40;
  const fin = d.fin?.v != null && W - DROITE - 80 - x > 40 && !(minimum && W - DROITE - 80 - xm < 40);
  return (
    <g fontSize="11.5">
      {!(minimum && xm < GOUTTIERE + 90) && x > GOUTTIERE + 70 && <text x={GOUTTIERE + 6} y={base - 8} fontWeight="600" fill="var(--s-texte)">Batterie</text>}
      {minimum && <text x={xm} y={bas(d.min!.v!)} textAnchor="middle" fontWeight="600" fill="var(--s-texte)">{pourcent(d.min!.v)}</text>}
      {fin && <text x={W - DROITE} y={bas(d.fin!.v!)} textAnchor="end" fill="var(--s-texte-attenue)">{pourcent(d.fin!.v)} à minuit</text>}
    </g>
  );
}
