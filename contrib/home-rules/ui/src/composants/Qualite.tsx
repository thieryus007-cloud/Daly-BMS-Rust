// Qualité d'une valeur du socle (contrat `socle.valeurs/1`) et affichage d'une valeur avec
// son unité ou son libellé.

import { Tag, Tooltip } from 'antd';
import React from 'react';

import { duree, texteValeur } from '../outils';
import type { PointSocle, Qualite, ValeurSocle } from '../types';

export const QUALITES: Record<Qualite, { libelle: string; couleur: string; aide: string }> = {
  mesuree: { libelle: 'mesurée', couleur: 'green', aide: 'valeur mesurée, à jour' },
  estimee: { libelle: 'estimée', couleur: 'blue', aide: 'valeur calculée (moyenne, agrégat), à jour' },
  prevue: { libelle: 'prévue', couleur: 'purple', aide: 'prévision' },
  perimee: { libelle: 'périmée', couleur: 'orange', aide: 'source indisponible, ou valeur trop ancienne' },
  absente: { libelle: 'absente', couleur: 'default', aide: 'aucune valeur reçue (ou moyenne pas encore couverte)' },
};

/** Libellé de la clé, sans le nom de l'appareil (« Lumière Thiery · Marche » → « Marche »). */
export const libelle = (p: PointSocle) => p.nom.split(' · ').slice(1).join(' · ') || p.cle;

export const texteFraicheur = (p: PointSocle) =>
  p.maj === 'sur_changement' ? 'au changement' : `≤ ${duree(p.fraicheur_s)}`;

export const BadgeQualite: React.FC<{ v?: ValeurSocle; p?: PointSocle }> = ({ v, p }) => {
  const q = v?.qualite ?? 'absente';
  const d = QUALITES[q];
  const lignes = [d.aide];
  if (v?.age_s !== undefined) lignes.push(`dernière valeur il y a ${duree(Math.round(v.age_s))}`);
  if (v?.disponible === false) lignes.push('source indisponible');
  if (p)
    lignes.push(
      p.maj === 'sur_changement'
        ? "publiée au changement : l'âge ne compte pas, seule la disponibilité"
        : `périmée au-delà de ${duree(p.fraicheur_s)}`,
    );
  return (
    <Tooltip title={lignes.map((l) => <div key={l}>{l}</div>)}>
      <Tag color={d.couleur} style={{ marginInlineEnd: 0 }}>
        {d.libelle}
      </Tag>
    </Tooltip>
  );
};

const nombre = new Intl.NumberFormat('fr-FR', { maximumFractionDigits: 3 });

/** Valeur lisible : libellé d'énumération, oui/non, nombre avec son unité. */
export function texteValeurPoint(p: PointSocle | undefined, v: unknown): string {
  if (v === undefined || v === null) return '—';
  if (p?.type === 'enum') {
    const e = p.valeurs?.find((x) => x.valeur === v);
    if (e) return `${e.libelle} (${texteValeur(v)})`;
  }
  if (p?.type === 'booleen' && typeof v === 'boolean') return v ? 'oui' : 'non';
  if (typeof v === 'number') return p?.unite ? `${nombre.format(v)} ${p.unite}` : nombre.format(v);
  return texteValeur(v);
}
