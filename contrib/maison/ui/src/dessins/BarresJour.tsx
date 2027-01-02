import { useMemo } from 'react';
import { useTaille } from '../crochets';
import { jourCourt, jourDe, moisCourt, moisDe, nomEntier } from '../dates';
import { energie as kwh, nombre, pourcent } from '../format';
import type { JourEnergie } from '../lecture';
import type { Nombre } from '../types';
import { origines } from '../ecrans/energie/calculs';
import { ORIGINES, SANS_DETAIL, USAGES } from '../usages';
import { encadrer, plafond } from './echelles';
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
/** Écrits sous l'axe : les sept jours d'une semaine, un jour sur cinq d'un mois, les douze mois d'une année (« déc. », ou « D » à l'étroit). */
const axeJours = (t: Teinte, cles: string[], aujourdhui: string, large: boolean) => ({
  type: 'category' as const, data: cles, ...axe(t), axisTick: { show: false, interval: 0 }, // un trait par jour : les trames s'y calent
  axisLabel: { ...axe(t).axisLabel, hideOverlap: false, interval: (i: number) => cles.length <= 12 || i === 0 || (i + 1) % 5 === 0, formatter: (c: string) => (c.length === 7 ? (large ? moisCourt(moisDe(c)!) : moisCourt(moisDe(c)!)[0].toUpperCase()) : c === aujourdhui && cles.length <= 7 ? '{b|auj.}' : cles.length <= 7 && large ? jourCourt(jourDe(c)!) : String(Number(c.slice(8)))), rich: { b: { fontWeight: 650 as const, color: t('--s-texte'), fontSize: 11.5 } } },
});
const absents = (t: Teinte, cles: string[], jours: Jours, aujourdhui: string, ecrit: boolean) => ({
  silent: true, itemStyle: { color: hachures(t) }, label: { show: ecrit, color: t('--s-texte-attenue'), fontSize: 11.5, position: 'inside' as const },
  data: cles.filter((c, i) => !jours[i] && c < aujourdhui).map((c) => [{ name: 'Pas de relevé', xAxis: c }, { xAxis: c }]) as never,
});

/** Un mois incomplet le dit. */
const compte = (j: JourEnergie) => (j.compte && !j.complet ? [{ nom: 'Relevé', valeur: `${j.compte[0]} jours sur ${j.compte[1]}` }] : []);
const graduation = (t: Teinte) => ({ ...axe(t).axisLabel, formatter: (v: number) => nombre(v, Number.isInteger(v) ? 0 : 1) });

/** Usages à empiler : le reste non détaillé seulement s'il y en a. */
export const usagesDe = (jours: Jours): readonly { id: string; nom: string; couleur: string }[] => (jours.some((j) => (val(j, 'sans_detail_kwh') ?? 0) > 0.05) ? [...USAGES, SANS_DETAIL] : USAGES);

/** Production à gauche, consommation empilée à droite, un groupe par jour. */
export function BarresJour({ cles, jours, aujourdhui, surJour, libelle }: { cles: string[]; jours: Jours; aujourdhui: string; surJour: (cle: string) => void; libelle: string }) {
  const [ref, { l }] = useTaille<HTMLDivElement>(), pas = l / cles.length;
  const options = useMemo<Options>(() => (t) => {
    const usages = usagesDe(jours), dernier = jours.map((j) => usages.reduce((d, u, k) => ((val(j, `${u.id}_kwh`) ?? 0) > 0.05 ? k : d), -1)), opacite = (i: number) => (cles[i] === aujourdhui ? 0.62 : 1), etiquette = { show: pas > 62, position: 'top' as const, color: t('--s-texte'), fontSize: 11.5 };
    return {
      ...socle(t), grid: { left: 2, right: 0, top: 26, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, pas > (cles.length === 12 ? 40 : 62)), yAxis: { type: 'value', name: 'kWh', nameTextStyle: { color: t('--s-texte-attenue'), align: 'left', padding: [0, 0, 0, -14], fontSize: 11 }, nameGap: 12, ...axeY(t), axisLabel: graduation(t), max: plafond(jours.flatMap((j) => [val(j, 'pv_kwh'), val(j, 'maison_kwh')]), 4) },
      tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => {
        const i = (p as { dataIndex: number }[])[0].dataIndex, j = jours[i], titre = nomEntier(cles[i]);
        if (!j) return bulle(titre, [{ nom: cles[i] > aujourdhui ? 'À venir' : 'Pas de relevé', valeur: '' }]);
        return bulle(titre, [{ nom: 'Production', valeur: kwh(val(j, 'pv_kwh')), couleur: t('--m-solaire') }, { nom: 'Consommation', valeur: kwh(val(j, 'maison_kwh')) }, ...usages.filter((u) => usages.length === USAGES.length || val(j, `${u.id}_kwh`) !== null).map((u) => ({ nom: u.nom, valeur: kwh(val(j, `${u.id}_kwh`)), couleur: t(u.couleur) })), ...compte(j)]);
      } },
      series: [
        { type: 'bar', name: 'Production', barMaxWidth: 24, barGap: pas > 62 ? '35%' : '12%', barCategoryGap: pas > 62 ? '26%' : '18%', markArea: absents(t, cles, jours, aujourdhui, pas > 90),
          data: jours.map((j, i) => ({ value: val(j, 'pv_kwh'), itemStyle: { color: t('--m-solaire'), opacity: opacite(i), borderRadius: [Math.min(4, pas / 8), Math.min(4, pas / 8), 0, 0] }, label: { ...etiquette, formatter: () => nombre(val(j, 'pv_kwh')) } })) },
        ...usages.map((u, k) => ({
          type: 'bar' as const, name: u.nom, stack: 'maison', barMaxWidth: 24,
          data: jours.map((j, i) => ({ value: val(j, `${u.id}_kwh`), itemStyle: { color: t(u.couleur), opacity: opacite(i), borderColor: t('--s-surface'), borderWidth: pas > 30 ? 1 : 0, borderRadius: dernier[i] === k ? [Math.min(4, pas / 8), Math.min(4, pas / 8), 0, 0] : 0 }, label: { ...etiquette, show: etiquette.show && dernier[i] === k, formatter: () => nombre(val(j, 'maison_kwh')) } })),
        })),
      ],
    };
  }, [cles, jours, aujourdhui, pas]);
  return <div ref={ref}><Graphique options={options} hauteur={260} libelle={libelle} surRang={(i) => { if (jours[i]) surJour(cles[i]); }} /></div>;
}

