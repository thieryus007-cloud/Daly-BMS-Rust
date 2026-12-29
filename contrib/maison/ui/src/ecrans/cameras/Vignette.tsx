import { Icone } from '../../composants/Icone';
import { useVersFeuille } from '../../composants/Tuile';
import { useMaintenant } from '../../crochets';
import { Lien } from '../../routes';
import type { Camera } from '../../types';
import { adresseImage, enDirect, etatImage, pose, texteImage } from './calculs';

/** Dernière image d'une caméra ; l'appui l'ouvre en grand, en direct. */
export function Vignette({ c, nue }: { c: Camera; nue?: boolean }) {
  const maintenant = useMaintenant(1000), vers = useVersFeuille(), src = adresseImage(c);
  return (
    <figure className={`camera${c.en_ligne ? '' : ' muette'}`} style={pose(c.angle)}>
      {src ? <img src={src} alt={texteImage(c, maintenant)} width={800} height={600} decoding="async" /> : <span className="vide-c"><Icone nom="cctv" /></span>}
      {c.ecrans > 0 && <span className="direct-c">{enDirect(c.ecrans)}</span>}
      {!nue && <figcaption><Lien className="etire" vers={vers(c.id, 'camera')}>{c.nom}</Lien><span className="tab">{etatImage(c, maintenant)}</span></figcaption>}
    </figure>
  );
}
