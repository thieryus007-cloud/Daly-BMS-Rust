import type { ReactNode } from 'react';
import { Alerte } from './Alerte';
import { BoutonTheme } from './BoutonTheme';

/** Un seul par écran : il porte le `h1`. */
export function Entete({ titre, phrase, droite, surtitre }: { titre: ReactNode; phrase?: ReactNode; droite?: ReactNode; surtitre?: ReactNode }) {
  return (
    <>
    <header className="entete">
      <div>
        {surtitre && <div className="petit att">{surtitre}</div>}
        <h1>{titre}</h1>
        {phrase && <p>{phrase}</p>}
      </div>
      {droite}
      <BoutonTheme classe="theme-tel tel-seul" />
    </header>
    <Alerte />
    </>
  );
}
