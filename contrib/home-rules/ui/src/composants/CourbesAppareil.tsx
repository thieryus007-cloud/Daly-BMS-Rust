// Courbes d'un appareil sur une journée, au-dessus de sa chronologie : séries d'historique
// de daly-bms-server (export du socle), une petite carte par unité (jamais deux échelles sur
// un même graphique, trois séries au plus par carte), commandes, décisions et réglages de la
// chronologie en traits verticaux. Un clic dans une carte choisit l'instant à expliquer.

import { Alert, Space, Typography } from 'antd';
import type * as echarts from 'echarts';
import React, { useEffect, useMemo, useState } from 'react';

import { api, ErreurApi } from '../api';
import type { EvenementSocle, ExportSocle } from '../types';
import { Graphique } from './Graphique';

type Serie = ExportSocle['series'][number];

/** Trois premières couleurs de la palette catégorielle, validées ensemble en clair et en sombre. */
const COULEURS = { clair: ['#257de0', '#f47230', '#00b894'], sombre: ['#338ced', '#e76624', '#00a888'] };
const TEXTE_SECONDAIRE = { clair: '#666666', sombre: '#9c9c9c' };
const PAR_CARTE = 3;
const PAS_S = 60;

/** Traits verticaux : un style de trait par genre d'événement, couleur neutre. */
const TRAITS: { type: string; nom: string; trait: 'solid' | 'dashed' | 'dotted' }[] = [
  { type: 'commande', nom: 'commande', trait: 'solid' },
  { type: 'decision', nom: 'décision', trait: 'dashed' },
  { type: 'changement', nom: 'réglage', trait: 'dotted' },
];

const nomCourt = (s: Serie) => s.nom.split(' · ').slice(1).join(' · ') || s.nom;
const heure = (ts: number) => new Date(ts).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });

/** Cartes : séries regroupées par unité (les états sans unité ensemble), dans l'ordre de l'export. */
function cartes(series: Serie[]): { unite: string; series: Serie[] }[] {
  const groupes = new Map<string, Serie[]>();
  for (const s of series) {
    if (!s.valeurs.some(([, v]) => v != null)) continue;
    const u = s.unite || '';
    groupes.set(u, [...(groupes.get(u) ?? []), s]);
  }
  const r: { unite: string; series: Serie[] }[] = [];
  for (const [unite, ss] of groupes) {
    for (let i = 0; i < ss.length; i += PAR_CARTE) r.push({ unite, series: ss.slice(i, i + PAR_CARTE) });
  }
  return r;
}

