import { useEffect, useRef, useState } from 'react';
import { Glisse } from '../../composants/Glisse';
import { Icone } from '../../composants/Icone';
import { useCommande } from '../../crochets';
import type { Lecteur } from '../../types';
import { Echec } from '../appareil/Communs';
import { ENCEINTE, mss, Transport, useEnceinte, Volume } from '../appareil/Lecteur';
import { FileAttente } from './FileAttente';
import { Paroles } from './Paroles';
import { Ranger } from './Ranger';
import { Scene } from './Scene';
import { Supprimer } from './Supprimer';

/** Message sous les boutons, avec un geste possible (« Remettre »). */
export interface Avis { texte: string; geste?: { nom: string; faire: () => void } }
type Mode = Pick<Lecteur, 'aleatoire' | 'repetition'>;
const SUITE = { non: 'tout', tout: 'titre', titre: 'non' } as const, REPETITION = { non: 'Répétition : non', tout: 'Répétition : toute la file', titre: 'Répétition : ce titre' }, AVIS_MS = 4000, GESTE_MS = 10000;

/** Lecteur de l'écran Musique : les commandes de la carte de lecture de la bibliothèque (ecrans/08-musique.md § 2). */
export function GrandLecteur({ l, surListe }: { l: Lecteur; surListe: () => void }) {
  const e = useEnceinte(l), t = l.titre, id = t?.id ?? null, dansLaFile = l.piste !== null, [volet, setVolet] = useState<'paroles' | 'file' | null>(null), [range, setRange] = useState(false), [jete, setJete] = useState<{ id: number; titre: string } | null>(null), [avis, setAvis] = useState<Avis | null>(null);
  const [favori, aimer] = useCommande(ENCEINTE, 'favori'), [mode, regler] = useCommande(ENCEINTE, 'mode'), [saut, placer] = useCommande(ENCEINTE, 'position'), [, restaurer] = useCommande(ENCEINTE, 'restaurer'), [tenue, setTenue] = useState<number | null>(null), avant = useRef(0);
  const aime = favori.etape === 'demande' ? (favori.voulu as { favori: boolean }).favori : t?.favori ?? false, m: Mode = mode.etape === 'demande' ? mode.voulu as Mode : l;
  const fin = Math.floor((l.duree_ms ?? 0) / 1000), p = tenue ?? (saut.etape === 'demande' ? Number(saut.voulu) : e.position) / 1000;
  useEffect(() => { if (!avis) return; const x = window.setTimeout(() => setAvis(null), avis.geste ? GESTE_MS : AVIS_MS); return () => clearTimeout(x); }, [avis]);
  const couper = () => { if (e.volume) { avant.current = e.volume; e.regler(0); } else e.regler(Math.min(avant.current || 3, e.max)); };
  const basculer = (v: 'paroles' | 'file') => setVolet(volet === v ? null : v);
  return (
    <>
      <div className="lecteur grand-lecteur">
        {volet ? <section id="volet-m" className="volet-m" aria-label={volet === 'file' ? 'File d’attente' : 'Paroles'}><h2>{volet === 'file' ? 'File d’attente' : 'Paroles'}</h2>{volet === 'file' ? <FileAttente l={l} fige={e.fige} /> : <Paroles l={l} />}</section> : <Scene l={l} fige={e.fige} />}
        <div className="col" style={{ gap: 2, minWidth: 0 }}><span className="titre-joue coupe-txt" title={t?.titre}>{t?.titre ?? (e.muet ? 'L’enceinte n’est pas connectée.' : 'Rien ne joue.')}</span>{t && <span className="att coupe-txt">{[t.artiste, t.album].filter(Boolean).join(' · ') || ' '}</span>}</div>
      </div>
      <div className="ronds-m">
        <button type="button" className="btn rond favori" title="Favori" aria-label="Favori" aria-pressed={aime} disabled={e.fige || id === null} onClick={() => aimer({ titre: id, favori: !aime })}><Icone nom="heart" /></button>
        <button type="button" className="btn rond" title="Ajouter à une liste" aria-label="Ajouter à une liste" disabled={e.fige || id === null} onClick={() => setRange(true)}><Icone nom="list-plus" /></button>
        <button type="button" className="btn rond" title="Paroles" aria-label="Paroles" aria-expanded={volet === 'paroles'} aria-controls="volet-m" disabled={e.fige} onClick={() => basculer('paroles')}><Icone nom="message-square-text" /></button>
        <button type="button" className="btn rond" title="File d’attente" aria-label="File d’attente" aria-expanded={volet === 'file'} aria-controls="volet-m" disabled={e.fige} onClick={() => basculer('file')}><Icone nom="list-music" /></button>
        <button type="button" className="btn rond" title="Supprimer ce morceau" aria-label="Supprimer ce morceau" disabled={e.fige || id === null} onClick={() => t && id !== null && setJete({ id, titre: t.titre })}><Icone nom="trash-2" /></button>
        {l.a_restaurer && <button type="button" className="btn rond" title="Remettre la lecture d’avant" aria-label="Remettre la lecture d’avant" disabled={e.fige} onClick={() => restaurer(true)}><Icone nom="rotate-ccw" /></button>}
      </div>
      {avis && <p className="petit avis-m" role="status">{avis.texte}{avis.geste && <button type="button" className="lien" onClick={() => { avis.geste?.faire(); setAvis(null); }}>{avis.geste.nom}</button>}</p>}
      {t && fin ? <div className="col" style={{ gap: 2 }}><Glisse fin min={0} max={fin} saut={5} grandSaut={30} valeur={Math.min(p, fin)} libelle="Position dans le titre" dire={(x) => `${mss(x * 1000)} sur ${mss(fin * 1000)}`} desactive={e.fige || !dansLaFile} surChoix={(x) => placer(x * 1000)} surGlisse={setTenue} /><div className="ligne petit att tab"><span>{mss(Math.min(p, fin) * 1000)}</span><span className="pousse">{mss(l.duree_ms ?? 0)}</span></div></div> : null}
      <Transport e={e} titre={t !== null}
        avant={<button type="button" className="btn rond petit-rond" title="Lecture aléatoire" aria-label="Lecture aléatoire" aria-pressed={m.aleatoire} disabled={e.fige || !dansLaFile} onClick={() => regler({ aleatoire: !m.aleatoire, repetition: m.repetition })}><Icone nom="shuffle" /></button>}
        apres={<button type="button" className="btn rond petit-rond" title={REPETITION[m.repetition]} aria-label={REPETITION[m.repetition]} aria-pressed={m.repetition !== 'non'} disabled={e.fige || !dansLaFile} onClick={() => regler({ aleatoire: m.aleatoire, repetition: SUITE[m.repetition] })}><Icone nom={m.repetition === 'titre' ? 'repeat-1' : 'repeat'} /></button>} />
      <Volume e={e} avant={<button type="button" className="btn rond" title={e.volume === 0 ? 'Remettre le son' : 'Couper le son'} aria-label={e.volume === 0 ? 'Remettre le son' : 'Couper le son'} disabled={e.fige || e.volume === null} onClick={couper}><Icone nom={e.volume === 0 ? 'volume-x' : 'volume-2'} /></button>} />
      <Echec objet={ENCEINTE} cles={['lecture', 'piste', 'volume', 'position', 'mode', 'favori', 'restaurer', 'aller', 'retirer', 'deplacer']} />
      {range && t && id !== null && <Ranger titre={{ id, titre: t.titre }} surFin={(texte) => { setAvis({ texte }); surListe(); }} surFermeture={() => setRange(false)} />}
      {jete && <Supprimer titre={jete} surFin={(x) => { setAvis(x); surListe(); }} surFermeture={() => setJete(null)} />}
    </>
  );
}
