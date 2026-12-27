import { useState, type CSSProperties } from 'react';
import { useMaintenant } from '../crochets';
import { duree, heure } from '../format';
import { Lien, livre, pageExistante } from '../routes';
import type { ATraiter as Element } from '../types';
import { Carte } from './Carte';
import { Icone } from './Icone';

const GRAVITE: Record<Element['gravite'], [icone: string, couleur: string, nom: string]> = {
  critique: ['octagon-alert', 'var(--s-alarme-critique)', 'Critique'], haute: ['triangle-alert', 'var(--s-alarme-haute)', 'Haute'],
  moyenne: ['circle-alert', 'var(--s-alarme-moyenne)', 'Moyenne'], basse: ['info', 'var(--s-alarme-basse)', 'Basse'],
};
const PROPRE: Partial<Record<Element['genre'], string>> = { injoignable: 'cloud-off', source: 'cloud-off', pile: 'battery-low', pause: 'hand' };
const MONTRES = 3;

function Ligne({ e }: { e: Element }) {
  const maintenant = useMaintenant(10000), [icone, couleur, nom] = GRAVITE[e.gravite], ms = e.depuis ? maintenant - e.depuis : null;
  return (
    <div className="item" style={{ '--c': couleur } as CSSProperties}>
      <Icone nom={PROPRE[e.genre] ?? icone} />
      <div>
        <div className="fort"><span className="hors-vue">{nom} : </span>{e.titre}</div>
        {e.detail && <div className="petit att">{e.detail}</div>}
        {e.lien && (
          <div className="actions">
            {livre(e.lien) ? <Lien className="btn" vers={e.lien}>Voir</Lien> : <a className="btn" href={pageExistante(e.lien)}>Voir</a>}
          </div>
        )}
      </div>
      {ms !== null && <span className="petit att tab" title={`depuis ${heure(e.depuis, maintenant)}`}>{ms < 86400000 ? `depuis ${duree(Math.max(0, ms))}` : `depuis ${heure(e.depuis, maintenant)}`}</span>}
    </div>
  );
}

/** N'existe que s'il y a quelque chose à faire. */
export function ATraiter({ liste, ordre }: { liste: Element[]; ordre?: number }) {
  const [tout, setTout] = useState(false), reste = liste.length - MONTRES;
  if (!liste.length) return null;
  return (
    <Carte titre="À traiter" classe="traiter" ton={GRAVITE[liste[0].gravite][1]} ordre={ordre}>
      {(tout ? liste : liste.slice(0, MONTRES)).map((e) => <Ligne key={e.id} e={e} />)}
      {reste > 0 && !tout && <button className="lien suite" onClick={() => setTout(true)}>{reste === 1 ? 'Et un autre' : `Et ${reste} autres`}<Icone nom="chevron-right" /></button>}
    </Carte>
  );
}
