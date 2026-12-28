import * as Dialogue from '@radix-ui/react-dialog';
import { useRef, type PointerEvent, type ReactNode } from 'react';
import { Icone } from './Icone';

const FERME_PX = 90;
interface Proprietes { titre: string; surtitre?: string; sous?: ReactNode; icone?: string; lueur?: string; large?: boolean; surFermeture: () => void; children: ReactNode }

/** Panneau à droite, plein bas sur téléphone. Échap, le fond, la croix et, au doigt, un geste vers le bas sur l'en-tête
 *  la ferment ; le focus revient où il était. */
export function Feuille({ titre, surtitre, sous, icone, lueur, large, surFermeture, children }: Proprietes) {
  const ref = useRef<HTMLDivElement>(null), depart = useRef<number | null>(null);
  const tirer = (y: number) => { if (ref.current) ref.current.style.transform = y ? `translateY(${y}px)` : ''; };
  const bas = (e: PointerEvent<HTMLDivElement>) => { if (e.pointerType !== 'touch' || window.innerWidth >= 768 || (e.target as Element).closest('button')) return; depart.current = e.clientY; e.currentTarget.setPointerCapture(e.pointerId); };
  const bouge = (e: PointerEvent) => { if (depart.current !== null) tirer(Math.max(0, e.clientY - depart.current)); };
  const lacher = (e: PointerEvent) => { if (depart.current === null) return; const d = e.clientY - depart.current; depart.current = null; if (d > FERME_PX) surFermeture(); else tirer(0); };
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) surFermeture(); }}>
      <Dialogue.Portal>
        <Dialogue.Overlay className="voile cote">
          <Dialogue.Content ref={ref} className={large ? 'feuille large' : 'feuille'} aria-describedby={undefined}>
            <div className="tete" onPointerDown={bas} onPointerMove={bouge} onPointerUp={lacher} onPointerCancel={() => { depart.current = null; tirer(0); }}>
              <div className="ligne">
                {icone && <span className={lueur ? 'disque-l lueur' : 'disque-l'} style={lueur ? { background: lueur } : undefined}><Icone nom={icone} /></span>}
                <div style={{ minWidth: 0 }}>{surtitre && <div className="petit att">{surtitre}</div>}<Dialogue.Title className="titre-feuille">{titre}</Dialogue.Title>{sous && <div className="petit att">{sous}</div>}</div>
                <Dialogue.Close className="fermer" aria-label="Fermer"><Icone nom="x" /></Dialogue.Close>
              </div>
            </div>
            {children}
          </Dialogue.Content>
        </Dialogue.Overlay>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}
