import type { CSSProperties, ReactNode } from 'react';
import { Lien } from '../routes';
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

/** Disque, nom, état, puis une marque, une puce ou une action. Le nom est un lien qui couvre toute la tuile ; l'action
 *  est un bouton à part, au-dessus. `pouce` : sur téléphone en deux colonnes, le disque devient ce bouton. */
export function TuileVue({ p, action, bas, pouce, vers }: { p: Presentation; action?: ReactNode; bas?: ReactNode; pouce?: { libelle: string; surAppui: () => void; desactive?: boolean }; vers?: string }) {
  const style = { ...(p.couleur && { '--c': `var(${p.couleur})` }), ...(p.lueur && { '--l': p.lueur }) } as CSSProperties;
  return (
    <div className={`tuile ${p.classes}`.trim()} style={style}>
      <span className="disque"><Icone nom={p.icone} /></span>
      {pouce && <button type="button" className="disque action" aria-label={pouce.libelle} disabled={pouce.desactive} onClick={pouce.surAppui}><Icone nom={p.icone} /></button>}
      <span className="col" style={{ gap: 0 }}>
        {vers ? <Lien vers={vers} className="nom coupe-txt etire" title={p.nom}>{p.nom}</Lien> : <span className="nom coupe-txt" title={p.nom}>{p.nom}</span>}
        <span className="etat coupe-txt" title={p.etat}>{p.etat}</span>
      </span>
      {action ?? (p.puce ? <Puce {...p.puce} /> : p.marque && <span className="att"><Icone nom={p.marque} /></span>)}
      {bas && <div className="bas-tuile">{bas}</div>}
    </div>
  );
}
