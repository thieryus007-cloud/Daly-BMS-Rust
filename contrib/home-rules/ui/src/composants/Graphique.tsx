import * as echarts from 'echarts';
import React, { useEffect, useRef } from 'react';

/** Graphique ECharts (même bibliothèque que le tableau de bord de daly-bms-server). Suit le
 *  thème clair ou sombre de la page et se redimensionne avec son conteneur. */
export const Graphique: React.FC<{ option: echarts.EChartsOption; hauteur?: number; groupe?: string }> = ({
  option,
  hauteur = 320,
  groupe,
}) => {
  const boite = useRef<HTMLDivElement>(null);
  const graphe = useRef<echarts.ECharts | null>(null);
  const sombre = document.documentElement.dataset.theme === 'sombre';

  useEffect(() => {
    if (!boite.current) return;
    const g = echarts.init(boite.current, sombre ? 'dark' : undefined, { renderer: 'canvas' });
    graphe.current = g;
    if (groupe) {
      g.group = groupe;
      echarts.connect(groupe);
    }
    const obs = new ResizeObserver(() => g.resize());
    obs.observe(boite.current);
    return () => {
      obs.disconnect();
      g.dispose();
      graphe.current = null;
    };
  }, [sombre, groupe]);

  useEffect(() => {
    graphe.current?.setOption({ backgroundColor: 'transparent', ...option }, { notMerge: true });
  }, [option, sombre]);

  return <div ref={boite} style={{ width: '100%', height: hauteur }} />;
};
