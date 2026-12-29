import { useCallback, useEffect, useRef, useState } from 'react';
import { Icone } from '../../composants/Icone';
import { useMaintenant } from '../../crochets';
import type { Camera } from '../../types';
import { adresseImage, enDirect, etatImage, pose, texteImage } from './calculs';

const PAUSE_MS = 300000;
type Etat = 'attente' | 'direct' | 'demander' | 'refus';

/** Le direct d'une caméra. Il se ferme quand la page est cachée, et demande « Toujours là ? » au bout de cinq minutes. */
export function Direct({ c }: { c: Camera }) {
  const maintenant = useMaintenant(1000), [etat, setEtat] = useState<Etat>('attente'), [refus, setRefus] = useState(''), [visible, setVisible] = useState(!document.hidden), [tour, setTour] = useState(0), src = adresseImage(c);
  const ouvert = c.direct === 'mjpeg' && visible && (etat === 'attente' || etat === 'direct'), adresse = `/api/v1/maison/cameras/${c.id}/direct`;
  useEffect(() => { const f = () => setVisible(!document.hidden); document.addEventListener('visibilitychange', f); return () => document.removeEventListener('visibilitychange', f); }, []);
  useEffect(() => { if (!ouvert) return; const id = window.setTimeout(() => setEtat('demander'), PAUSE_MS); return () => window.clearTimeout(id); }, [ouvert, tour]);
  // Retirer une image du document ne coupe pas toujours sa connexion : on vide d'abord son adresse.
  const vue = useRef<HTMLImageElement | null>(null);
  const poser = useCallback((e: HTMLImageElement | null) => { if (!e && vue.current) vue.current.src = 'data:,'; vue.current = e; }, []);
  // Une image ne dit pas pourquoi elle échoue : la réponse, elle, porte la phrase.
  const rater = async () => {
    const a = new AbortController();
    try { const r = await fetch(adresse, { signal: a.signal }); setRefus(r.ok ? 'Le direct s’est coupé.' : ((await r.json()) as { erreur?: string }).erreur ?? 'Le direct ne répond pas.'); a.abort(); } catch { setRefus('Le service ne répond pas.'); }
    setEtat('refus');
  };
  const reprendre = () => { setEtat('attente'); setTour((n) => n + 1); };
  return (
    <div className="grand-c">
      <figure className={`camera${etat === 'direct' || c.en_ligne ? '' : ' muette'}`} style={pose(c.angle)}>
        {src ? <img src={src} alt={texteImage(c, maintenant)} width={800} height={600} /> : <span className="vide-c"><Icone nom="cctv" /></span>}
        {ouvert && <img key={tour} ref={poser} className="vif" src={`${adresse}?t=${tour}`} alt="" style={{ opacity: etat === 'direct' ? 1 : 0 }} onLoad={() => setEtat('direct')} onError={() => void rater()} />}
        {etat === 'direct' && ouvert ? <span className="direct-c">{enDirect(Math.max(1, c.ecrans))}</span> : <figcaption><span /><span className="tab">{etatImage(c, maintenant)}</span></figcaption>}
      </figure>
      {etat === 'demander' && <div className="ligne"><span className="fort">Toujours là ?</span><button type="button" className="btn plein pousse" onClick={reprendre}>Continuer</button></div>}
      {etat === 'refus' && <div className="ligne" role="status"><span>{refus}</span><button type="button" className="btn pousse" onClick={reprendre}><Icone nom="refresh-cw" />Réessayer</button></div>}
    </div>
  );
}
