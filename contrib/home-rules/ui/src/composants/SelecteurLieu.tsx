import { Select } from 'antd';
import React, { useMemo } from 'react';

import type { Lieux } from '../types';

type Props = {
  lieux: Lieux;
  value?: string;
  onChange?: (v: string | undefined) => void;
  /** Proposer aussi les étages (cible « zone » d'une commande : tout un étage). */
  etages?: boolean;
  placeholder?: string;
  size?: 'small' | 'middle';
  style?: React.CSSProperties;
  disabled?: boolean;
};

/** Zones groupées par étage (pièces), puis pièces sans étage, puis extérieurs. */
export const SelecteurLieu: React.FC<Props> = ({ lieux, value, onChange, etages, placeholder, size, style, disabled }) => {
  const options = useMemo(() => {
    const groupes: { label: string; options: { value: string; label: string }[] }[] = [];
    const tries = [...lieux.etages].sort((a, b) => b.niveau - a.niveau);
    if (etages && tries.length) {
      groupes.push({ label: 'Étages entiers', options: tries.map((e) => ({ value: e.id, label: `▤ ${e.nom}` })) });
    }
    for (const e of tries) {
      const z = lieux.zones.filter((x) => x.etage === e.id && x.genre === 'piece');
      if (z.length) groupes.push({ label: e.nom, options: z.map((x) => ({ value: x.id, label: x.nom })) });
    }
    const sans = lieux.zones.filter((x) => !x.etage && x.genre === 'piece');
    if (sans.length) groupes.push({ label: 'Sans étage', options: sans.map((x) => ({ value: x.id, label: x.nom })) });
    const ext = lieux.zones.filter((x) => x.genre === 'exterieur');
    if (ext.length) groupes.push({ label: 'Extérieurs', options: ext.map((x) => ({ value: x.id, label: `🌳 ${x.nom}` })) });
    return groupes;
  }, [lieux, etages]);

  return (
    <Select
      allowClear
      showSearch
      size={size}
      disabled={disabled}
      style={{ minWidth: 180, ...style }}
      placeholder={placeholder ?? 'Aucun lieu'}
      value={value || undefined}
      onChange={(v) => onChange?.(v)}
      options={options}
      optionFilterProp="label"
      popupMatchSelectWidth={false}
      notFoundContent="Aucun lieu : créez étages et pièces dans Appareils › Lieux"
    />
  );
};
