/** Un point quelconque en mots, d'après sa définition : partie « Détails techniques » et feuilles simples. */
import { ABSENT, courant, duree, eclairement, energie, irradiance, joindre, nombre, pourcent, puissance, temperature } from '../../format';
import type { PointDef, Valeur } from '../../types';

const OUI_NON: Record<string, [oui: string, non: string]> = {
  on: ['En marche', 'Arrêté'], power: ['En marche', 'Arrêté'], occupied: ['Quelqu’un', 'Personne'], motion: ['Bouge', 'Calme'], relais: ['Fermé', 'Ouvert'], canal1_relais: ['Fermé', 'Ouvert'], canal2_relais: ['Fermé', 'Ouvert'],
  battery_low: ['Faible', 'Bonne'], smoke: ['Détectée', 'Aucune'], co: ['Détecté', 'Aucun'], leak: ['Détectée', 'Aucune'], freeze: ['Détecté', 'Aucun'], testing: ['En cours', 'Non'], device_fault: ['Oui', 'Non'], end_of_life: ['Oui', 'Non'], lecture: ['En lecture', 'En pause'],
};
/** Mots de la passerelle Matter : qualité de l'air, état d'un détecteur. */
const MOTS: Record<string, Record<string, string>> = {
  air_quality: { unknown: 'Inconnue', good: 'Bonne', fair: 'Correcte', moderate: 'Moyenne', poor: 'Mauvaise', very_poor: 'Très mauvaise', extremely_poor: 'Dangereuse' },
  alarm_state: { normal: 'Normal', smoke: 'Fumée', co: 'Monoxyde de carbone', battery: 'Pile faible', testing: 'Essai', fault: 'Panne', end_of_life: 'Fin de vie', interconnect_smoke: 'Fumée, autre détecteur', interconnect_co: 'Monoxyde de carbone, autre détecteur', inoperative: 'Hors service', unknown: 'Inconnu' },
};
const capitale = (t: string) => t.charAt(0).toUpperCase() + t.slice(1);
export function ecrire(p: PointDef, v: Valeur['v'] | undefined): string {
  if (v === null || v === undefined || v === '') return ABSENT;
  if (typeof v === 'boolean') return (OUI_NON[p.cle] ?? ['Oui', 'Non'])[v ? 0 : 1];
  const libelle = p.libelles?.[String(v)];
  if (libelle) return capitale(libelle);
  if (typeof v === 'string') return MOTS[p.cle]?.[v] ?? v;
  const u = p.unite ?? '';
  switch (u) {
    case 'W': return puissance(v);
    case 'kWh': return energie(v);
    case '°C': return temperature(v);
    case '%': return pourcent(v);
    case 'A': return Math.abs(v) < 10 ? joindre([nombre(v, 2), 'A']) : courant(v);
    case 'V': return joindre([nombre(v, v < 10 ? 2 : 1), 'V']);
    case 'lx': return eclairement(v);
    case 'W/m²': return irradiance(v);
    case 's': return duree(v * 1000);
    case 'K': case 'hPa': case 'min': case '°': return joindre([nombre(v), u]);
    default: return joindre([nombre(v, Number.isInteger(v) ? 0 : 1), u]);
  }
}
const NOMS: Record<string, string> = {
  on: 'Marche', brightness_pct: 'Luminosité', color_temp_k: 'Teinte', color_mode: 'Mode de couleur', hue_deg: 'Couleur', saturation_pct: 'Saturation', power_w: 'Puissance', energy_kwh: 'Compteur', current_a: 'Courant', voltage_v: 'Tension', battery_pct: 'Pile',
  smoke: 'Fumée', co: 'Monoxyde de carbone', leak: 'Fuite d’eau', freeze: 'Gel', testing: 'Essai', device_fault: 'Panne', end_of_life: 'À remplacer', co2_ppm: 'CO₂', co_ppm: 'Monoxyde de carbone', pm25_ugm3: 'Particules fines', air_quality: 'Qualité de l’air', alarm_state: 'État du détecteur',
  battery_v: 'Tension de la pile', battery_low: 'Pile', occupied: 'Présence', illuminance_lx: 'Éclairement', temperature_c: 'Température', humidity_pct: 'Humidité', pressure_hpa: 'Pression', motion: 'Mouvement', people: 'Personnes', rssi: 'Signal', relais: 'Disjoncteur', energie_jour_kwh: 'Aujourd’hui',
};
/** Nom d'un point : le nôtre s'il est courant, sinon celui du registre. */
export const nommer = (p: PointDef): string => NOMS[p.cle] ?? capitale(p.nom);
