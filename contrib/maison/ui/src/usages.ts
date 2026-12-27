import type { Usage } from './types';

/** Les cinq usages, dans l'ordre d'empilement ; couleurs vérifiées dans cet ordre (03-systeme-visuel.md § 2). */
export const USAGES: readonly { id: Usage; nom: string; couleur: string; icone: string }[] = [
  { id: 'eau', nom: 'Eau chaude', couleur: '--m-eau', icone: 'droplets' },
  { id: 'clim', nom: 'Climatisation', couleur: '--m-clim', icone: 'snowflake' },
  { id: 'electro', nom: 'Électroménager', couleur: '--m-electro', icone: 'washing-machine' },
  { id: 'froid', nom: 'Froid', couleur: '--m-froid', icone: 'refrigerator' },
  { id: 'autres', nom: 'Autres', couleur: '--m-autres', icone: 'plug' },
];