/** Consommation empilée selon son origine : directe du soleil, par la batterie, réseau s'il a servi. */
export function BarresOrigine({ cles, jours, aujourdhui, libelle }: { cles: string[]; jours: Jours; aujourdhui: string; libelle: string }) {
  const [ref, { l }] = useTaille<HTMLDivElement>(), pas = l / cles.length;
  const options = useMemo<Options>(() => (t) => {
    const parts = jours.map(origines), series = ORIGINES.filter((o) => parts.some((p) => (p?.[o.id] ?? 0) > 0.05)), dernier = parts.map((p) => series.reduce((d, o, k) => ((p?.[o.id] ?? 0) > 0.05 ? k : d), -1));
    return {
      ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, pas > (cles.length === 12 ? 40 : 62)), yAxis: { type: 'value', ...axeY(t), splitNumber: 3, axisLabel: graduation(t), max: plafond(jours.map((j) => val(j, 'maison_kwh')), 4) },
      tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => {
        const i = (p as { dataIndex: number }[])[0].dataIndex, x = parts[i], total = val(jours[i], 'maison_kwh');
        return bulle(nomEntier(cles[i]), x && total ? series.map((o) => ({ nom: o.nom, valeur: `${kwh(x[o.id])}, ${pourcent((100 * x[o.id]) / total)}`, couleur: t(o.couleur) })) : [{ nom: cles[i] > aujourdhui ? 'À venir' : 'Pas de relevé', valeur: '' }]);
      } },
      series: series.map((o, k) => ({
        type: 'bar' as const, name: o.nom, stack: 'origine', barMaxWidth: 24, ...(k === 0 && { markArea: absents(t, cles, jours, aujourdhui, false) }),
        data: parts.map((p, i) => ({ value: p?.[o.id] ?? null, itemStyle: { color: t(o.couleur), opacity: cles[i] === aujourdhui ? 0.62 : 1, borderColor: t('--s-surface'), borderWidth: pas > 20 ? 1 : 0, borderRadius: dernier[i] === k ? [Math.min(4, pas / 6), Math.min(4, pas / 6), 0, 0] : 0 } })),
      })),
    };
  }, [cles, jours, aujourdhui, pas]);
  return <div ref={ref}><Graphique options={options} hauteur={190} libelle={libelle} /></div>;
}

