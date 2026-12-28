import { nomBlanc, nomCouleur, pastille } from '../couleurs';
import { nombre } from '../format';
import { Glisse } from './Glisse';

const BLANCS = [[2700, 'Chaud'], [4000, 'Neutre'], [6000, 'Froid']] as const;
const kelvins = (k: number) => `${nombre(Math.round(k / 100) * 100)}\u00a0K`;

/** Blancs d'une lampe, bornés par ce qu'elle sait faire. `valeur` : `null` si elle est en couleur. */
export function Teinte({ valeur, min, max, nom, desactive, surChoix }: { valeur: number | null; min: number; max: number; nom: string; desactive?: boolean; surChoix: (k: number) => void }) {
  const borne = (k: number) => Math.min(max, Math.max(min, k));
  return (
    <div className="col" style={{ gap: 8 }}>
      <div className="ligne petit"><span className="fort">Teinte</span><span className="pousse tab">{valeur === null ? '' : `${kelvins(valeur)}, ${nomBlanc(valeur)}`}</span></div>
      <Glisse teinte haut valeur={valeur} min={min} max={max} pas={100} saut={100} grandSaut={500} libelle={`${nom}, teinte de blanc`} dire={(k) => `${Math.round(k)} kelvins, ${nomBlanc(k)}`} desactive={desactive} surChoix={surChoix} />
      <div className="segments choix" role="group" aria-label="Blancs">
        {BLANCS.map(([k, t]) => <button key={k} type="button" disabled={desactive} aria-pressed={valeur !== null && Math.abs(valeur - borne(k)) < 150} onClick={() => surChoix(borne(k))}>{t}</button>)}
      </div>
    </div>
  );
}

const TEINTES = Array.from({ length: 12 }, (_, i) => i * 30);
/** Douze couleurs, pour une lampe qui en a. */
export function Couleur({ teinte, saturation, nom, desactive, surChoix, surBlanc }: { teinte: number | null; saturation: number | null; nom: string; desactive?: boolean; surChoix: (v: { hue: number; saturation: number }) => void; surBlanc: () => void }) {
  return (
    <div className="col" style={{ gap: 8 }}>
      <div className="ligne petit"><span className="fort">Couleur</span><span className="pousse">{teinte === null ? 'blanc' : (nomCouleur(teinte, saturation) ?? 'pâle')}</span></div>
      <div className="pastilles" role="group" aria-label={`${nom}, couleur`}>
        {TEINTES.map((h) => { const ecart = teinte === null ? 99 : Math.abs(((teinte - h + 540) % 360) - 180); return <button key={h} type="button" disabled={desactive} aria-label={`${nomCouleur(h, 80)}, ${h} degrés`} title={nomCouleur(h, 80) ?? ''} aria-pressed={ecart < 15} style={{ background: pastille(h) }} onClick={() => surChoix({ hue: h, saturation: 80 })} />; })}
        <button type="button" className="btn" disabled={desactive} aria-pressed={teinte === null} onClick={surBlanc}>Blanc</button>
      </div>
    </div>
  );
}
