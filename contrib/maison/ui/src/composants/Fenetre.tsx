import * as Dialogue from '@radix-ui/react-dialog';
import { useRef } from 'react';

/** Confirmation : elle dit la conséquence, et le focus va sur l'action sans danger. */
export function Fenetre({ titre, texte, action, sinon, danger, surAction, surFermeture }: { titre: string; texte: string; action: string; sinon: string; danger?: boolean; surAction: () => void; surFermeture: () => void }) {
  const sur = useRef<HTMLButtonElement>(null);
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) surFermeture(); }}>
      <Dialogue.Portal>
        <Dialogue.Overlay className="voile devant">
          <Dialogue.Content className="fenetre" role="alertdialog" onOpenAutoFocus={(e) => { e.preventDefault(); sur.current?.focus(); }}>
            <Dialogue.Title className="titre-feuille">{titre}</Dialogue.Title>
            <Dialogue.Description className="att">{texte}</Dialogue.Description>
            <div className="actions"><button className={`btn ${danger ? 'danger' : 'plein'}`} onClick={() => { surAction(); surFermeture(); }}>{action}</button><button ref={sur} className="btn" onClick={surFermeture}>{sinon}</button></div>
          </Dialogue.Content>
        </Dialogue.Overlay>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}