export const CourbesAppareil: React.FC<{
  appareil: string;
  debut: number;
  fin: number;
  jour: string;
  evenements: EvenementSocle[] | null;
  surInstant: (ts: number) => void;
}> = ({ appareil, debut, fin, jour, evenements, surInstant }) => {
  const [donnees, setDonnees] = useState<ExportSocle | null>(null);
  const [erreur, setErreur] = useState<string>();
  const sombre = document.documentElement.dataset.theme === 'sombre';
  const theme = sombre ? 'sombre' : 'clair';

  useEffect(() => {
    let actif = true;
    setDonnees(null);
    setErreur(undefined);
    api
      .socleExport({ objet: appareil, debut, fin: Math.min(fin, Date.now() + PAS_S * 1000), pas_s: PAS_S })
      .then((r) => actif && setDonnees(r))
      .catch((e) => {
        if (!actif) return;
        // 422 : aucun point de l'appareil n'a d'historique ; rien à tracer.
        if (!(e instanceof ErreurApi && e.statut === 422)) setErreur((e as Error).message);
      });
    return () => {
      actif = false;
    };
  }, [appareil, debut, fin]);

  const liste = useMemo(() => cartes(donnees?.series ?? []), [donnees]);

  const traits = useMemo(() => {
    const t: Record<string, number[]> = {};
    for (const e of evenements ?? []) if (TRAITS.some((x) => x.type === e.type)) (t[e.type] ??= []).push(e.ts);
    return t;
  }, [evenements]);

  if (erreur) return <Alert type="warning" showIcon message={`Courbes indisponibles : ${erreur}`} />;
  if (!donnees || liste.length === 0) return null;

  const option = (c: { unite: string; series: Serie[] }, derniere: boolean): echarts.EChartsOption => {
    const couleurs = COULEURS[theme];
    const gris = TEXTE_SECONDAIRE[theme];
    const etat = c.unite === '';
    const lignes = TRAITS.flatMap((x) =>
      (traits[x.type] ?? []).map((ts) => ({ xAxis: ts, lineStyle: { type: x.trait, color: gris, width: 1, opacity: 0.55 } })),
    );
    return {
      animation: false,
      color: couleurs,
      grid: { left: 52, right: 16, top: 30, bottom: derniere ? 24 : 8 },
      // Unité à gauche, puis le nom de la série seule ou la légende des séries.
      title: {
        text: `${c.unite || 'état'}${c.series.length === 1 ? ` · ${nomCourt(c.series[0])}` : ''}`,
        left: 0,
        top: 2,
        textStyle: { fontSize: 12, fontWeight: 'normal', color: gris },
      },
      legend:
        c.series.length > 1
          ? { top: 0, left: 52 + 8 * (c.unite || 'état').length, itemWidth: 14, textStyle: { color: gris } }
          : undefined,
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'line' },
        valueFormatter: (v) => (v == null ? '—' : `${Number(v).toLocaleString('fr-FR')}${c.unite ? ` ${c.unite}` : ''}`),
      },
      xAxis: {
        type: 'time',
        min: debut,
        max: fin,
        axisLabel: { show: derniere, color: gris, formatter: (v: number) => heure(v) },
        splitLine: { show: false },
      },
      yAxis: {
        type: 'value',
        scale: !etat,
        minInterval: etat ? 1 : undefined,
        axisLabel: { color: gris, formatter: (v: number) => v.toLocaleString('fr-FR') },
        splitLine: { lineStyle: { opacity: 0.25 } },
      },
      series: c.series.map((s, i) => ({
        name: c.series.length > 1 ? nomCourt(s) : s.nom,
        type: 'line',
        showSymbol: false,
        step: etat ? 'end' : undefined,
        connectNulls: false,
        lineStyle: { width: 2 },
        data: s.valeurs,
        markLine: i === 0 && lignes.length ? { silent: true, symbol: 'none', label: { show: false }, data: lignes } : undefined,
      })),
    };
  };

  const lienCsv = `/api/v1/socle/export?format=csv&objet=${encodeURIComponent(appareil)}&jour=${jour}&pas_s=${PAS_S}`;
  return (
    <Space direction="vertical" size={4} style={{ width: '100%' }}>
      {liste.map((c, i) => (
        <div key={`${c.unite}-${i}`}>
          <Graphique
            option={option(c, i === liste.length - 1)}
            hauteur={(c.unite === '' ? 96 : 140) + (i === liste.length - 1 ? 18 : 0)}
            groupe={`courbes-${appareil}`}
            surClic={(x) => surInstant(Math.round(x))}
          />
        </div>
      ))}
      <Typography.Text type="secondary" className="hr-petit">
        Traits verticaux : continu = commande, tirets = décision, pointillés = réglage. Un clic dans une courbe explique
        cet instant. Valeurs au pas de {PAS_S} s (historique de daly-bms-server) :{' '}
        <a href={lienCsv}>tableau CSV</a>.
      </Typography.Text>
      {donnees.erreurs.length > 0 && (
        <Typography.Text type="warning" className="hr-petit">
          {donnees.erreurs.length} série(s) non lue(s) : {donnees.erreurs.map((e) => e.point).join(', ')}
        </Typography.Text>
      )}
    </Space>
  );
};
