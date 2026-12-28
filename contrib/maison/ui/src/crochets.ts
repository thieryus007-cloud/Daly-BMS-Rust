/**
 * Crochets React des tableaux de bord. Un composant qui affiche une valeur appelle `usePoint` ou
 * `useSujet` : le flux suit alors ce qui est à l'écran, et lui seul se redessine.
 */
import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react';
import { Commandes, type EtatCommande } from './commande';
import { Direct, type EtatLien } from './direct';
import type { Objet, Sujet, Sujets, Valeur } from './types';

export const direct = new Direct();
export const commandes = new Commandes(direct);
/** Dit un résultat au lecteur d'écran, sans rien montrer. */
export function annoncer(texte: string) { const e = document.getElementById('annonces'); if (e) e.textContent = texte; }
/** Une fois, dans `main.tsx` : ferme le flux d'un onglet caché ou d'une page quittée, le rouvre à son retour. */
export function surveillerOnglet() {
  document.addEventListener('visibilitychange', () => direct.visible(!document.hidden));
  window.addEventListener('pagehide', () => direct.quitter());
  window.addEventListener('pageshow', (e) => { if (e.persisted) direct.visible(true); });
}

export function useSujet<S extends Sujet>(s: S): Sujets[S] | undefined {
  useEffect(() => direct.suivre(s), [s]);
  return useSyncExternalStore(useCallback((f) => direct.ecouter(s, f), [s]), () => direct.lire(s));
}
export function usePoint(id: string): Valeur | undefined {
  useEffect(() => direct.suivre('points'), []);
  return useSyncExternalStore(useCallback((f) => direct.ecouter(`p:${id}`, f), [id]), () => direct.point(id));
}
/** Plusieurs points, par leur identifiant ; la fonction rendue lit la dernière valeur de chacun. */
export function useValeurs(ids: string[]): (id: string) => Valeur | undefined {
  useEffect(() => direct.suivre('points'), []);
  const liste = ids.join(',');
  const abonner = useCallback((f: () => void) => { const fins = liste.split(',').map((i) => direct.ecouter(`p:${i}`, f)); return () => fins.forEach((x) => x()); }, [liste]);
  // Une chaîne : même contenu, même référence.
  useSyncExternalStore(abonner, () => JSON.stringify(ids.map((i) => direct.point(i) ?? null)));
  return (i) => direct.point(i);
}
/** Plusieurs points d'un même appareil, par leur clé. */
export function usePoints(objet: string, cles: string[]): (cle: string) => Valeur | undefined {
  const lire = useValeurs(cles.map((c) => `${objet}/${c}`));
  return (c) => lire(`${objet}/${c}`);
}
export function useObjet(id: string): Objet | undefined { return useSujet('registre')?.objets.find((o) => o.id === id); }
export function useLien(): EtatLien { return useSyncExternalStore(useCallback((f) => direct.ecouter('etat', f), []), () => direct.etat); }

/** « non » : commandes hors service ; « coupe » : liaison perdue, tout est grisé. */
export type Actives = 'oui' | 'coupe' | 'non';
export function useActives(): Actives { const e = useLien(); return !direct.commandes ? 'non' : e === 'direct' ? 'oui' : 'coupe'; }

/** État de la commande d'un point, et la fonction qui l'envoie (`ms` : gestes regroupés). */
export function useCommande(objet: string, cle: string, ms = 0): [EtatCommande, (valeur: unknown) => void] {
  const etat = useSyncExternalStore(useCallback((f) => commandes.ecouter(objet, cle, f), [objet, cle]), () => commandes.etat(objet, cle));
  const envoyer = useCallback((v: unknown) => { if (ms) commandes.regrouper(ms, objet, cle, v); else void commandes.envoyer(objet, cle, v); }, [objet, cle, ms]);
  return [etat, envoyer];
}

/** Heure du Pi5 (ms), à `pas` près : une seule minuterie par pas pour toute la page, arrêtée quand rien ne l'utilise. */
const horloges = new Map<number, { abonnes: Set<() => void>; id: number }>();
export function useMaintenant(pas = 1000): number {
  const abonner = useCallback((f: () => void) => {
    const h = horloges.get(pas) ?? { abonnes: new Set<() => void>(), id: 0 };
    if (!h.abonnes.size) h.id = window.setInterval(() => h.abonnes.forEach((g) => g()), pas);
    h.abonnes.add(f); horloges.set(pas, h);
    return () => { h.abonnes.delete(f); if (!h.abonnes.size) window.clearInterval(h.id); };
  }, [pas]);
  return useSyncExternalStore(abonner, () => Math.floor((Date.now() + direct.decalage) / pas) * pas);
}

/** Largeur et hauteur d'un élément, pour un dessin SVG à l'échelle 1. */
export function useTaille<T extends Element>(): [RefObject<T>, { l: number; h: number }] {
  const ref = useRef<T>(null), [t, setT] = useState({ l: 0, h: 0 });
  useEffect(() => {
    if (!ref.current) return;
    const o = new ResizeObserver(([e]) => { const l = Math.round(e.contentRect.width), h = Math.round(e.contentRect.height); setT((a) => (a.l === l && a.h === h ? a : { l, h })); });
    o.observe(ref.current);
    return () => o.disconnect();
  }, []);
  return [ref, t];
}

export interface Historique {
  debut: number; fin: number; pas_s: number; sans_historique: string[];
  series: { point: string; unite: string | null; type: string; valeurs: [number, number | string | boolean | null][] }[];
}
/** Courbes d'un ou plusieurs points sur les `heures` dernières heures ; garde les anciennes pendant un rechargement. */
export function useHistorique(points: string[], heures: number, max = 400): { donnees: Historique | null; erreur: string | null } {
  const [r, setR] = useState<{ donnees: Historique | null; erreur: string | null }>({ donnees: null, erreur: null });
  const liste = points.join(','), minute = useMaintenant(60000);
  useEffect(() => {
    if (!liste) return;
    const c = new AbortController(), fin = minute + 60000, q = new URLSearchParams({ points: liste, debut: String(fin - heures * 3600000), fin: String(fin), max: String(max) });
    fetch(`/api/v1/maison/historique?${q}`, { signal: c.signal })
      .then(async (x) => (x.ok ? setR({ donnees: await x.json(), erreur: null }) : setR((a) => ({ ...a, erreur: 'La courbe n’a pas pu être lue.' }))))
      .catch(() => { if (!c.signal.aborted) setR((a) => ({ ...a, erreur: 'Le service ne répond pas.' })); });
    return () => c.abort();
  }, [liste, heures, max, minute]);
  return r;
}
