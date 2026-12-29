import { useState } from 'react';
import { Icone } from '../../composants/Icone';
import { usePreference } from '../../preferences';
import type { Camera } from '../../types';
import { PAS, tourner } from './calculs';

export interface Choix { coupees: boolean; angles?: Record<string, number> }
export const CHOIX: Choix = { coupees: false };

/** Réglage d'une caméra, le même pour tous les écrans : elle se fixe rarement bien droite. */
export function Orientation({ c }: { c: Camera }) {
  const { changer } = usePreference<Choix>('cameras', CHOIX), [faute, setFaute] = useState<string | null>(null);
  // L'angle affiché vient du flux ; le calcul part du choix gardé, pour que deux appuis rapides comptent bien deux fois.
  const mettre = (f: (a: number) => number) => void changer((p) => ({ ...p, angles: { ...p.angles, [c.id]: f(p.angles?.[c.id] ?? 0) } })).then(setFaute);
  return (
    <section className="reglage-c" aria-label="Réglages de la caméra">
      <h3>Réglages</h3>
      <div className="ligne">
        <span className="col" style={{ gap: 0 }}><span>Orientation</span><span className="petit att">Sur tous les écrans.</span></span>
        <span className="ligne pousse">
          {c.angle !== 0 && <button type="button" className="btn nu" onClick={() => mettre(() => 0)}>Remettre droite</button>}
          <button type="button" className="btn carre" aria-label="Tourner de 45° vers la gauche" title="Vers la gauche" onClick={() => mettre((a) => tourner(a, -PAS))}><Icone nom="rotate-ccw" /></button>
          <output className="tab fort">{c.angle}°</output>
          <button type="button" className="btn carre" aria-label="Tourner de 45° vers la droite" title="Vers la droite" onClick={() => mettre((a) => tourner(a, PAS))}><Icone nom="rotate-cw" /></button>
        </span>
      </div>
      {faute && <p className="petit defaut" role="alert">{faute}</p>}
    </section>
  );
}
