import type { CSSProperties, ReactNode } from 'react';
import type { Paire } from '../format';
import { Vers } from './Vers';

/** Barre horizontale, repère facultatif ; jamais ronde. */
export function Jauge({ valeur, max = 100, repere, libelle, classe = '' }: { valeur: number; max?: number; repere?: number; libelle: string; classe?: string }) {
  const p = (x: number) => `${Math.max(0, Math.min(100, (100 * x) / (max || 1))).toFixed(1)}%`;
  return (
    <div className={`jauge ${classe}`.trim()} role="meter" aria-label={libelle} aria-valuenow={Math.round(valeur)} aria-valuemin={0} aria-valuemax={Math.round(max)} style={{ '--p': p(valeur), ...(repere !== undefined && { '--r': p(repere) }) } as CSSProperties}>
      <i />{repere !== undefined && <b />}
    </div>
  );
}

/** Bloc de l'Accueil : nom, grand nombre, une ligne, jauge facultative. */
export function Chiffre({ nom, couleur, valeur, sous, jauge, vers, classe = '' }: { nom: string; couleur?: string; valeur: Paire; sous: ReactNode; jauge?: ReactNode; vers?: string; classe?: string }) {
  return (
    <Vers vers={vers} className={`chiffre ${classe}`.trim()} style={{ ...(couleur && { '--c': `var(${couleur})` }) } as CSSProperties}>
      <div className="nom">{couleur && <i className="cle" />}{nom}</div>
      <div className="val tab">{valeur[0]}{valeur[1] && <small>{valeur[1]}</small>}</div>
      <div className="petit att">{sous}</div>
      {jauge}
    </Vers>
  );
}
