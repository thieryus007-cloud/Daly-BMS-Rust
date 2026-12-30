import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';

/** Appui au clavier : la valeur part après ce silence. */
const CLAVIER_MS = 300, SEUIL_PX = 6;
interface Proprietes {
  valeur: number | null; min?: number; max?: number; pas?: number; saut?: number; grandSaut?: number;
  libelle: string; dire: (v: number) => string;
  couleur?: string; haut?: boolean; fin?: boolean; // fin : trait et poignée (position dans un titre)
  teinte?: boolean; desactive?: boolean;
  relatif?: boolean; // la barre part de `min`, pas de zéro (réglages d'un programme)
  surChoix: (v: number) => void; surGlisse?: (v: number | null) => void;
}
export const borner = (v: number, min: number, max: number, pas: number): number => Math.min(max, Math.max(min, Math.round(v / pas) * pas));

/**
 * Curseur : la valeur suit le doigt, l'envoi part au relâcher. Au doigt, il ne se prend qu'après 6 px à
 * l'horizontale : un geste vertical fait défiler la page sans toucher à la lampe.
 */
export function Glisse({ valeur, min = 1, max = 100, pas = 1, saut = 5, grandSaut = 10, libelle, dire, couleur, haut, fin, teinte, relatif, desactive, surChoix, surGlisse }: Proprietes) {
  const ref = useRef<HTMLDivElement>(null), [local, poser] = useState<number | null>(null), geste = useRef<{ x: number; pris: boolean } | null>(null), attente = useRef<{ v: number; id: number } | null>(null);
  const choisir = useRef(surChoix); choisir.current = surChoix;
  const montrer = (v: number | null) => { poser(v); surGlisse?.(v); };
  const partir = () => { const a = attente.current; if (!a) return; clearTimeout(a.id); attente.current = null; choisir.current(a.v); };
  useEffect(() => partir, []); // une valeur choisie au clavier part même si le curseur disparaît
  const v = local ?? valeur, deMin = teinte || relatif, part = v === null ? 0 : deMin ? (v - min) / (max - min || 1) : v / max;
  const lire = (e: PointerEvent) => { const r = ref.current!.getBoundingClientRect(), x = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)); return borner(deMin ? min + x * (max - min) : x * max, min, max, pas); };
  const bas = (e: PointerEvent) => {
    if (desactive || e.button !== 0) return;
    geste.current = { x: e.clientX, pris: e.pointerType === 'mouse' };
    if (geste.current.pris) { ref.current!.setPointerCapture(e.pointerId); montrer(lire(e)); }
  };
  const bouge = (e: PointerEvent) => {
    const g = geste.current;
    if (!g) return;
    if (!g.pris && Math.abs(e.clientX - g.x) > SEUIL_PX) { g.pris = true; ref.current!.setPointerCapture(e.pointerId); }
    if (g.pris) montrer(lire(e));
  };
  const lacher = (e: PointerEvent) => { if (!geste.current) return; geste.current = null; const x = lire(e); montrer(null); surChoix(x); };
  const abandon = () => { geste.current = null; montrer(null); };
  const touche = (e: KeyboardEvent) => {
    const de = v ?? min, vers = ({ ArrowRight: de + saut, ArrowUp: de + saut, ArrowLeft: de - saut, ArrowDown: de - saut, PageUp: de + grandSaut, PageDown: de - grandSaut, Home: min, End: max } as Record<string, number>)[e.key];
    if (vers === undefined || desactive) return;
    e.preventDefault();
    const x = borner(vers, min, max, pas);
    montrer(x);
    if (attente.current) clearTimeout(attente.current.id);
    attente.current = { v: x, id: window.setTimeout(() => { partir(); montrer(null); }, CLAVIER_MS) };
  };
  return (
    <div ref={ref} className={`glisse${haut ? ' haut' : ''}${fin ? ' fin' : ''}${teinte ? ' teinte' : ''}`} role="slider" tabIndex={desactive ? -1 : 0} aria-label={libelle} aria-disabled={desactive || undefined}
      aria-valuemin={min} aria-valuemax={max} aria-valuenow={relatif ? (v ?? min) : Math.max(min, Math.round(v ?? min))} aria-valuetext={v === null || (!teinte && v < min) ? 'éteinte' : dire(v)}
      style={{ '--p': `${(100 * part).toFixed(1)}%`, ...(couleur && { '--g': couleur }) } as CSSProperties}
      onPointerDown={bas} onPointerMove={bouge} onPointerUp={lacher} onPointerCancel={abandon} onKeyDown={touche}>
      {teinte ? v !== null && <b /> : <i />}
    </div>
  );
}
