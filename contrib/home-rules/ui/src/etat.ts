// Résumé lisible de l'état d'un appareil (liste des appareils, lieux, sélecteurs).

import type { Objet } from './types';

const MODES_CHAUFFE_EAU = ['VACATION', 'HEAT_PUMP', 'TURBO'];
/** Nombre lisible : les valeurs Venus arrivent en flottants longs (57.79999923706055). */
export const n = (x: number) => (Number.isInteger(x) ? String(x) : x.toFixed(Math.abs(x) >= 100 ? 0 : 1));

/** Quelques valeurs parlantes selon le genre. */
export function resumeEtat(o: Objet): string {
  const e = o.etat;
  const p: string[] = [];
  if (o.genre === 'chauffe-eau' && typeof e.mode === 'number') p.push(MODES_CHAUFFE_EAU[e.mode] ?? `mode ${e.mode}`);
  if (o.genre === 'climat' && typeof e.power === 'boolean')
    p.push(e.power ? `marche ${e.mode ?? ''} ${e.preset ?? ''} ${e.target_temp ?? ''} °C`.replace(/\s+/g, ' ') : 'arrêt');
  if (typeof e.soc_pct === 'number') p.push(`SOC ${n(e.soc_pct)} %`);
  if (typeof e.pv_w === 'number') p.push(`${n(e.pv_w)} W PV`);
  if (typeof e.maison_w === 'number') p.push(`maison ${n(e.maison_w)} W`);
  if (typeof e.solaire_w === 'number') p.push(`solaire ${n(e.solaire_w)} W`);
  if (o.genre === 'prise' && typeof e.relais === 'number') p.push(e.relais ? 'marche' : 'arrêt');
  if (typeof e.bridees === 'number' && e.bridees > 0) p.push(`${e.bridees} bridé(s)`);
  if (typeof e.irradiance_wm2 === 'number') p.push(`${n(e.irradiance_wm2)} W/m²`);
  if (typeof e.temp_c === 'number') p.push(`cuve ${n(e.temp_c)} °C`);
  if (typeof e.cible_c === 'number') p.push(`cible ${n(e.cible_c)} °C`);
  if (typeof e.current_temp === 'number') p.push(`unité ${e.current_temp} °C`);
  if (typeof e.temp_piece_c === 'number') p.push(`pièce ${n(e.temp_piece_c)} °C`);
  if (typeof e.on === 'boolean') p.push(e.on ? 'allumé' : 'éteint');
  if (o.genre === 'enceinte' && typeof e.etat === 'string') p.push(`${e.etat}${e.titre ? ` : ${e.titre}` : ''}`, `volume ${e.volume ?? '?'}`);
  if (typeof e.brightness_pct === 'number' && e.on) p.push(`${Math.round(e.brightness_pct)} %`);
  if (typeof e.color_temp_k === 'number' && e.on && e.color_mode === 'ct') p.push(`${Math.round(e.color_temp_k)} K`);
  if (typeof e.power_w === 'number') p.push(`${n(e.power_w)} W`);
  if (typeof e.occupied === 'boolean') p.push(e.occupied ? 'présence' : 'personne');
  if (typeof e.illuminance_lx === 'number') p.push(`${e.illuminance_lx} lx`);
  if (typeof e.contact === 'boolean') p.push(e.contact ? 'fermé' : 'ouvert');
  if (typeof e.temperature_c === 'number') p.push(`${e.temperature_c} °C`);
  else if (typeof e.temperature === 'number') p.push(`${e.temperature} °C`);
  if (typeof e.humidity_pct === 'number') p.push(`${e.humidity_pct} %HR`);
  if (typeof e.battery_pct === 'number') p.push(`batterie ${Math.round(e.battery_pct)} %`);
  else if (typeof e.battery === 'number') p.push(`batterie ${e.battery} %`);
  return p.join(' · ');
}
