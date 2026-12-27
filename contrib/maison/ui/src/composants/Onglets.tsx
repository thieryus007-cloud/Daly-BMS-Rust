import { useEffect, useRef } from 'react';
import { Lien } from '../routes';

/** Onglets d'un écran : de vrais liens. Trop large, la rangée défile et l'onglet actif vient au centre. */
export function Onglets({ liste, actif, libelle }: { liste: readonly (readonly [vers: string, texte: string])[]; actif: string; libelle: string }) {
  const ref = useRef<HTMLElement>(null);
  useEffect(() => {
    const n = ref.current, a = n?.querySelector<HTMLElement>('[aria-current]');
    if (n && a) n.scrollLeft = a.offsetLeft - (n.clientWidth - a.offsetWidth) / 2;
  }, [actif]);
  return <nav ref={ref} className="segments onglets" aria-label={libelle}>{liste.map(([vers, t]) => <Lien key={vers} vers={vers} aria-current={vers === actif ? 'page' : undefined}>{t}</Lien>)}</nav>;
}
