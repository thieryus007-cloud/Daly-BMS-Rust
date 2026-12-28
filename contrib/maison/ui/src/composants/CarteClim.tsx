import { useEffect, useRef, useState } from 'react';
import { RegleThermique } from '../dessins/RegleThermique';
import { Echec } from '../ecrans/appareil/Communs';
import { etatUnite, mention, sansConsigne, situation } from '../ecrans/appareil/reglages';
import { useUnite } from '../ecrans/appareil/useUnite';
import { ABSENT, nombre } from '../format';
import { Lien } from '../routes';
import { Carte } from './Carte';
import { Silhouette } from './Silhouette';
import { useVersFeuille } from './Tuile';
import { Puce } from './TuileVue';
import { Vide } from './Vide';

const MENTION_MS = 6000;
/** Un climatiseur : la pièce, la consigne, la règle, et ce qui tient aujourd'hui (ecrans/04-confort.md § 2). */
export function CarteClim({ objet, titre, sous, classe, ordre }: { objet: string; titre: string; sous?: string; classe?: string; ordre?: number }) {
  const { charge, u, saison, fige, regler, reprendre } = useUnite(objet), vers = useVersFeuille(), [dit, setDit] = useState<string | null>(null), minuterie = useRef(0);
  useEffect(() => () => clearTimeout(minuterie.current), []);
  const consigne = (x: number) => {
    // Le premier geste sur une unité pilotée dit combien de temps il tiendra.
    if (u && u.regle.pilotage === 'auto' && !u.regle.suspendue) { setDit(mention(u, saison)); clearTimeout(minuterie.current); minuterie.current = window.setTimeout(() => setDit(null), MENTION_MS); }
    regler({ target_temp: x });
  };
  const s = u && situation(u);
  return (
    <Carte classe={classe} titre={titre} ordre={ordre} plus={<>{sous && <span className="petit att coupe-txt">{sous}</span>}{s && <span className="pousse"><Puce {...s} /></span>}</>}>
      {!u ? (charge ? <Vide icone="cloud-off" texte="Cette unité n’a pas encore donné de nouvelles." /> : <Silhouette hauteur={210} />) : (
        <div className="col" style={{ gap: 12 }}>
          <div className={`ligne${u.q === 'perimee' ? ' att' : ''}`} style={{ alignItems: 'baseline', flexWrap: 'wrap', gap: '0 12px' }}><span className="geant tab">{u.piece_c === null ? ABSENT : `${nombre(u.piece_c, 1)}°`}</span><span className="petit">{etatUnite(u)}</span></div>
          <RegleThermique nom={titre} piece={u.piece_c} consigne={sansConsigne(u) ? null : u.consigne_c} bas={u.regle.relance_sous_c} haut={u.regle.arret_a_c} marche={u.marche === true} mode={u.mode} desactive={fige || !u.marche || u.mode === 'fan_only'} surChoix={consigne} />
          {dit && <p className="petit att" role="status" style={{ margin: 0 }}>{dit}</p>}
          <Echec objet={objet} cles={['reglage', 'suspension']} />
          <div className="actions" style={{ marginTop: 0 }}><Lien className="btn" vers={vers(objet)}>Régler</Lien>{u.regle.suspendue && <button type="button" className="btn" disabled={fige} onClick={reprendre}>Reprendre l’automatique</button>}</div>
        </div>
      )}
    </Carte>
  );
}
