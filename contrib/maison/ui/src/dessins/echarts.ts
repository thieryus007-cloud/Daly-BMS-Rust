/** ECharts, chargé à la demande par `Graphique` : l'Accueil ne le télécharge jamais. Rien d'autre ne l'importe. */
import { BarChart, LineChart } from 'echarts/charts';
import { AriaComponent, DataZoomComponent, GridComponent, MarkAreaComponent, MarkLineComponent, TooltipComponent } from 'echarts/components';
import { init, use } from 'echarts/core';
import { CanvasRenderer } from 'echarts/renderers';

use([LineChart, BarChart, GridComponent, TooltipComponent, MarkAreaComponent, MarkLineComponent, DataZoomComponent, AriaComponent, CanvasRenderer]);
/** La police d'abord : mesurés avec une autre, les nombres de l'axe seraient rognés. */
export async function creer(el: HTMLElement) {
  await document.fonts.load('12px "Socle Inter"').catch(() => { /* police de secours */ });
  return init(el, null, { renderer: 'canvas' });
}
