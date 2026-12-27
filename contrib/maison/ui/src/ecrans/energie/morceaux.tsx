import type { ReactNode } from 'react';
import { Jauge } from '../../composants/Chiffre';
import { Icone } from '../../composants/Icone';
import { pourcent } from '../../format';

/** « Production — 27,8 kWh » */
export const Paires = ({ liste }: { liste: (readonly [nom: string, valeur: ReactNode] | null)[] }) => (
  <div className="liste">{liste.map((x) => x && <div key={x[0]} className="rang paire"><span>{x[0]}</span><span className="fort tab">{x[1]}</span></div>)}</div>
);
export const Ligne = ({ icone, titre, texte }: { icone: string; titre: string; texte: string }) => (
  <div className="rang"><Icone nom={icone} /><span className="col" style={{ gap: 0 }}><span className="fort">{titre}</span>{texte && <span className="petit att">{texte}</span>}</span></div>
);
export const Charge = ({ pct, reserve, nom }: { pct: number | null; reserve?: number; nom: string }) => (
  <div className="jauge-c">{pct !== null && <Jauge classe="large" valeur={pct} repere={reserve} libelle={`Charge ${nom}, ${pourcent(pct)}`} />}</div>
);