/** Par jour, un trait du plus bas au plus haut (charge, température), repère facultatif. */
export function MinMax({ cles, jours, aujourdhui, min, max, couleur, format, libelle, repere, bornes }: { cles: string[]; jours: Jours; aujourdhui: string; min: string; max: string; couleur: string; format: (v: Nombre) => string; libelle: string; repere?: { v: number; nom: string }; bornes?: [number, number] }) {
  const lus = jours.flatMap((j) => [val(j, min), val(j, max)]), serre = encadrer(lus, 5), large = serre[1] - serre[0] > 25, [bas, haut] = bornes ?? (large ? encadrer(lus, 10) : serre);
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, false), yAxis: { type: 'value', ...axeY(t), axisLabel: graduation(t), min: bas, max: haut, interval: bornes ? (haut - bas) / 4 : large ? 10 : 5 },
    tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => { const i = (p as { dataIndex: number }[])[0].dataIndex, j = jours[i]; return bulle(nomEntier(cles[i]), j ? [{ nom: 'Au plus haut', valeur: format(val(j, max)) }, { nom: 'Au plus bas', valeur: format(val(j, min)) }] : [{ nom: 'Pas de relevé', valeur: '' }]); } },
    // Un support invisible porte le trait : les deux s'additionnent, même sous zéro.
    series: [
      { type: 'bar', stack: 'm', stackStrategy: 'all', barMaxWidth: 12, silent: true, itemStyle: { color: 'transparent' }, data: jours.map((j) => val(j, min)), markArea: absents(t, cles, jours, aujourdhui, false),
        ...(repere && { markLine: { silent: true, symbol: 'none', lineStyle: { color: t('--s-texte-attenue'), type: 'dashed' as const, width: 1.5 }, label: { color: t('--s-texte-attenue'), fontSize: 11.5, position: 'insideEndTop' as const, formatter: repere.nom }, data: [{ yAxis: repere.v }] } }) },
      { type: 'bar', stack: 'm', stackStrategy: 'all', barMaxWidth: 12, barMinHeight: 4, itemStyle: { color: t(couleur), borderRadius: 4 }, data: jours.map((j) => { const a = val(j, min), b = val(j, max); return a === null || b === null ? null : b - a; }) },
    ],
  }), [cles, jours, aujourdhui, min, max, couleur, format, repere, bornes, bas, haut, large]);
  return <Graphique options={options} hauteur={172} libelle={libelle} />;
}

/** Deux valeurs côte à côte par mois : la référence, puis l'essai. */
export function BarresDeux({ cles, jours, series, format, libelle, mini }: { cles: string[]; jours: Jours; series: readonly { cle: string; nom: string; couleur: string }[]; format: (v: Nombre) => string; libelle: string; mini: number }) {
  const [mesurer, { l }] = useTaille<HTMLDivElement>(), large = l > 560;
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, '', large), yAxis: { type: 'value', ...axeY(t), splitNumber: 3, axisLabel: graduation(t), max: plafond(series.flatMap((s) => jours.map((j) => val(j, s.cle))), mini) },
    tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => { const i = (p as { dataIndex: number }[])[0].dataIndex; return bulle(nomEntier(cles[i]), series.map((s) => ({ nom: s.nom, valeur: format(val(jours[i], s.cle)), couleur: t(s.couleur) }))); } },
    series: series.map((s) => ({ type: 'bar', name: s.nom, barMaxWidth: 16, barGap: '15%', itemStyle: { color: t(s.couleur), borderRadius: [4, 4, 0, 0] }, data: jours.map((j) => val(j, s.cle)) })),
  }), [cles, jours, series, format, mini, large]);
  return <div ref={mesurer}><Graphique options={options} hauteur={200} libelle={libelle} /></div>;
}

/** Une valeur par jour ; l'axe monte au moins à `mini`. */
export function Barres({ cles, jours, aujourdhui, cle, couleur, format, libelle, mini, hauteur = 172 }: { cles: string[]; jours: Jours; aujourdhui: string; cle: string; couleur: string; format: (v: Nombre) => string; libelle: string; mini: number; hauteur?: number }) {
  const options = useMemo<Options>(() => (t) => ({
    ...socle(t), grid: { left: 2, right: 0, top: 10, bottom: 0, containLabel: true }, xAxis: axeJours(t, cles, aujourdhui, false), yAxis: { type: 'value', ...axeY(t), splitNumber: 3, axisLabel: graduation(t), max: plafond(jours.map((j) => val(j, cle)), mini) },
    tooltip: { ...socle(t).tooltip, axisPointer: { type: 'shadow', shadowStyle: { color: t('--s-texte'), opacity: 0.05 } }, formatter: (p: unknown) => { const i = (p as { dataIndex: number }[])[0].dataIndex; return bulle(nomEntier(cles[i]), [{ nom: jours[i] ? libelle : 'Pas de relevé', valeur: jours[i] ? format(val(jours[i], cle)) : '' }]); } },
    series: [{ type: 'bar', barMaxWidth: 24, markArea: absents(t, cles, jours, aujourdhui, false), data: jours.map((j, i) => ({ value: val(j, cle), itemStyle: { color: t(couleur), opacity: cles[i] === aujourdhui ? 0.62 : 1, borderRadius: [4, 4, 0, 0] } })) }],
  }), [cles, jours, aujourdhui, cle, couleur, format, libelle, mini]);
  return <Graphique options={options} hauteur={hauteur} libelle={libelle} />;
}
