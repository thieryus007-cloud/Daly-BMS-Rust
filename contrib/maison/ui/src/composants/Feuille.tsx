import * as Dialogue from '@radix-ui/react-dialog';
import type { ReactNode } from 'react';
import { Icone } from './Icone';

/** Panneau à droite, plein bas sur téléphone. Échap, le fond et la croix la ferment ; le focus revient où il était. */
export function Feuille({ titre, surtitre, large, surFermeture, children }: { titre: string; surtitre?: string; large?: boolean; surFermeture: () => void; children: ReactNode }) {
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) surFermeture(); }}>
      <Dialogue.Portal>
        <Dialogue.Overlay className="voile cote">
          <Dialogue.Content className={large ? 'feuille large' : 'feuille'} aria-describedby={undefined}>
            <div className="ligne">
              <div>{surtitre && <div className="petit att">{surtitre}</div>}<Dialogue.Title className="titre-feuille">{titre}</Dialogue.Title></div>
              <Dialogue.Close className="fermer" aria-label="Fermer"><Icone nom="x" /></Dialogue.Close>
            </div>
            {children}
          </Dialogue.Content>
        </Dialogue.Overlay>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}
