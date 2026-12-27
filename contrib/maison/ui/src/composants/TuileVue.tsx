import type { CSSProperties, ReactNode } from 'react';
import { Icone } from './Icone';

/** Ce qu'une tuile montre, une fois décidé (04-composants.md § 3). */
export interface Presentation {
  classes: string;           // « lampe marche », « perime », « absent »…
  icone: string;
  nom: string;
  etat: string;
  couleur?: string;          // jeton de `--c`
  lueur?: string;            // triplet RVB de `--l`
  marque?: 'clock-3' | 'cloud-off' | 'lock' | 'triangle-alert';
  puce?: { texte: string; icone?: string; qualite?: 'estimee' | 'prevue' | 'perimee' };
}

export function Puce({ texte, icone, qualite, classe }: { texte: ReactNode; icone?: string; qualite?: 'estimee' | 'prevue' | 'perimee'; classe?: string }) {
  return <span className={`puce${qualite ? ` q-${qualite}` : ''}${classe ? ` ${classe}` : ''}`}>{icone && <Icone nom={icone} />}{texte}</span>;
}

/** Une tuile sans commande : disque, nom, état, puis une marque, une puce ou une action. */
export function TuileVue({ p, action }: { p: Presentation; action?: ReactNode }) {
  const style = { ...(p.couleur && { '--c': `var(${p.couleur})` }), ...(p.lueur && { '--l': p.lueur }) } as CSSProperties;
  return (
    <div className={`tuile ${p.classes}`.trim()} style={style}>
      <span className="disque"><Icone nom={p.icone} /></span>
      <span className="col" style={{ gap: 0 }}>
        <span className="nom coupe-txt" title={p.nom}>{p.nom}</span>
        <span className="etat coupe-txt" title={p.etat}>{p.etat}</span>
      </span>
      {action ?? (p.puce ? <Puce {...p.puce} /> : p.marque && <span className="att"><Icone nom={p.marque} /></span>)}
    </div>
  );
}
