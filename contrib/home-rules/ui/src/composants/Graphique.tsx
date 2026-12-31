import * as echarts from 'echarts';
import React, { useEffect, useRef } from 'react';

import { jeton, useSombre } from '../theme';

/** Graphique ECharts (même bibliothèque que le tableau de bord de daly-bms-server). Suit le
 *  thème clair ou sombre de la page et se redimensionne avec son conteneur. `surClic` reçoit
 *  l'abscisse d'un clic dans la zone de tracé. */
export const Graphique: React.FC<{
  option: echarts.EChartsOption;
  hauteur?: number;
  groupe?: string;
  surClic?: (x: number) => void;
}> = ({ option, hauteur = 320, groupe, surClic }) => {
  const boite = useRef<HTMLDivElement>(null);
  const graphe = useRef<echarts.ECharts | null>(null);
  const clic = useRef(surClic);
  clic.current = surClic;
  const sombre = useSombre();

  useEffect(() => {
    if (!boite.current) return;
    const g = echarts.init(boite.current, sombre ? 'dark' : undefined, { renderer: 'canvas' });
    graphe.current = g;
    if (groupe) {
      g.group = groupe;
      echarts.connect(groupe);
    }
    g.getZr().on('click', (ev) => {
      const p = [ev.offsetX, ev.offsetY];
      if (!clic.current || !g.containPixel({ gridIndex: 0 }, p)) return;
      const v = g.convertFromPixel({ gridIndex: 0 }, p) as number[];
      if (Array.isArray(v) && Number.isFinite(v[0])) clic.current(v[0]);
    });
    const obs = new ResizeObserver(() => g.resize());
    obs.observe(boite.current);
    return () => {
      obs.disconnect();
      g.dispose();
      graphe.current = null;
    };
  }, [sombre, groupe]);

  useEffect(() => {
    graphe.current?.setOption({ backgroundColor: 'transparent', textStyle: { fontFamily: jeton('--s-police') }, ...option }, { notMerge: true });
  }, [option, sombre]);

  return <div ref={boite} style={{ width: '100%', height: hauteur }} />;
};
