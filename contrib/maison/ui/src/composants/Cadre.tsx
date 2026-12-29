import { useEffect, useRef, useState, type ReactNode } from 'react';
import { direct, useLien, useMaintenant, useSujet } from '../crochets';
import { ECRANS, ecranDe, Lien, useRoute, type Ecran } from '../routes';
import { useAnnonces } from './Alerte';
import { BoutonTheme } from './BoutonTheme';
import { Icone } from './Icone';

function Marque() {
  return (
    <svg className="marque" viewBox="0 0 40 40" aria-hidden="true">
      <rect x="2" y="2" width="36" height="36" rx="11" fill="var(--m-marche-fond)" />
      <path d="M9 28h22M11 23h18M13 18h14" stroke="var(--m-marche-encre)" strokeWidth="2.4" strokeLinecap="round" />
      <circle cx="20" cy="11.5" r="3.2" fill="var(--m-solaire)" />
    </svg>
  );
}

/** Secondes depuis la coupure, 0 si la liaison est bonne. Un onglet qui revient n'est pas une panne. */
export function useCoupure(): number {
  const etat = useLien(), visible = useRef(Date.now()), maintenant = useMaintenant(1000) - direct.decalage;
  useEffect(() => {
    const f = () => { if (!document.hidden) visible.current = Date.now(); };
    document.addEventListener('visibilitychange', f);
    return () => document.removeEventListener('visibilitychange', f);
  }, []);
  return etat === 'direct' ? 0 : Math.max(0, Math.floor((maintenant - Math.max(direct.depuis, visible.current)) / 1000));
}

function Bandeau() {
  const s = useCoupure(), [plusTard, setPlusTard] = useState(false);
  if (s > 5) return <div className="bandeau" role="status"><span className="tab">Liaison coupée depuis {s < 120 ? `${s} s` : `${Math.floor(s / 60)} min`}. Dernières valeurs connues.</span></div>;
  if (!direct.versionChangee || plusTard) return null;
  return (
    <div className="bandeau" role="status">
      <span>Nouvelle version</span>
      <button onClick={() => location.reload()}>Recharger</button>
      <button onClick={() => setPlusTard(true)}>Plus tard</button>
    </div>
  );
}

export function Cadre({ children }: { children: ReactNode }) {
  const { chemin } = useRoute(), actif = ecranDe(chemin);
  // Suivi par tout écran : la liaison existe donc partout, même sur une page sans donnée.
  const resume = useSujet('alarmes')?.resume, alarmes = resume?.a_traiter ?? 0;
  useAnnonces();
  const entree = (e: Ecran, porteur: string) => (
    <Lien key={e.chemin} vers={e.chemin} aria-current={e === actif ? 'page' : undefined}>
      <Icone nom={e.icone} /><span>{e.titre}</span>
      {alarmes > 0 && e.chemin === porteur && <b className={resume!.critiques_a_traiter ? 'pastille-n critique' : 'pastille-n'} title={`${alarmes} à traiter`}>{alarmes}</b>}
    </Lien>
  );
  // Sur un téléphone, l'écran Alarmes est rangé dans Plus : la pastille aussi.
  const bas = ECRANS.filter((e) => e.rail === 'bas');
  return (
    <div className="app">
      <a className="evite" href="#contenu">Aller au contenu</a>
      <nav className="rail" aria-label="Navigation principale">
        <Marque />
        {ECRANS.filter((e) => e.rail === 'haut').map((e) => entree(e, '/alarmes'))}
        <BoutonTheme classe="theme en-bas" />
        {bas.map((e) => entree(e, '/alarmes'))}
      </nav>
      <div style={{ minWidth: 0 }}>
        <Bandeau />
        <main id="contenu" tabIndex={-1}>{children}</main>
      </div>
      <nav className="bas" aria-label="Navigation">{ECRANS.filter((e) => e.barre).map((e) => entree(e, '/plus'))}</nav>
    </div>
  );
}
