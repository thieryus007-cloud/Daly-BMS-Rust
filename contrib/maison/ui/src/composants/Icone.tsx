import {
  Activity, BatteryCharging, BatteryLow, Bell, BellOff, Cctv, Check, CircleAlert, CircleDot, CircleQuestionMark, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Clock3, Cloud, CloudDrizzle, CloudFog, CloudLightning, CloudMoon, CloudOff, CloudRain, CloudSnow, CloudSun, Coffee, CookingPot, Disc3, DoorClosed, Droplet, Download, Droplets, Ellipsis,
  ExternalLink, Fan, Flame, Footprints, Gauge, Hand, House, Info, Layers, Lightbulb, Lock, Minus, Moon, Music2, OctagonAlert, Pause, Monitor, Play, Plug, Plus, Power, Radar, Refrigerator, RefreshCw, RotateCcw, RotateCw, Search, Shield, SkipBack, SkipForward, Smartphone, Snowflake,
  Star, Sun, Thermometer, TriangleAlert, Warehouse, WashingMachine, Wind, Workflow, X, Zap, type LucideIcon,
} from 'lucide-react';

/** Noms lucide utilisés par les écrans et par les documents du service (`icone`). */
const ICONES = {
  activity: Activity, 'battery-charging': BatteryCharging, 'battery-low': BatteryLow, bell: Bell, 'bell-off': BellOff, cctv: Cctv, check: Check, 'circle-alert': CircleAlert, 'circle-dot': CircleDot, 'chevron-down': ChevronDown, 'chevron-up': ChevronUp, monitor: Monitor, star: Star, 'chevron-left': ChevronLeft, 'chevron-right': ChevronRight,
  'clock-3': Clock3, cloud: Cloud, 'cloud-drizzle': CloudDrizzle, 'cloud-fog': CloudFog, 'cloud-lightning': CloudLightning, 'cloud-moon': CloudMoon, 'cloud-off': CloudOff, 'cloud-rain': CloudRain, 'cloud-snow': CloudSnow, 'cloud-sun': CloudSun, coffee: Coffee, 'cooking-pot': CookingPot, 'disc-3': Disc3, 'door-closed': DoorClosed, droplet: Droplet, download: Download, droplets: Droplets, ellipsis: Ellipsis, 'external-link': ExternalLink, fan: Fan,
  flame: Flame, footprints: Footprints, gauge: Gauge, hand: Hand, house: House, info: Info, layers: Layers, lightbulb: Lightbulb, lock: Lock, minus: Minus, moon: Moon, 'music-2': Music2, 'octagon-alert': OctagonAlert,
  pause: Pause, play: Play, plug: Plug, plus: Plus, power: Power, radar: Radar, refrigerator: Refrigerator, 'refresh-cw': RefreshCw, 'rotate-ccw': RotateCcw, 'rotate-cw': RotateCw, search: Search, shield: Shield, 'skip-back': SkipBack, 'skip-forward': SkipForward, smartphone: Smartphone, snowflake: Snowflake, sun: Sun, thermometer: Thermometer, 'triangle-alert': TriangleAlert,
  warehouse: Warehouse, 'washing-machine': WashingMachine, wind: Wind, workflow: Workflow, x: X, zap: Zap,
} satisfies Record<string, LucideIcon>;
export type NomIcone = keyof typeof ICONES;

/** Icône décorative : le texte voisin dit la même chose. */
export function Icone({ nom }: { nom: NomIcone | (string & {}) }) {
  const I = ICONES[nom as NomIcone] ?? CircleQuestionMark;
  return <I className="i" aria-hidden="true" />;
}
