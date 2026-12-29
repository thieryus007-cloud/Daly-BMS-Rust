import { useState, type ReactNode } from 'react';
import { Choisir } from '../../composants/Choisir';
import { Icone } from '../../composants/Icone';
import { Paires } from '../../composants/Listes';
import { Pourquoi } from '../../composants/Pourquoi';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useSujet } from '../../crochets';
import { RegleThermique } from '../../dessins/RegleThermique';
import { consigne as degres, temperature } from '../../format';
import { pageExistante } from '../../routes';
import type { Objet } from '../../types';
import { BALAYAGES, choisirMode, HORS_GEL, mention, MODES, NIVEAUX, POSITIONS, PREREGLAGES, RARES, sansConsigne, VENTILATIONS } from './reglages';
import { Automatismes, Echec, Repli } from './Communs';
import { Empeche } from './Lampe';
import { CourbePiece } from './Temperature';
import { useUnite } from './useUnite';

const Rubrique = ({ nom, droite, children }: { nom: string; droite?: ReactNode; children: ReactNode }) => <div className="col" style={{ gap: 8 }}><div className="ligne petit"><span className="fort">{nom}</span>{droite && <span className="pousse">{droite}</span>}</div>{children}</div>;

/** Tous les réglages d'un climatiseur ; ce qu'ils deviennent est écrit avant le premier envoi (ecrans/04-confort.md § 3). */
export function Clim({ o }: { o: Objet; joignable: boolean }) {
  const { charge, u, saison, actives, fige, regler, reprendre } = useUnite(o.id), capteur = useSujet('registre')?.objets.find((x) => x.genre === 'climat' && x.lieu === o.lieu && !x.hors_piece), exterieur = useSujet('clim')?.exterieur_c, [prevue, setPrevue] = useState<number | null>(null);
  if (!u) return charge ? <Vide icone="cloud-off" texte="Cette unité n’a pas encore donné de nouvelles." /> : <Silhouette hauteur={320} />;
  const marche = u.marche === true, voulue = marche ? u.consigne_c : (prevue ?? u.consigne_c), ventile = marche && u.mode === 'fan_only', arrete = fige || ventile;
  // Arrêtée, la consigne attend le choix d'un mode : rien ne part, et l'automatique n'est pas suspendu pour rien.
  const consigne = (x: number) => { if (marche) regler({ target_temp: x }); else setPrevue(x); }, pas = (d: number) => voulue !== null && consigne(Math.min(30, Math.max(17, voulue + d)));
  const rares = [...RARES, ...(u.mode === 'heat' ? HORS_GEL : [])];
  return (
    <>
      <div className="note"><Icone nom={u.regle.suspendue ? 'hand' : u.regle.pilotage === 'auto' ? 'workflow' : 'info'} /><span>{mention(u, saison)}</span>{u.regle.suspendue && <button type="button" className="btn pousse" disabled={fige} onClick={reprendre}>Reprendre l’automatique</button>}</div>
      <div className="col" style={{ gap: 18 }}>
        <Rubrique nom="Marche">
          <div className="modes" role="group" aria-label="Mode">
            {MODES.map(([m, nom, icone]) => <button key={m} type="button" disabled={fige} aria-pressed={m === 'off' ? u.marche === false : marche && u.mode === m} onClick={() => regler(choisirMode(m, voulue))}><Icone nom={icone} />{nom}</button>)}
          </div>
        </Rubrique>
        {sansConsigne(u) ? <div className="petit att">Hors gel : l’unité garde la pièce autour de 8 °C, sans consigne.</div> : (
          <Rubrique nom="Consigne" droite={marche ? undefined : <span className="att">à la mise en marche</span>}>
            <div className="ligne" style={{ justifyContent: 'center', gap: 18 }}>
              <button type="button" className="btn rond" aria-label="Un degré de moins" disabled={arrete || voulue === null || voulue <= 17} onClick={() => pas(-1)}><Icone nom="minus" /></button>
              <span className="geant tab" style={{ minWidth: 120, textAlign: 'center' }}>{degres(voulue)}</span>
              <button type="button" className="btn rond" aria-label="Un degré de plus" disabled={arrete || voulue === null || voulue >= 30} onClick={() => pas(1)}><Icone nom="plus" /></button>
            </div>
            <RegleThermique nom={o.court} piece={u.piece_c} consigne={voulue} bas={u.regle.relance_sous_c} haut={u.regle.arret_a_c} marche={marche} mode={u.mode} desactive={arrete} surChoix={consigne} />
          </Rubrique>
        )}
        <Rubrique nom="Puissance">
          <Choisir nom="Préréglage" valeurs={PREREGLAGES} actif={u.preset} desactive={fige || !marche} surChoix={(v) => regler({ preset: v })} />
          <Choisir nom="Niveau de puissance" valeurs={NIVEAUX} actif={u.niveau_pct === null ? null : String(u.niveau_pct)} desactive={fige || !marche} surChoix={(v) => regler({ pwr_level: Number(v) })} />
        </Rubrique>
        <Rubrique nom="Air">
          <Choisir nom="Ventilation" valeurs={VENTILATIONS} actif={u.ventilation} desactive={fige || !marche} surChoix={(v) => regler({ fan: v })} />
          <Choisir nom="Balayage" valeurs={BALAYAGES} actif={u.balayage} desactive={fige || !marche} surChoix={(v) => regler({ swing: v })} />
        </Rubrique>
        <Echec objet={o.id} cles={['reglage', 'suspension']} />
        <Empeche joignable={u.en_ligne} actives={actives} />
      </div>
      <Pourquoi o={o} relire={Number(marche) + (u.consigne_c ?? 0) * 10 + (u.regle.suspendue ? 5000 : 0)} />
      <CourbePiece point={capteur ? `${capteur.id}/temperature_c` : `${o.id}/current_temp`} clim={o.id} bas={u.regle.relance_sous_c} haut={u.regle.arret_a_c} />
      <Paires liste={[['Dehors', temperature(exterieur)], u.unite_c === null || !capteur ? null : ['Sonde de l’unité', degres(u.unite_c)]]} />
      <Automatismes objet={o.id} />
      <div className="plis">
        <Repli titre="Plus de réglages">{() => (
          <div className="col" style={{ gap: 14 }}>
            <div className="choix-libre" role="group" aria-label="Autres préréglages">{rares.map(([v, t]) => <button key={v} type="button" className="btn" disabled={fige || !marche} aria-pressed={v === u.preset} onClick={() => regler({ preset: v })}>{t}</button>)}</div>
            <div className="choix-libre" role="group" aria-label="Position des volets">{POSITIONS.map(([v, t]) => <button key={v} type="button" className="btn" disabled={fige || !marche} aria-pressed={v === u.balayage} onClick={() => regler({ swing: v })}>{t}</button>)}</div>
            <a className="lien" href={pageExistante(':8092/programmes?id=toshiba-reglages-programme')}>Changer les créneaux<Icone nom="external-link" /></a>
          </div>
        )}</Repli>
      </div>
    </>
  );
}
