import { useMemo } from 'react';
import { useTaille } from '../crochets';
import { jourCourt, jourDe, jourLong } from '../dates';
import { energie as kwh, nombre } from '../format';
import type { JourEnergie } from '../lecture';
import type { Nombre } from '../types';
import { USAGES } from '../usages';
import { axe, axeY, bulle, Graphique, socle, type Options, type Teinte } from './Graphique';

type Jours = (JourEnergie | undefined)[];
const val = (j: JourEnergie | undefined, k: string): Nombre => j?.valeurs[k] ?? null;

/** Trame d'un jour sans relevé. */
function hachures(t: Teinte) {
  const c = document.createElement('canvas'), x = c.getContext('2d'); c.width = c.height = 8;
  if (!x) return t('--s-bordure');
  x.strokeStyle = t('--s-bordure'); x.lineWidth = 1.5; x.beginPath(); for (const d of [-8, 0, 8]) { x.moveTo(d, 8); x.lineTo(d + 8, 0); } x.stroke();
  return { image: c, repeat: 'repeat' as const };
}
/** Jours écrits sous l'axe : tous pour une semaine, tous les cinq pour un mois. */
const axeJours = (t: Teinte, cles: string[], aujourdhui: string, large: boolean) => ({
  type: 'category' as const, data: cles, ...axe(t), axisTick: { show: false, interval: 0 }, // un trait par jour : les trames s'y calent
  axisLabel: { ...axe(t).axisLabel, hideOverlap: false, interval: (i: number) => cles.length <= 7 || i === 0 || (i + 1) % 5 === 0, formatter: (c: string) => (c === aujourdhui && cles.length <= 7 ? '{b|auj.}' : cles.length <= 7 && large ? jourCourt(jourDe(c)!) : String(Number(c.slice(8)))), rich: { b: { fontWeight: 650 as const, color: t('--s-texte'), fontSize: 11.5 } } },
});
const absents = (t: Teinte, cles: string[], jours: Jours, aujourdhui: string, ecrit: boolean) => ({
  silent: true, itemStyle: { color: hachures(t) }, label: { show: ecrit, color: t('--s-texte-attenue'), fontSize: 11.5, position: 'inside' as const },
  data: cles.filter((c, i) => !jours[i] && c < aujourdhui).map((c) => [{ name: 'Pas de relevé', xAxis: c }, { xAxis: c }]) as never,
});

/** Production à gauche, consommation empilée à droite, un groupe par jour. */
export function BarresJour({ cles, jours, aujourdhui, surJour, libelle }: { cles: string[]; jours: Jours; aujourdhui: string; surJour: (cle: string) => void; libelle: string }) {
  const [ref, { l }] = useTaille<HTMLDivElement>(), pas = l / cles.length;
  const options = useMemo<Options>(() => (t) => {
    const dernier = jours.map((j) => USAGES.reduce((d, u, k) => ((val(j, `${u.id}_kwh`) ?? 0) > 0.05 ? k : d), -1)), opacite = (i: number) => (cles[i] === aujourdhui ? 0.62 : 1), etiquette = { show: pas > 62, position: 'top' as const, color: t('--s-texte'), fontSize: 11.5 };
    return {
      ...socle(t), grid: { left: 2, right: 0, top: 26, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, pas > 62), yAxis: { type: 'value', name: 'kWh', nameTextStyle: { color: t('--s-texte-attenue'), align: 'left', padding: [0, 0, 0, -22], fontSize: 11 }, nameGap: 12, ...axeY(t) },
      tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => {
        const i = (p as { dataIndex: number }[])[0].dataIndex, j = jours[i], titre = jourLong(jourDe(cles[i])!);
        if (!j) return bulle(titre, [{ nom: cles[i] > aujourdhui ? 'À venir' : 'Pas de relevé', valeur: '' }]);
        return bulle(titre, [{ nom: 'Production', valeur: kwh(val(j, 'pv_kwh')), couleur: t('--m-solaire') }, { nom: 'Consommation', valeur: kwh(val(j, 'maison_kwh')) }, ...USAGES.map((u) => ({ nom: u.nom, valeur: kwh(val(j, `${u.id}_kwh`)), couleur: t(u.couleur) }))]);
      } },
      series: [
        { type: 'bar', name: 'Production', barMaxWidth: 24, barGap: '12%', barCategoryGap: pas > 62 ? '34%' : '18%', markArea: absents(t, cles, jours, aujourdhui, pas > 90),
          data: jours.map((j, i) => ({ value: val(j, 'pv_kwh'), itemStyle: { color: t('--m-solaire'), opacity: opacite(i), borderRadius: [Math.min(4, pas / 8), Math.min(4, pas / 8), 0, 0] }, label: { ...etiquette, formatter: () => nombre(val(j, 'pv_kwh')) } })) },
        ...USAGES.map((u, k) => ({
          type: 'bar' as const, name: u.nom, stack: 'maison', barMaxWidth: 24,
          data: jours.map((j, i) => ({ value: val(j, `${u.id}_kwh`), itemStyle: { color: t(u.couleur), opacity: opacite(i), borderColor: t('--s-surface'), borderWidth: pas > 30 ? 1 : 0, borderRadius: dernier[i] === k ? [Math.min(4, pas / 8), Math.min(4, pas / 8), 0, 0] : 0 }, label: { ...etiquette, show: etiquette.show && dernier[i] === k, formatter: () => nombre(val(j, 'maison_kwh')) } })),
        })),
      ],
    };
  }, [cles, jours, aujourdhui, pas]);
  return <div ref={ref}><Graphique options={options} hauteur={260} libelle={libelle} surRang={(i) => { if (jours[i]) surJour(cles[i]); }} /></div>;
}

