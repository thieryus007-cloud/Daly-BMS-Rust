import { useEffect, useState } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { pageExistante } from '../../routes';

const LARGE = '(min-width: 1200px)', SECURISE = location.protocol === 'https:';

/** Le synoptique existant, tel quel ; sous HTTPS le navigateur bloquerait le cadre : il reste le lien. */
export default function Synoptique() {
  const [large, setLarge] = useState(() => matchMedia(LARGE).matches), page = pageExistante(':8080/dashboard/visualization');
  useEffect(() => { const m = matchMedia(LARGE), f = () => setLarge(m.matches); m.addEventListener('change', f); return () => m.removeEventListener('change', f); }, []);
  const lien = <a className="btn" href={page} target="_blank" rel="noreferrer"><Icone nom="external-link" />Ouvrir dans un onglet</a>;
  if (!large || SECURISE) return <Carte titre="Synoptique de l’installation"><div className="vide"><span>{large ? 'Depuis l’adresse sécurisée, le synoptique s’ouvre dans son propre onglet.' : 'Le synoptique demande un grand écran.'}</span>{lien}</div></Carte>;
  return (
    <div className="col" style={{ gap: 12 }}>
      <iframe className="synoptique" src={page} title="Synoptique de l’installation" loading="lazy" sandbox="allow-scripts allow-same-origin allow-popups" />
      <div>{lien}</div>
    </div>
  );
}
