import * as Onglets from '@radix-ui/react-tabs';
import { useState } from 'react';

type Choix<T extends string> = readonly (readonly [T, string])[];

/** Choix gardé dans ce navigateur sous `cle`. */
export function useChoix<T extends string>(cle: string, valeurs: Choix<T>): [T, (v: T) => void] {
  const [v, setV] = useState<T>(() => {
    try { const g = localStorage.getItem(cle); if (valeurs.some(([x]) => x === g)) return g as T; } catch { /* navigation privée */ }
    return valeurs[0][0];
  });
  return [v, (x) => { setV(x); try { localStorage.setItem(cle, x); } catch { /* idem */ } }];
}

export function Segments<T extends string>({ valeurs, actif, surChoix, libelle, classe = '' }: { valeurs: Choix<T>; actif: T; surChoix: (v: T) => void; libelle: string; classe?: string }) {
  return (
    <Onglets.Root value={actif} onValueChange={(v) => surChoix(v as T)} className={classe || undefined} asChild={false}>
      <Onglets.List className="segments" aria-label={libelle}>
        {valeurs.map(([v, t]) => <Onglets.Trigger key={v} value={v}>{t}</Onglets.Trigger>)}
      </Onglets.List>
    </Onglets.Root>
  );
}
