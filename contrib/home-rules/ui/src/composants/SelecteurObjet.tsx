import { Select, Typography } from 'antd';
import React, { useMemo } from 'react';

import { nomLieu, useCatalogue } from '../contexte';
import { AvecGenre } from './Icone';
import type { Objet } from '../types';

type Props = {
  id?: string;
  value?: string;
  onChange?: (v: string | undefined) => void;
  /** Genres admis (« lampe|prise » ou liste) ; vide = tous. */
  genres?: string[];
  molette?: boolean;
  commandables?: boolean;
  placeholder?: string;
  style?: React.CSSProperties;
  size?: 'small' | 'middle';
  allowClear?: boolean;
  disabled?: boolean;
};

export const libelleObjet = (o: Objet | undefined, id: string): React.ReactNode =>
  o ? <AvecGenre g={o.genre}>{o.nom}</AvecGenre> : `${id} (inconnu)`;

export const SelecteurObjet: React.FC<Props> = ({
  id,
  value,
  onChange,
  genres,
  molette,
  commandables,
  placeholder = 'Choisir un objet',
  style,
  size,
  allowClear = true,
  disabled,
}) => {
  const { objets, lieux } = useCatalogue();
  const options = useMemo(() => {
    const ok = objets.filter(
      (o) =>
        (!genres?.length || genres.some((g) => o.genre === g || o.genres.includes(g))) &&
        (!molette || o.molette) &&
        (!commandables || o.commandable),
    );
    const liste = ok
      .sort((a, b) => a.nom.localeCompare(b.nom, 'fr'))
      .map((o) => ({
        value: o.id,
        recherche: `${o.nom} ${o.id} ${nomLieu(lieux, o.etat.lieu)}`.toLowerCase(),
        label: (
          <span className="hr-option-objet">
            <span>{libelleObjet(o, o.id)}</span>
            <Typography.Text type="secondary" className="hr-petit">
              {o.id}
              {o.etat.lieu ? ` · ${nomLieu(lieux, o.etat.lieu)}` : ''}
              {o.etat.disponible === false ? ' · indisponible' : ''}
            </Typography.Text>
          </span>
        ),
      }));
    if (value && !liste.some((o) => o.value === value)) {
      liste.unshift({ value, recherche: value, label: <span>{value} (absent du catalogue)</span> });
    }
    return liste;
  }, [objets, lieux, genres, molette, commandables, value]);

  return (
    <Select
      id={id}
      showSearch
      allowClear={allowClear}
      disabled={disabled}
      size={size}
      style={{ minWidth: 220, ...style }}
      placeholder={placeholder}
      value={value || undefined}
      onChange={(v) => onChange?.(v)}
      options={options}
      optionLabelProp="label"
      filterOption={(saisie, o) => (o as any)?.recherche?.includes(saisie.toLowerCase())}
      popupMatchSelectWidth={false}
    />
  );
};
