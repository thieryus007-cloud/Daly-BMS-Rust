import type { CSSProperties } from 'react';
import { Icone } from '../../composants/Icone';
import { useVersFeuille } from '../../composants/Tuile';
import { hhmm } from '../../format';
import { Lien } from '../../routes';
import type { LigneJournal } from './calculs';

/** Lignes d'une journée : l'heure, ce qui s'est passé, d'où c'est parti. */
export function Lignes({ liste }: { liste: LigneJournal[] }) {
  const vers = useVersFeuille();
  return (
    <div className="liste journal">
      {liste.map((l) => {
        const dedans = <><span className="petit att tab">{hhmm(l.ts)}</span><span style={{ color: l.couleur ?? 'var(--s-texte-attenue)' } as CSSProperties}><Icone nom={l.icone} /></span><span className="col" style={{ gap: 0 }}><span>{l.texte}</span>{l.par && <span className="petit att">{l.par}</span>}</span></>;
        return l.objet && (l.sorte === 'passages' || l.sorte === 'portes') ? <Lien key={l.id} className="rang" vers={vers(l.objet)}>{dedans}</Lien> : <div key={l.id} className="rang">{dedans}</div>;
      })}
    </div>
  );
}
