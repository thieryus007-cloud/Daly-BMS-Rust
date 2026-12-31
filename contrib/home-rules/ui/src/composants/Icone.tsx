import React from 'react';

import { genre } from '../outils';

/** Icône du socle (crates/socle/interface/icones.svg), la même que dans les autres pages. */
export const Icone: React.FC<{ nom: string }> = ({ nom }) => (
  <svg className="hr-icone" aria-hidden="true">
    <use href={`/socle/icones.svg#${nom}`} />
  </svg>
);

/** Un appareil ou un genre, précédé de l'icône de son genre. */
export const AvecGenre: React.FC<{ g: string; children: React.ReactNode }> = ({ g, children }) => (
  <span className="hr-genre">
    <Icone nom={genre(g).dessin} />
    <span>{children}</span>
  </span>
);
