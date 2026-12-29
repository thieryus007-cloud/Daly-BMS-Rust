import type { Usage } from './types';

/** Les cinq usages, dans l'ordre d'empilement ; couleurs vérifiées dans cet ordre (03-systeme-visuel.md § 2). */
export const USAGES: readonly { id: Usage; nom: string; couleur: string; icone: string }[] = [
  { id: 'eau', nom: 'Eau chaude', couleur: '--m-eau', icone: 'droplets' },
  { id: 'clim', nom: 'Climatisation', couleur: '--m-clim', icone: 'snowflake' },
  { id: 'electro', nom: 'Électroménager', couleur: '--m-electro', icone: 'washing-machine' },
  { id: 'froid', nom: 'Froid', couleur: '--m-froid', icone: 'refrigerator' },
  { id: 'autres', nom: 'Autres', couleur: '--m-autres', icone: 'plug' },
];
/** Reste de la consommation des jours d'avant le 22/12/2026, dont seuls l'eau chaude et la climatisation ont une mesure. */
export const SANS_DETAIL = { id: 'sans_detail', nom: 'Non détaillé', couleur: '--m-maison' } as const;

/** D'où vient la consommation, dans l'ordre d'empilement. */
export type Origine = 'soleil' | 'batterie' | 'reseau';
export const ORIGINES: readonly { id: Origine; nom: string; couleur: string }[] = [
  { id: 'soleil', nom: 'Direct du soleil', couleur: '--m-solaire' },
  { id: 'batterie', nom: 'Par la batterie', couleur: '--m-batterie' },
  { id: 'reseau', nom: 'Réseau', couleur: '--m-reseau' },
];
