import { useEffect, useMemo, useRef, useState } from 'react';
import { Glisse } from '../../composants/Glisse';
import { Icone } from '../../composants/Icone';
import { useMaintenant, useSujet } from '../../crochets';
import { pourcent, puissance } from '../../format';
import type { Piece, Registre } from '../../types';
import type { Sommaire } from './etages';
import { energieA, instantEnMots, paquets, PAS, piecesA, points, QUART_MS, sources, type Series } from './temps';

/** Un quart d'heure toutes les 180 ms : une journée en 17 s. */
const IMAGE_MS = 180;
export interface Instant { pas: number; choisir: (pas: number) => void; joue: boolean; jouer: (oui: boolean) => void; t: number; maintenant: number; pieces: Record<string, Piece>; lit: boolean; erreur: string | null }

/** Instant montré par la maquette : `pas` en quarts d'heure, zéro pour maintenant. L'historique n'est lu qu'au premier geste. */
export function useInstant(s: Sommaire, registre: Registre, direct: Record<string, Piece>): Instant {
  const [pas, setPas] = useState(0), [joue, setJoue] = useState(false), [voulu, setVoulu] = useState(false), [series, setSeries] = useState<Series | null>(null), [erreur, setErreur] = useState<string | null>(null);
  const maintenant = useMaintenant(QUART_MS), clim = useSujet('clim'), de = useMemo(() => sources(registre, [...new Set(s.noms.map((n) => n.piece))]), [registre, s]), liste = points(de).join(',');
  useEffect(() => {
    if (!voulu || !liste) return;
    const c = new AbortController(), fin = maintenant + QUART_MS, debut = maintenant - (PAS + 1) * QUART_MS;
    Promise.all(paquets(liste.split(',')).map(async (l) => {
      const r = await fetch(`/api/v1/maison/historique?${new URLSearchParams({ points: l.join(','), debut: String(debut), fin: String(fin), max: '200' })}`, { signal: c.signal });
      if (!r.ok) throw new Error(String(r.status));
      return ((await r.json()) as { series: { point: string; valeurs: [number, unknown][] }[] }).series;
    })).then((x) => { setSeries(Object.fromEntries(x.flat().map((u) => [u.point, u.valeurs]))); setErreur(null); }).catch(() => { if (!c.signal.aborted) setErreur('Les mesures passées ne se lisent pas.'); });
    return () => c.abort();
  }, [voulu, liste, maintenant]);
  useEffect(() => {
    if (!joue) return;
    const id = window.setInterval(() => setPas((p) => { if (p >= PAS) { setJoue(false); return p; } return p + 1; }), IMAGE_MS);
    return () => window.clearInterval(id);
  }, [joue]);
  const t = maintenant + pas * QUART_MS;
  return {
    pas, joue, t, maintenant, erreur, lit: voulu && !series && !erreur, pieces: pas === 0 && !joue ? direct : piecesA(de, series ?? {}, clim?.prevues ?? [], t, maintenant),
    choisir: (p) => { setVoulu(true); setJoue(false); setPas(p); }, jouer: (oui) => { setVoulu(true); if (oui && pas >= PAS) setPas(-PAS); else if (oui && pas === 0) setPas(-PAS); setJoue(oui); },
  };
}

/** Le curseur du temps, d'hier à demain, et l'énergie de la maison à cet instant. */
export function Temps({ i }: { i: Instant }) {
  // La maquette suit déjà le geste : son dernier envoi, retardé au clavier, ne doit pas défaire un « Maintenant ».
  const suivi = useRef(false), [glisse, setGlisse] = useState<number | null>(null), ruban = useSujet('ruban'), ici = i.pas === 0 && !i.joue && glisse === null, e = energieA(ruban, i.t), dire = (p: number) => (p === 0 ? 'Maintenant' : instantEnMots(i.maintenant + p * QUART_MS, i.maintenant));
  return (
    <div className="temps-m">
      <button type="button" className="btn carre" aria-label={i.joue ? 'Arrêter le défilement' : 'Faire défiler d’hier à demain'} onClick={() => i.jouer(!i.joue)}><Icone nom={i.joue ? 'pause' : 'play'} /></button>
      <div className="col">
        <div className="ligne"><b className="tab">{dire(glisse ?? i.pas)}</b>
          {!ici && e && <span className="petit att tab">Soleil {puissance(e.soleil_w)} · Maison {puissance(e.maison_w)} · Batterie {pourcent(e.soc_pct)}</span>}
          {i.lit && <span className="petit att">Lecture des mesures…</span>}{i.erreur && <span className="petit att">{i.erreur}</span>}
          {!ici && <button type="button" className="btn pousse" onClick={() => { setGlisse(null); i.choisir(0); }}>Maintenant</button>}
        </div>
        <Glisse valeur={i.pas} min={-PAS} max={PAS} saut={1} grandSaut={12} relatif libelle="Instant montré" dire={dire} surChoix={(p) => { if (!suivi.current) i.choisir(p); suivi.current = false; }} surGlisse={(p) => { setGlisse(p); if (p !== null) { suivi.current = true; i.choisir(p); } }} />
        <div className="bornes-m petit att" aria-hidden><span>Hier</span><span>Maintenant</span><span>Demain</span></div>
      </div>
    </div>
  );
}
