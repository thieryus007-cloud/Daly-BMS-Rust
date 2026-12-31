import { useEffect, useRef, useState } from 'react';
import { Icone } from '../../composants/Icone';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useCommande } from '../../crochets';
import { nombre } from '../../format';
import { useLecture } from '../../lecture';
import type { Lecteur } from '../../types';
import { ENCEINTE, mss } from '../appareil/Lecteur';

export interface Element { piste: number; adresse: string; titre: string; artiste: string | null; duree_ms: number }
/** Une file peut compter des centaines de titres : on montre la suite, à partir de celui qui précède. */
const VUE = 100, ORDRES = ['aller', 'retirer', 'deplacer', 'jouer', 'ensuite', 'ajouter'] as const;

/** Compteur qui avance quand la file a pu changer : après un ordre, ou au titre suivant. */
export function useFileChangee(l: Lecteur): number {
  const finies = ORDRES.map((o) => useCommande(ENCEINTE, o)[0].etape === 'demande').join(), [tour, setTour] = useState(0), premier = useRef(true);
  useEffect(() => { if (premier.current) premier.current = false; else setTour((n) => n + 1); }, [finies, l.piste, l.titre?.id]);
  return tour;
}

/** File de l'enceinte : choisir un titre, le monter, le retirer. Elle est relue après chaque geste et à chaque changement de titre. */
export function FileAttente({ l, fige }: { l: Lecteur; fige: boolean }) {
  const gestes = [useCommande(ENCEINTE, 'aller'), useCommande(ENCEINTE, 'retirer'), useCommande(ENCEINTE, 'deplacer')] as const, [aller, retirer, deplacer] = gestes, enVol = gestes.some(([e]) => e.etape === 'demande'), tour = useFileChangee(l);
  const { donnees: f, erreur } = useLecture<Element[]>('musique/file', 5, tour), debut = Math.max(0, (l.piste ?? 1) - 2);
  if (!f) return erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={180} />;
  if (!f.length) return <Vide icone="list-music" texte="La file est vide." />;
  return (
    <>
      <p className="petit att">{nombre(f.length)} titre{f.length > 1 ? 's' : ''}</p>
      <ol className="file-m">
        {f.slice(debut, debut + VUE).map((e) => {
          const element = { piste: e.piste, adresse: e.adresse }, ici = e.piste === l.piste, arret = fige || enVol;
          return (
            <li key={`${e.piste} ${e.adresse}`} className={ici ? 'ici' : undefined}>
              <button type="button" className="aller-m" disabled={arret} aria-current={ici || undefined} aria-label={`Jouer ${e.titre}`} onClick={() => aller[1](element)}><span className="fort coupe-txt" title={e.titre}>{e.titre}</span><span className="petit att coupe-txt">{[e.artiste, mss(e.duree_ms)].filter(Boolean).join(' · ')}</span></button>
              <button type="button" className="btn rond petit-rond" disabled={arret || e.piste === 1} title="Monter" aria-label={`Monter ${e.titre}`} onClick={() => deplacer[1]({ ...element, devant: e.piste - 1 })}><Icone nom="arrow-up" /></button>
              <button type="button" className="btn rond petit-rond" disabled={arret} title="Retirer" aria-label={`Retirer ${e.titre}`} onClick={() => retirer[1](element)}><Icone nom="x" /></button>
            </li>
          );
        })}
      </ol>
      {f.length > debut + VUE && <p className="petit att">et {nombre(f.length - debut - VUE)} autres</p>}
    </>
  );
}
