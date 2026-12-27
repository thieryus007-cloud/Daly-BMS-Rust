import type { EChartsOption } from 'echarts';
import type { EChartsType } from 'echarts/core';
import { useEffect, useRef, useState } from 'react';

/** Couleur d'un jeton CSS (« --m-solaire ») dans le thème affiché. */
export type Teinte = (jeton: string) => string;
export type Options = (teinte: Teinte) => EChartsOption;
const teinte: Teinte = (j) => getComputedStyle(document.documentElement).getPropertyValue(j).trim();

/** Bulle commune : un titre, puis une ligne par série. Bâtie en éléments, jamais en texte HTML. */
export function bulle(titre: string, lignes: { nom: string; valeur: string; couleur?: string }[]): HTMLElement {
  const el = (n: string, classe: string, texte = '') => { const e = document.createElement(n); e.className = classe; e.textContent = texte; return e; };
  const boite = el('div', 'bulle-g'); boite.append(el('b', 'tab', titre));
  for (const l of lignes) { const r = el('div', 'ligne'), i = el('i', ''); i.style.background = l.couleur ?? 'transparent'; r.append(i, el('span', '', l.nom), el('b', 'pousse tab', l.valeur)); boite.append(r); }
  return boite;
}
/** Réglages communs (04-composants.md § 7). */
export const socle = (t: Teinte): EChartsOption => ({
  animation: false, textStyle: { fontFamily: '"Socle Inter", system-ui, sans-serif', color: t('--s-texte') }, grid: { left: 2, right: 8, top: 14, bottom: 0, containLabel: true },
  tooltip: { trigger: 'axis', confine: true, backgroundColor: t('--s-surface'), borderColor: t('--s-bordure'), padding: [10, 12], textStyle: { color: t('--s-texte'), fontSize: 13 }, axisPointer: { type: 'line', lineStyle: { color: t('--s-texte-attenue'), type: 'dashed' } } },
});
export const axe = (t: Teinte) => ({ axisLine: { show: false }, axisTick: { show: false }, axisLabel: { color: t('--s-texte-attenue'), fontSize: 11.5, hideOverlap: true }, splitLine: { show: false } });
export const axeY = (t: Teinte) => ({ ...axe(t), splitNumber: 4, splitLine: { show: true, lineStyle: { color: t('--s-bordure') } } });

/** Un graphique ECharts à la taille de sa carte, refait au changement de thème. `surRang` : appui sur une colonne. */
export function Graphique({ options, hauteur, libelle, surRang }: { options: Options; hauteur: number; libelle: string; surRang?: (i: number) => void }) {
  const ref = useRef<HTMLDivElement>(null), g = useRef<EChartsType | null>(null), dernier = useRef({ options, surRang }), [etat, setEtat] = useState<'attente' | 'pret' | 'panne'>('attente');
  dernier.current = { options, surRang };
  useEffect(() => {
    let vivant = true;
    const el = ref.current!, dessiner = () => g.current?.setOption(dernier.current.options(teinte), { notMerge: true });
    const taille = new ResizeObserver(() => g.current?.resize()), theme = new MutationObserver(dessiner);
    import('./echarts').then(({ creer }) => creer(el)).then((cree) => {
      if (!vivant) { cree.dispose(); return; }
      g.current = cree; dessiner(); setEtat('pret');
      g.current.getZr().on('click', (e) => { const p = [e.offsetX, e.offsetY], f = dernier.current.surRang; if (f && g.current!.containPixel('grid', p)) f(g.current!.convertFromPixel({ gridIndex: 0 }, p)[0]); });
      taille.observe(el); theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    }).catch(() => { if (vivant) setEtat('panne'); });
    return () => { vivant = false; taille.disconnect(); theme.disconnect(); g.current?.dispose(); g.current = null; };
  }, []);
  useEffect(() => { g.current?.setOption(options(teinte), { notMerge: true }); }, [options]);
  return (
    <div className="graphique" data-dessin="graphique" data-etat={etat} style={{ height: hauteur }}>
      <div ref={ref} role="img" aria-label={libelle} className={surRang ? 'appui' : undefined} />
      {etat === 'panne' && <div className="vide" role="alert">Le graphique n’a pas pu se charger. Rechargez la page.</div>}
    </div>
  );
}
