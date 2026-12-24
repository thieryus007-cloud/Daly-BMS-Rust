// Blocs d'affichage et de commande (bibliothèque `santuario`, catégorie `ui`) : réglages
// par défaut et consignes. Le réglage d'un bloc est enregistré dans `editor.widget` du
// programme (hors empreinte : le modifier ne recharge pas le programme) ; la valeur d'une
// commande (`config.value`) est sa consigne de départ.
import type { BlockDesc } from './logic-mesh';
import type { Widget } from './Block';
import { AFFICHAGES, COMMANDES } from './Catalogue';

const DEFAUTS: Record<string, Record<string, unknown>> = {
  Display: { label: '', unit: '' },
  Label: {},
  Led: { label: '', color: '#3ecf6b' },
  Gauge: { min: 0, max: 100, unit: '' },
  Bar: { min: 0, max: 100, label: '' },
  Chart: { min: '', max: '', duree_h: 6 },
  MultiChart: { series: ['', '', '', ''], min: '', max: '', duree_h: 6 },
  Slider: { value: 0, min: 0, max: 100, step: 1, unit: '' },
  Input: { value: '' },
  Checkbox: { value: false, label: '' },
  Button: { label: 'Appuyer' },
  ComboBox: { value: '', items: '' },
  Table: { value: {} },
};

export function estAffichage(d: Pick<BlockDesc, 'lib' | 'name'>): boolean {
  return d.lib === 'santuario' && AFFICHAGES.includes(d.name);
}

export function estCommande(d: Pick<BlockDesc, 'lib' | 'name'>): boolean {
  return d.lib === 'santuario' && COMMANDES.includes(d.name);
}

/** Réglage d'un nouveau bloc d'affichage ou de commande ; `undefined` pour les autres blocs. */
export function widgetParDefaut(d: Pick<BlockDesc, 'lib' | 'name'>): Widget | undefined {
  if (!estAffichage(d) && !estCommande(d)) return undefined;
  return { kind: d.name, config: structuredClone(DEFAUTS[d.name] ?? {}) };
}

/** Champs de réglage proposés par bloc : clé de `config` → libellé et genre. */
export const REGLAGES: Record<string, [string, string, 'texte' | 'nombre' | 'couleur'][]> = {
  Display: [['label', 'Libellé', 'texte'], ['unit', 'Unité', 'texte']],
  Led: [['label', 'Libellé', 'texte'], ['color', 'Couleur', 'couleur']],
  Gauge: [['min', 'Minimum', 'nombre'], ['max', 'Maximum', 'nombre'], ['unit', 'Unité', 'texte']],
  Bar: [['min', 'Minimum', 'nombre'], ['max', 'Maximum', 'nombre'], ['label', 'Libellé', 'texte']],
  Chart: [
    ['min', 'Minimum (vide : automatique)', 'nombre'],
    ['max', 'Maximum (vide : automatique)', 'nombre'],
    ['duree_h', 'Durée affichée (h, 24 au plus)', 'nombre'],
  ],
  MultiChart: [
    ['min', 'Minimum (vide : automatique)', 'nombre'],
    ['max', 'Maximum (vide : automatique)', 'nombre'],
    ['duree_h', 'Durée affichée (h, 24 au plus)', 'nombre'],
  ],
  Slider: [['min', 'Minimum', 'nombre'], ['max', 'Maximum', 'nombre'], ['step', 'Pas', 'nombre'], ['unit', 'Unité', 'texte']],
  Checkbox: [['label', 'Libellé', 'texte']],
  Button: [['label', 'Libellé', 'texte']],
  ComboBox: [['items', 'Choix (séparés par des virgules)', 'texte']],
};

/** Nombre d'une valeur venue du service (nombre JSON ou nombre Haystack `{val}`). */
export function nombreDe(v: unknown): number | null {
  if (typeof v === 'number') return Number.isFinite(v) ? v : null;
  if (typeof v === 'boolean') return v ? 1 : 0;
  if (v && typeof v === 'object' && 'val' in v && typeof (v as { val: unknown }).val === 'number') {
    return (v as { val: number }).val;
  }
  if (typeof v === 'string' && v.trim() !== '' && !Number.isNaN(Number(v))) return Number(v);
  return null;
}

export function vraiDe(v: unknown): boolean {
  if (typeof v === 'boolean') return v;
  const n = nombreDe(v);
  return n != null && n !== 0;
}
