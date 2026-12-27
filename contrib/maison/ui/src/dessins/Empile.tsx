import type { CSSProperties } from 'react';

/** Une barre en parts ; la liste voisine sert de légende et donne les nombres. */
export function Empile({ parts, libelle }: { parts: { cle: string; couleur: string; v: number }[]; libelle: string }) {
  const total = parts.reduce((s, p) => s + p.v, 0);
  return <div className="empile" role="img" aria-label={libelle}>{total > 0 && parts.filter((p) => p.v > 0).map((p) => <i key={p.cle} style={{ '--c': `var(${p.couleur})`, '--v': ((100 * p.v) / total).toFixed(2) } as CSSProperties} />)}</div>;
}
