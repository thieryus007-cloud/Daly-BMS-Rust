import { useMemo, type CSSProperties } from 'react';
import { AvecTableau, Tableau } from '../composants/Tableau';
import { Vide } from '../composants/Vide';
import { Silhouette } from '../composants/Silhouette';
import { useHistorique } from '../crochets';
import { jourCourt } from '../dates';
import { ABSENT, heure, hhmm, minuit } from '../format';
import type { Nombre } from '../types';
import { axe, axeY, bulle, Graphique, socle, type Options } from './Graphique';

export interface Trace { nom: string; couleur: string; valeurs: [ts: number, v: Nombre][]; pointille?: boolean; aire?: boolean }
interface Cadre {
  hauteur?: number; de: number; a: number;
  format: (v: Nombre) => string;     // bulle et tableau
  axeY?: (v: number) => string;      // graduations
  libre?: boolean;                   // l'axe ne part pas de 0 (température, charge)
  max?: number;
  fond?: { de: number; a: number; nom: string }[]; reperes?: { v: number; nom: string }[];
}

/** Courbes dans le temps, une couleur par trace ; un trou reste un trou. */
export function Courbes({ traces, libelle, hauteur = 172, de, a, format, axeY: graduation, libre, max, fond, reperes }: Cadre & { traces: Trace[]; libelle: string }) {
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t),
    xAxis: { type: 'time', min: de, max: a, ...axe(t), axisLabel: { ...axe(t).axisLabel, formatter: (v: number) => (new Date(v).getHours() || new Date(v).getMinutes() ? (a - de > 36 * 3600000 ? '' : `${new Date(v).getHours()} h`) : a - de > 36 * 3600000 ? jourCourt(v) : v === minuit(a) && v > de ? '0 h' : `${new Date(v).getHours()} h`) }, ...(a - de > 36 * 3600000 && { minInterval: 86400000 }) },
    // Un repère reste dans le cadre, et un degré au-dessus laisse place à son nom.
    yAxis: { type: 'value', scale: libre, max, ...(reperes?.length && { min: (v: { min: number }) => Math.floor(Math.min(v.min, ...reperes.map((r) => r.v))), max: (v: { max: number }) => Math.ceil(Math.max(v.max, ...reperes.map((r) => r.v)) + 1) }), ...axeY(t), axisLabel: { ...axe(t).axisLabel, formatter: graduation ?? ((v: number) => String(v)) } },
    tooltip: { ...socle(t).tooltip, formatter: (p: unknown) => {
      const l = (Array.isArray(p) ? p : [p]) as { seriesName: string; value: [number, Nombre] }[];
      return bulle(heure(l[0].value[0], Date.now()), l.map((x) => ({ nom: x.seriesName, valeur: format(x.value[1]), couleur: t(traces.find((y) => y.nom === x.seriesName)?.couleur ?? '--s-texte') })));
    } },
    // La page doit pouvoir défiler : la molette ne zoome qu'avec Ctrl.
    dataZoom: [{ type: 'inside', zoomOnMouseWheel: 'ctrl', moveOnMouseMove: 'shift', moveOnMouseWheel: false, preventDefaultMouseMove: false, filterMode: 'none' }],
    series: traces.map((x, i) => ({
      name: x.nom, type: 'line' as const, data: x.valeurs, showSymbol: false, sampling: 'lttb' as const, connectNulls: false, color: t(x.couleur), lineStyle: { width: 2, type: x.pointille ? ('dotted' as const) : ('solid' as const) },
      ...(x.aire && { areaStyle: { opacity: 0.2 } }),
      ...(i === 0 && fond?.length && { markArea: { silent: true, itemStyle: { color: t('--m-chaud'), opacity: 0.12 }, label: { color: t('--s-texte-attenue'), position: 'insideTopLeft' as const }, data: fond.map((f) => [{ name: f.nom, xAxis: f.de }, { xAxis: f.a }]) as never } }),
      ...(i === 0 && reperes?.length && { markLine: { silent: true, symbol: 'none', lineStyle: { color: t('--s-texte-attenue'), type: 'dashed' as const, width: 1.5 }, label: { color: t('--s-texte-attenue'), fontSize: 11.5, position: 'insideEndTop' as const, formatter: '{b}' }, data: reperes.map((r) => ({ name: r.nom, yAxis: r.v })) } }),
    })),
  }), [traces, de, a, format, graduation, libre, max, fond, reperes]);
  const tableau = () => {
    const instants = [...new Set(traces.flatMap((x) => x.valeurs.map((v) => v[0])))].sort((x, y) => x - y), pas = Math.ceil(instants.length / 96), lus = traces.map((x) => new Map(x.valeurs));
    return <Tableau titre={libelle} colonnes={['Heure', ...traces.map((x) => x.nom)]} lignes={instants.filter((_, i) => i % pas === 0).map((t) => [a - de > 24 * 3600000 ? `${jourCourt(t)} ${hhmm(t)}` : hhmm(t), ...lus.map((m) => { const v = m.get(t); return v === null || v === undefined ? ABSENT : format(v); })])} />;
  };
  return <AvecTableau graphique={<Graphique options={options} hauteur={hauteur} libelle={libelle} />} tableau={tableau}
    legende={traces.length > 1 && <div className="legende">{traces.map((x) => <span key={x.nom}><i className={x.pointille ? 'pt' : undefined} style={{ '--c': `var(${x.couleur})` } as CSSProperties} />{x.nom}</span>)}</div>} />;
}

/** Derniers `heures` d'un à six points, lus dans l'historique. */
export function Courbe({ points, heures, libelle, ...reste }: Omit<Cadre, 'de' | 'a'> & { points: { point: string; nom: string; couleur: string; aire?: boolean }[]; heures: number; libelle: string }) {
  const { donnees: d, erreur } = useHistorique(points.map((p) => p.point), heures);
  const traces = useMemo(() => (d ? points.map((p) => ({ nom: p.nom, couleur: p.couleur, aire: p.aire, valeurs: (d.series.find((s) => s.point === p.point)?.valeurs ?? []) as [number, Nombre][] })) : []), [d, JSON.stringify(points)]);
  const h = reste.hauteur ?? 172;
  if (!d) return erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={h + 34} />;
  if (!traces.some((t) => t.valeurs.some((v) => v[1] !== null))) return <Vide texte="Pas de courbe sur cette période." />;
  // Un changement de durée garde l'ancienne courbe à l'écran jusqu'à la nouvelle.
  return <Courbes {...reste} traces={traces} libelle={libelle} de={d.debut} a={d.fin} />;
}
