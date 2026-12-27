import { useState, type ReactNode } from 'react';

/** La page est servie en http : le presse-papiers moderne n'y existe pas toujours. */
async function copier(texte: string): Promise<boolean> {
  try { await navigator.clipboard.writeText(texte); return true; } catch { /* ancienne méthode */ }
  const t = document.createElement('textarea');
  t.value = texte; t.style.position = 'fixed'; t.style.opacity = '0';
  document.body.append(t); t.select();
  const fait = document.execCommand('copy');
  t.remove();
  return fait;
}

/** Tableau de nombres : première colonne en titre de ligne, le reste aligné à droite ; il défile dans son cadre. */
export function Tableau({ titre, colonnes, lignes, total }: { titre: string; colonnes: string[]; lignes: string[][]; total?: string[] }) {
  const [copie, setCopie] = useState<string | null>(null);
  const tout = () => [colonnes, ...lignes, ...(total ? [total] : [])].map((l) => l.join('\t').replace(/[\u00a0\u202f]/g, ' ')).join('\n');
  const rangee = (l: string[], cle: number | string) => <tr key={cle}>{l.map((c, i) => (i ? <td key={i}>{c}</td> : <th key={i} scope="row">{c}</th>))}</tr>;
  return (
    <div className="col" style={{ gap: 10 }}>
      <div className="cadre-table" tabIndex={0} role="region" aria-label={titre}>
        <table>
          <caption className="hors-vue">{titre}</caption>
          <thead><tr>{colonnes.map((c) => <th key={c} scope="col">{c}</th>)}</tr></thead>
          <tbody>{lignes.map(rangee)}</tbody>
          {total && <tfoot>{rangee(total, 'total')}</tfoot>}
        </table>
      </div>
      <div className="ligne">
        <button className="btn" onClick={() => void copier(tout()).then((ok) => setCopie(ok ? 'Copié.' : 'Copie refusée par le navigateur.'))}>Copier</button>
        <span className="petit att" role="status">{copie}</span>
      </div>
    </div>
  );
}

/** Un graphique et son tableau : c'est le tableau que lisent les lecteurs d'écran. */
export function AvecTableau({ graphique, tableau, legende }: { graphique: ReactNode; tableau: () => ReactNode; legende?: ReactNode }) {
  const [vue, setVue] = useState(false);
  return (
    <div className="col" style={{ gap: 6 }}>
      {vue ? tableau() : graphique}
      <div className="ligne" style={{ flexWrap: 'wrap' }}>{!vue && legende}<button className="lien pousse" onClick={() => setVue(!vue)}>{vue ? 'Voir le graphique' : 'Voir le tableau'}</button></div>
    </div>
  );
}
