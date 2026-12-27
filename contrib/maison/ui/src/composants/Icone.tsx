import {
  Activity, BatteryCharging, BatteryLow, Bell, BellOff, CircleAlert, CircleDot, CircleQuestionMark, ChevronLeft, ChevronRight, Clock3, CloudOff, Coffee, Disc3, DoorClosed, Droplet, Download, Droplets, Ellipsis,
  ExternalLink, Fan, Flame, Footprints, Gauge, Hand, House, Info, Layers, Lightbulb, Lock, Moon, Music2, OctagonAlert, Pause, Play, Plug, Power, Refrigerator, RefreshCw, Shield, Snowflake,
  Sun, Thermometer, TriangleAlert, Warehouse, WashingMachine, Wind, Workflow, X, Zap, type LucideIcon,
} from 'lucide-react';

/** Noms lucide utilisés par les écrans et par les documents du service (`icone`). */
const ICONES = {
  activity: Activity, 'battery-charging': BatteryCharging, 'battery-low': BatteryLow, bell: Bell, 'bell-off': BellOff, 'circle-alert': CircleAlert, 'circle-dot': CircleDot, 'chevron-left': ChevronLeft, 'chevron-right': ChevronRight,
  'clock-3': Clock3, 'cloud-off': CloudOff, coffee: Coffee, 'disc-3': Disc3, 'door-closed': DoorClosed, droplet: Droplet, download: Download, droplets: Droplets, ellipsis: Ellipsis, 'external-link': ExternalLink, fan: Fan,
  flame: Flame, footprints: Footprints, gauge: Gauge, hand: Hand, house: House, info: Info, layers: Layers, lightbulb: Lightbulb, lock: Lock, moon: Moon, 'music-2': Music2, 'octagon-alert': OctagonAlert,
  pause: Pause, play: Play, plug: Plug, power: Power, refrigerator: Refrigerator, 'refresh-cw': RefreshCw, shield: Shield, snowflake: Snowflake, sun: Sun, thermometer: Thermometer, 'triangle-alert': TriangleAlert,
  warehouse: Warehouse, 'washing-machine': WashingMachine, wind: Wind, workflow: Workflow, x: X, zap: Zap,
} satisfies Record<string, LucideIcon>;
export type NomIcone = keyof typeof ICONES;

/** Icône décorative : le texte voisin dit la même chose. */
export function Icone({ nom }: { nom: NomIcone | (string & {}) }) {
  const I = ICONES[nom as NomIcone] ?? CircleQuestionMark;
  return <I className="i" aria-hidden="true" />;
}
