import { useCommande } from '../../crochets';
import { useLecture } from '../../lecture';
import type { Lecteur } from '../../types';
import { ENCEINTE, Pochette } from '../appareil/Lecteur';
import { useFileChangee, type Element } from './FileAttente';

type Voisin = Pick<Element, 'piste' | 'adresse' | 'titre'> & { id: number | null };

/** Pochette du titre, d'où il vient, et ses voisins dans la file : un appui lance le voisin montré. */
export function Scene({ l, fige }: { l: Lecteur; fige: boolean }) {
  const t = l.titre, [ordre, aller] = useCommande(ENCEINTE, 'aller'), tour = useFileChangee(l), { donnees: v } = useLecture<{ avant: Voisin | null; apres: Voisin | null }>(l.piste !== null && !l.aleatoire && !fige ? 'musique/voisins' : null, 5, tour);
  const cote = (x: Voisin | null | undefined, classe: string, nom: string) => x && <button type="button" className={`voisin-m ${classe}`} title={x.titre} aria-label={`${nom} : ${x.titre}`} disabled={ordre.etape === 'demande'} onClick={() => aller({ piste: x.piste, adresse: x.adresse })}><Pochette id={x.id} /></button>;
  return (
    <div className="scene-m">
      {cote(v?.avant, 'avant', 'Titre précédent')}
      <span className="cadre-m"><Pochette id={t?.pochette ? t.id : null} />{t?.qualite && <span className="source-m">{t.qualite}</span>}</span>
      {cote(v?.apres, 'apres', 'Titre suivant')}
    </div>
  );
}
