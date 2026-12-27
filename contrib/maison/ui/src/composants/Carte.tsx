import { useId, type CSSProperties, type ReactNode } from 'react';
import { Lien } from '../routes';
import { Barriere } from './Barriere';
import { Icone } from './Icone';

interface Proprietes {
  titre?: ReactNode;
  lien?: { texte: string; vers: string };
  plus?: ReactNode;          // à droite du titre : segments, puce
  ton?: string;              // couleur de la barre de gauche (jeton)
  plate?: boolean;           // sans fond
  classe?: string;
  ordre?: number;            // place dans la colonne unique (tablette, téléphone)
  children: ReactNode;
}

export function Carte({ titre, lien, plus, ton, plate, classe = '', ordre, children }: Proprietes) {
  const id = useId(), style = { ...(ton && { '--c': ton }), ...(ordre !== undefined && { order: ordre }) } as CSSProperties;
  return (
    <section className={`${plate ? '' : 'carte '}${classe}`.trim() || undefined} style={style} aria-labelledby={titre ? id : undefined}>
      {titre && (
        <div className="titre">
          <h2 id={id}>{titre}</h2>
          {plus}
          {lien && <Lien className="lien" vers={lien.vers}>{lien.texte}<Icone nom="chevron-right" /></Lien>}
        </div>
      )}
      <Barriere>{children}</Barriere>
    </section>
  );
}
