import { useEffect, useRef, useState } from 'react';
import { Silhouette } from '../../composants/Silhouette';
import { envoyer } from '../../envoi';
import { nombre } from '../../format';
import { useLecture } from '../../lecture';
import type { Lecteur } from '../../types';
import { attente, calee, caler, ligneA, type Calage } from './calage';

interface Mots { etat: 'synchro' | 'texte' | 'instrumental' | 'absentes' | 'inconnu'; texte: string | null; lignes: { ms: number; texte: string }[]; decalage_ms: number }
const SANS = { instrumental: 'Titre instrumental.', inconnu: 'Artiste inconnu : les paroles ne peuvent pas être cherchées.' } as Record<string, string>;
/** Un cinquième de seconde d'avance : le temps de lire la ligne. Défilement laissé à la main 5 s après un geste. */
const AVANCE_MS = 200, MAIN_MS = 5000, DECALAGE_MAX_MS = 30000;

/** Paroles du titre en cours (LRCLIB). Rien n'est cherché tant que ce volet est fermé. */
export function Paroles({ l }: { l: Lecteur }) {
  const id = l.titre?.id ?? null, [essai, setEssai] = useState(0), { donnees: m, erreur } = useLecture<Mots>(id === null ? null : `musique/paroles/${id}`, 1440, essai);
  if (id === null) return <p className="att">Aucun titre de la bibliothèque en lecture.</p>;
  if (erreur && !m) return <div className="col" style={{ gap: 10 }}><p className="att" role="alert">Recherche impossible. {erreur}</p><button type="button" className="btn" onClick={() => setEssai(essai + 1)}>Réessayer</button></div>;
  if (!m) return <><p className="att">Recherche des paroles…</p><Silhouette hauteur={140} /></>;
  if (m.etat === 'texte') return <div className="texte-m" tabIndex={0} role="region" aria-label="Texte">{m.texte}</div>;
  if (m.etat !== 'synchro' || !m.lignes.length) return <p className="att">{SANS[m.etat] ?? 'Pas de paroles trouvées pour ce titre.'}</p>;
  return <Minutees key={id} id={id} l={l} m={m} />;
}

function Minutees({ id, l, m }: { id: number; l: Lecteur; m: Mots }) {
  const joue = l.etat === 'lecture', [decalage, setDecalage] = useState(m.decalage_ms), [garde, setGarde] = useState(true), [ici, setIci] = useState(-1);
  const cale = useRef<Calage | null>(null), zone = useRef<HTMLDivElement>(null), main = useRef(0);
  // La position se relit à l'instant utile, puis de loin en loin, et dès que l'enceinte annonce un changement.
  useEffect(() => {
    if (!joue) return;
    let minuterie = 0, fini = false;
    const lire = async () => {
      const envoi = Date.now(); let dans = 5000;
      try {
        const r = await fetch('/api/v1/maison/musique/position'), j = await r.json() as { titre: number | null; lecture: boolean; position_ms: number };
        if (fini) return;
        if (r.ok && j.titre === id && j.lecture) { cale.current = caler(cale.current, j.position_ms, envoi, Date.now()); dans = attente(cale.current, Date.now()); }
      } catch { /* nouvel essai dans 5 s */ }
      if (!fini) minuterie = window.setTimeout(lire, dans);
    };
    void lire();
    return () => { fini = true; clearTimeout(minuterie); };
  }, [id, joue, l.position_ms]);
  useEffect(() => {
    const avancer = () => { const p = joue ? (cale.current ? calee(cale.current, Date.now()) : null) : l.position_ms; if (p !== null) setIci(ligneA(m.lignes, p - decalage + AVANCE_MS)); };
    avancer();
    const t = window.setInterval(avancer, 100);
    return () => clearInterval(t);
  }, [m, joue, decalage, l.position_ms]);
  useEffect(() => {
    const z = zone.current, e = z?.children[ici] as HTMLElement | undefined;
    if (z && e && Date.now() - main.current > MAIN_MS) z.scrollTo({ top: e.offsetTop - (z.clientHeight - e.offsetHeight) / 2, behavior: matchMedia('(prefers-reduced-motion:reduce)').matches ? 'auto' : 'smooth' });
  }, [ici]);
  const decaler = async (d: number) => { const n = decalage + d; if (Math.abs(n) > DECALAGE_MAX_MS) return; setDecalage(n); setGarde(!(await envoyer('POST', `musique/paroles/${id}`, { decalage_ms: n })).erreur); };
  const touche = () => { main.current = Date.now(); };
  return (
    <>
      <div ref={zone} className="lignes-m" tabIndex={0} role="region" aria-label="Texte" onWheel={touche} onTouchMove={touche} onKeyDown={touche}>{m.lignes.map((x, i) => <p key={i} aria-current={i === ici || undefined}>{x.texte || '♪'}</p>)}</div>
      <div className="ligne petit decaler"><button type="button" className="btn" aria-label="Paroles plus tôt de 0,5 s" onClick={() => void decaler(-500)}>Plus tôt</button><span className="att tab" aria-live="polite">{garde ? `${decalage > 0 ? '+' : ''}${nombre(decalage / 1000, 1)} s` : 'non gardé'}</span><button type="button" className="btn" aria-label="Paroles plus tard de 0,5 s" onClick={() => void decaler(500)}>Plus tard</button></div>
    </>
  );
}
