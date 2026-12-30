import { useState, type CSSProperties, type ReactNode } from 'react';
import { Glisse } from '../../composants/Glisse';
import { Icone } from '../../composants/Icone';
import { useActives, useCommande, useMaintenant } from '../../crochets';
import { nombre } from '../../format';
import type { Lecteur as EtatLecteur } from '../../types';
import { Echec } from './Communs';

export const ENCEINTE = 'musique:enceinte';
export const mss = (ms: number) => { const s = Math.max(0, Math.floor(ms / 1000)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
/** Entre deux messages, la position avance seule, sans dépasser la fin. */
export const position = (l: Pick<EtatLecteur, 'position_ms' | 'position_ts' | 'duree_ms'>, maintenant: number): number => Math.min(l.duree_ms || Infinity, (l.position_ms ?? 0) + (l.position_ts ? Math.max(0, maintenant - l.position_ts) : 0));

/** Image d'un titre ou d'un album ; sans image, un disque. */
export function Pochette({ id, classe = 'pochette' }: { id: number | null; classe?: string }) {
  const [ratee, setRatee] = useState<number | null>(null);
  return <span className={classe}>{id !== null && ratee !== id ? <img src={`/api/v1/maison/musique/pochette/${id}`} alt="" loading="lazy" onError={() => setRatee(id)} /> : <Icone nom="disc-3" />}</span>;
}

/** Ce que l'enceinte fait et ce qu'on peut lui demander ; une valeur demandée se montre avant d'être confirmée. */
export function useEnceinte(l: EtatLecteur) {
  const actives = useActives(), maintenant = useMaintenant(1000), [lecture, jouer] = useCommande(ENCEINTE, 'lecture'), [, piste] = useCommande(ENCEINTE, 'piste'), [volume, regler] = useCommande(ENCEINTE, 'volume'), [glisse, glisser] = useState<number | null>(null), muet = l.etat === 'absente';
  return {
    muet, fige: actives !== 'oui' || muet, joue: lecture.etape === 'demande' ? lecture.voulu === true : l.etat === 'lecture', jouer, piste, position: position(l, maintenant),
    volume: glisse ?? (volume.etape === 'demande' ? Number(volume.voulu) : l.volume), max: l.volume_max ?? 15, sansVolume: l.volume === null, regler, glisser,
  };
}
type Enceinte = ReturnType<typeof useEnceinte>;

export function Transport({ e, titre, avant, apres }: { e: Enceinte; titre: boolean; avant?: ReactNode; apres?: ReactNode }) {
  return (
    <div className="ligne transport">
      {avant}
      <button type="button" className="btn rond" aria-label="Titre précédent" disabled={e.fige || !titre} onClick={() => e.piste('precedent')}><Icone nom="skip-back" /></button>
      <button type="button" className="btn rond plein grand-rond" aria-label={e.joue ? 'Mettre en pause' : 'Lire'} disabled={e.fige || !titre} onClick={() => e.jouer(!e.joue)}><Icone nom={e.joue ? 'pause' : 'play'} /></button>
      <button type="button" className="btn rond" aria-label="Titre suivant" disabled={e.fige || !titre} onClick={() => e.piste('suivant')}><Icone nom="skip-forward" /></button>
      {apres}
    </div>
  );
}
export function Volume({ e, avant }: { e: Enceinte; avant?: ReactNode }) {
  return (
    <div className="col" style={{ gap: 8 }}>
      <div className="ligne petit"><span className="fort">Volume</span><span className="pousse tab">{e.volume === null ? '' : `${nombre(e.volume)} sur ${nombre(e.max)}`}</span></div>
      <div className="ligne volume-m">{avant}<Glisse haut min={0} max={e.max} saut={1} grandSaut={3} valeur={e.volume} libelle="Volume" dire={(x) => `${Math.round(x)} sur ${e.max}`} desactive={e.fige || e.sansVolume} surChoix={e.regler} surGlisse={e.glisser} /></div>
    </div>
  );
}

/** Feuille de l'enceinte : ce qui joue, et de quoi l'arrêter. La position ne se déplace pas d'ici (ecrans/08-musique.md § 2). */
export function Lecteur({ l }: { l: EtatLecteur }) {
  const e = useEnceinte(l), t = l.titre;
  return (
    <>
      <div className="lecteur">
        <Pochette id={t?.pochette ? t.id : null} />
        <div className="col" style={{ gap: 2, minWidth: 0 }}><span className="fort coupe-txt" title={t?.titre}>{t?.titre ?? (e.muet ? 'L’enceinte n’est pas connectée.' : 'Rien ne joue.')}</span>{t && <span className="petit att coupe-txt">{[t.artiste, t.album].filter(Boolean).join(' · ') || ' '}</span>}</div>
      </div>
      {t && l.duree_ms ? <div className="col" style={{ gap: 6 }}><div className="jauge" role="meter" aria-label="Position dans le titre" aria-valuemin={0} aria-valuemax={Math.round(l.duree_ms / 1000)} aria-valuenow={Math.round(e.position / 1000)} style={{ '--c': 'var(--s-texte)', '--p': `${(100 * e.position) / l.duree_ms}%`, margin: 0 } as CSSProperties}><i /></div><div className="ligne petit att tab"><span>{mss(e.position)}</span><span className="pousse">{mss(l.duree_ms)}</span></div></div> : null}
      <Transport e={e} titre={t !== null} />
      <Volume e={e} />
      <Echec objet={ENCEINTE} cles={['lecture', 'piste', 'volume']} />
    </>
  );
}
