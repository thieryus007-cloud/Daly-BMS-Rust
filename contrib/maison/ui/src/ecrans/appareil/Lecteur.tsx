import { useState } from 'react';
import { Glisse } from '../../composants/Glisse';
import { Icone } from '../../composants/Icone';
import { useActives, useCommande, useMaintenant } from '../../crochets';
import { nombre } from '../../format';
import type { Lecteur as EtatLecteur } from '../../types';
import { Echec } from './Communs';

export const ENCEINTE = 'musique:enceinte';
const mss = (ms: number) => { const s = Math.max(0, Math.floor(ms / 1000)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`; };
/** Entre deux messages, la position avance seule, sans dépasser la fin. */
export const position = (l: Pick<EtatLecteur, 'position_ms' | 'position_ts' | 'duree_ms'>, maintenant: number): number => Math.min(l.duree_ms || Infinity, (l.position_ms ?? 0) + (l.position_ts ? Math.max(0, maintenant - l.position_ts) : 0));

/** Image d'un titre ou d'un album ; sans image, un disque. */
export function Pochette({ id, classe = 'pochette' }: { id: number | null; classe?: string }) {
  const [ratee, setRatee] = useState<number | null>(null);
  return <span className={classe}>{id !== null && ratee !== id ? <img src={`/api/v1/maison/musique/pochette/${id}`} alt="" loading="lazy" onError={() => setRatee(id)} /> : <Icone nom="disc-3" />}</span>;
}

/** Ce qui joue, et de quoi l'arrêter (ecrans/08-musique.md § 2). La position ne se déplace pas d'ici. `grand` : écran Musique. */
export function Lecteur({ l, grand }: { l: EtatLecteur; grand?: boolean }) {
  const actives = useActives(), maintenant = useMaintenant(1000), [lecture, jouer] = useCommande(ENCEINTE, 'lecture'), [, piste] = useCommande(ENCEINTE, 'piste'), [volume, regler] = useCommande(ENCEINTE, 'volume'), [glisse, setGlisse] = useState<number | null>(null);
  const muet = l.etat === 'absente', joue = lecture.etape === 'demande' ? lecture.voulu === true : l.etat === 'lecture', fige = actives !== 'oui' || muet, t = l.titre, max = l.volume_max ?? 15, v = glisse ?? (volume.etape === 'demande' ? Number(volume.voulu) : l.volume), p = position(l, maintenant);
  return (
    <>
      <div className={grand ? 'lecteur grand-lecteur' : 'lecteur'}>
        <Pochette id={t?.pochette ? t.id : null} />
        <div className="col" style={{ gap: 2, minWidth: 0 }}><span className={grand ? 'titre-joue coupe-txt' : 'fort coupe-txt'} title={t?.titre}>{t?.titre ?? (muet ? 'L’enceinte n’est pas connectée.' : 'Rien ne joue.')}</span>{t && <span className={grand ? 'att coupe-txt' : 'petit att coupe-txt'}>{[t.artiste, t.album].filter(Boolean).join(' · ') || ' '}</span>}</div>
      </div>
      {t && l.duree_ms ? <div className="col" style={{ gap: 6 }}><div className="jauge" role="meter" aria-label="Position dans le titre" aria-valuemin={0} aria-valuemax={Math.round(l.duree_ms / 1000)} aria-valuenow={Math.round(p / 1000)} style={{ '--c': 'var(--s-texte)', '--p': `${(100 * p) / l.duree_ms}%`, margin: 0 } as React.CSSProperties}><i /></div><div className="ligne petit att tab"><span>{mss(p)}</span><span className="pousse">{mss(l.duree_ms)}</span></div></div> : null}
      <div className="ligne" style={{ justifyContent: 'center', gap: 16 }}>
        <button type="button" className="btn rond" aria-label="Titre précédent" disabled={fige || !t} onClick={() => piste('precedent')}><Icone nom="skip-back" /></button>
        <button type="button" className="btn rond plein grand-rond" aria-label={joue ? 'Mettre en pause' : 'Lire'} disabled={fige || !t} onClick={() => jouer(!joue)}><Icone nom={joue ? 'pause' : 'play'} /></button>
        <button type="button" className="btn rond" aria-label="Titre suivant" disabled={fige || !t} onClick={() => piste('suivant')}><Icone nom="skip-forward" /></button>
      </div>
      <div className="col" style={{ gap: 8 }}>
        <div className="ligne petit"><span className="fort">Volume</span><span className="pousse tab">{v === null ? '' : `${nombre(v)} sur ${nombre(max)}`}</span></div>
        <Glisse haut min={0} max={max} saut={1} grandSaut={3} valeur={v} libelle="Volume" dire={(x) => `${Math.round(x)} sur ${max}`} desactive={fige || l.volume === null} surChoix={regler} surGlisse={setGlisse} />
      </div>
      <Echec objet={ENCEINTE} cles={['lecture', 'piste', 'volume']} />
    </>
  );
}
