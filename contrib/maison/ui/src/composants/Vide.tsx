import type { ReactNode } from 'react';
import { Icone, type NomIcone } from './Icone';

/** Liste vide ou donnée absente : une phrase, jamais un cadre blanc. */
export function Vide({ icone, texte, action }: { icone?: NomIcone; texte: ReactNode; action?: ReactNode }) {
  return <div className="vide">{icone && <Icone nom={icone} />}<span>{texte}</span>{action}</div>;
}