/** Par jour, un trait du plus bas au plus haut (charge, température), repère facultatif. */
export function MinMax({ cles, jours, aujourdhui, min, max, couleur, format, libelle, repere, bornes }: { cles: string[]; jours: Jours; aujourdhui: string; min: string; max: string; couleur: string; format: (v: Nombre) => string; libelle: string; repere?: { v: number; nom: string }; bornes?: [number, number] }) {
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, false), yAxis: { type: 'value', ...axeY(t), splitNumber: 3, ...(bornes ? { min: bornes[0], max: bornes[1], interval: (bornes[1] - bornes[0]) / 4 } : { scale: true }) },
    tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => { const i = (p as { dataIndex: number }[])[0].dataIndex, j = jours[i]; return bulle(jourLong(jourDe(cles[i])!), j ? [{ nom: 'Au plus haut', valeur: format(val(j, max)) }, { nom: 'Au plus bas', valeur: format(val(j, min)) }] : [{ nom: 'Pas de relevé', valeur: '' }]); } },
    // Un support invisible porte le trait : les deux s'additionnent, même sous zéro.
    series: [
      { type: 'bar', stack: 'm', stackStrategy: 'all', barMaxWidth: 12, silent: true, itemStyle: { color: 'transparent' }, data: jours.map((j) => val(j, min)), markArea: absents(t, cles, jours, aujourdhui, false),
        ...(repere && { markLine: { silent: true, symbol: 'none', lineStyle: { color: t('--s-texte-attenue'), type: 'dashed' as const, width: 1.5 }, label: { color: t('--s-texte-attenue'), fontSize: 11.5, position: 'insideEndTop' as const, formatter: repere.nom }, data: [{ yAxis: repere.v }] } }) },
      { type: 'bar', stack: 'm', stackStrategy: 'all', barMaxWidth: 12, itemStyle: { color: t(couleur), borderRadius: 4 }, data: jours.map((j) => { const a = val(j, min), b = val(j, max); return a === null || b === null ? null : Math.max(b - a, 0.2); }) },
    ],
  }), [cles, jours, aujourdhui, min, max, couleur, format, repere, bornes]);
  return <Graphique options={options} hauteur={172} libelle={libelle} />;
}

/** Une valeur par jour. */
export function Barres({ cles, jours, aujourdhui, cle, couleur, format, libelle, hauteur = 172 }: { cles: string[]; jours: Jours; aujourdhui: string; cle: string; couleur: string; format: (v: Nombre) => string; libelle: string; hauteur?: number }) {
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, false), yAxis: { type: 'value', ...axeY(t), splitNumber: 3 },
    tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => { const i = (p as { dataIndex: number }[])[0].dataIndex; return bulle(jourLong(jourDe(cles[i])!), [{ nom: jours[i] ? libelle : 'Pas de relevé', valeur: jours[i] ? format(val(jours[i], cle)) : '' }]); } },
    series: [{ type: 'bar', barMaxWidth: 24, markArea: absents(t, cles, jours, aujourdhui, false), data: jours.map((j, i) => ({ value: val(j, cle), itemStyle: { color: t(couleur), opacity: cles[i] === aujourdhui ? 0.62 : 1, borderRadius: [4, 4, 0, 0] } })) }],
  }), [cles, jours, aujourdhui, cle, couleur, format, libelle]);
  return <Graphique options={options} hauteur={hauteur} libelle={libelle} />;
}
