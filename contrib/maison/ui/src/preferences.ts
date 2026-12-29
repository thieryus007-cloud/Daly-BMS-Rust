/** Préférences de la maison, communes à tous les écrans : favoris, noms courts, appareils habituels… (01-architecture.md § 10).
 *  Une seule copie pour toute la page : ce qu'un écran change se voit aussitôt partout. */
import { useCallback, useEffect, useSyncExternalStore } from 'react';

interface Preference { version: number; valeur: unknown }
const ADRESSE = '/api/v1/maison/preferences', ecouteurs = new Set<() => void>();
export const CONFLIT = 'La liste a changé sur un autre écran.';
let toutes: Record<string, Preference> | null = null, lecture: Promise<void> | null = null, file: Promise<unknown> = Promise.resolve();

const abonner = (f: () => void) => { ecouteurs.add(f); return () => { ecouteurs.delete(f); }; };
const poser = (l: Record<string, Preference>) => { toutes = { ...toutes, ...l }; ecouteurs.forEach((f) => f()); };
/** Une réponse partie avant un changement ne le défait pas. */
export const plusRecentes = <P extends { version: number }>(ici: Record<string, P> | null, lues: Record<string, P>): Record<string, P> => Object.fromEntries(Object.entries(lues).filter(([c, p]) => !ici?.[c] || p.version >= ici[c].version));
export function relirePreferences(): Promise<void> {
  lecture ??= fetch(ADRESSE).then(async (r) => { if (r.ok) poser(plusRecentes(toutes, await r.json())); }).catch(() => { /* sans elles, l'écran garde ses valeurs par défaut */ }).finally(() => { lecture = null; });
  return lecture;
}

/** `repli` : ce qui change si un autre écran a écrit entre-temps. Vrai, le changement est refait sur la valeur relue ;
 *  faux, la valeur relue est montrée et le geste est à refaire. */
async function changer<T>(cle: string, vide: T, f: (v: T) => T, repli: boolean): Promise<string | null> {
  if (!toutes) return 'Les préférences n’ont pas pu être lues.';
  for (let essai = 0; essai < 2; essai++) {
    const de = toutes[cle] ?? { version: 0, valeur: vide }, valeur = f(de.valeur as T);
    try {
      const r = await fetch(`${ADRESSE}/${cle}`, { method: 'PUT', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify({ version: de.version, valeur }) }), j = await r.json();
      if (r.ok) { poser({ [cle]: { version: j.version, valeur } }); return null; }
      if (r.status !== 409) return (j.erreur as string) ?? 'Le changement n’a pas été gardé.';
      poser({ [cle]: { version: j.version, valeur: j.valeur } });
      if (!repli) return CONFLIT;
    } catch { return 'Le service ne répond pas.'; }
  }
  return CONFLIT;
}

/** Une préférence, et de quoi la changer ; `null` tant qu'elle n'est pas lue. Deux gestes rapides se suivent, sans se croiser. */
export function usePreference<T>(cle: string, vide: T, repli = true): { valeur: T | null; changer: (f: (v: T) => T) => Promise<string | null> } {
  useEffect(() => { void relirePreferences(); }, []);
  const l = useSyncExternalStore(abonner, () => toutes);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- `vide` est une constante
  const c = useCallback((f: (v: T) => T) => { const p = file.then(() => changer(cle, vide, f, repli)); file = p; return p; }, [cle, repli]);
  return { valeur: l ? ((l[cle]?.valeur as T | undefined) ?? vide) : null, changer: c };
}
const RIEN: string[] = [];
export function useListe(cle: string, repli = true): { liste: string[] | null; changer: (f: (l: string[]) => string[]) => Promise<string | null> } {
  const { valeur, changer: c } = usePreference<string[]>(cle, RIEN, repli);
  return { liste: valeur, changer: c };
}
