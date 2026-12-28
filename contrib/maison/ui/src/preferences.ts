/** Préférences de la maison, communes à tous les écrans : listes de favoris, d'appareils habituels… (02-donnees.md § 5). */
import { useCallback, useEffect, useState } from 'react';

interface Preference<T> { version: number; valeur: T }
const ADRESSE = '/api/v1/maison/preferences';

/** Une liste d'identifiants, et de quoi la changer. Une liste modifiée ailleurs entre-temps est relue, puis le changement refait. */
export function useListe(cle: string): { liste: string[] | null; changer: (f: (l: string[]) => string[]) => Promise<string | null> } {
  const [p, setP] = useState<Preference<string[]> | null>(null);
  useEffect(() => {
    const c = new AbortController();
    fetch(ADRESSE, { signal: c.signal }).then((r) => r.json()).then((l) => setP(l[cle] ?? { version: 0, valeur: [] })).catch(() => { /* sans elles, l'écran garde ses valeurs par défaut */ });
    return () => c.abort();
  }, [cle]);
  const changer = useCallback(async (f: (l: string[]) => string[]) => {
    let de = p;
    for (let essai = 0; de && essai < 2; essai++) {
      const valeur = f(de.valeur);
      try {
        const r = await fetch(`${ADRESSE}/${cle}`, { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ version: de.version, valeur }) }), j = await r.json();
        if (r.ok) { setP({ version: j.version, valeur }); return null; }
        if (r.status !== 409) return (j.erreur as string) ?? 'Le changement n’a pas été gardé.';
        de = { version: j.version, valeur: j.valeur };
      } catch { return 'Le service ne répond pas.'; }
    }
    return de ? 'La liste a changé sur un autre écran.' : 'La liste n’a pas pu être lue.';
  }, [cle, p]);
  return { liste: p?.valeur ?? null, changer };
}
