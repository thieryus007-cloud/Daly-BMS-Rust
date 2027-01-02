/** Recherche dans toute la maison, sans réseau : fonctions pures (docs/dashboards/ecrans/13-plus-recherche-telephone.md § 3). */
import { THEMES } from './ecrans/automatismes/calculs';
import { iconeDe } from './presenter';
import type { Automatisme, Genre, Objet, Registre } from './types';

export type GenreEntree = 'action' | 'piece' | 'ecran' | 'appareil' | 'automatisme' | 'page';
/** `texte` et `mots` : ce qui se cherche, `dansNom` ce qui compte le plus (un appareil se nomme aussi par sa pièce) ; `nom` : ce qui s'affiche ; `id` : objet, zone, automatisme, chemin ou adresse. */
export interface Entree { cle: string; genre: GenreEntree; id: string; nom: string; sous: string; icone: string; texte: string; mots: string[]; dansNom: string[] }
export const GENRE_DIT: Record<GenreEntree, string> = { action: 'Action', piece: 'Pièce', ecran: 'Écran', appareil: 'Appareil', automatisme: 'Automatisme', page: 'Page existante' };
const RANG: GenreEntree[] = ['action', 'piece', 'ecran', 'appareil', 'automatisme', 'page'];
const QUOI: Record<Genre, string> = {
  lampe: 'Lampe', prise: 'Prise', presence: 'Présence', climat: 'Température', fumee: 'Détecteur de fumée', fuite: 'Détecteur de fuite', air: 'Qualité de l’air', bouton: 'Bouton', mouvement: 'Mouvement', enceinte: 'Enceinte', clim: 'Climatiseur', eau: 'Chauffe-eau', batterie: 'Batterie', solaire: 'Chargeur solaire',
  energie: 'Énergie', acces: 'Accès', camera: 'Caméra',
};
/** Qui dit l'un trouve l'autre. */
const SYNONYMES = [['salle de bain', 'sdb', 'bain'], ['climatiseur', 'climatisation', 'clim'], ['refrigerateur', 'frigo'], ['chauffe eau', 'eau chaude', 'ballon'], ['batterie', 'bms'], ['chargeur solaire', 'mppt'], ['lumiere', 'lampe']];
const VIDES = new Set(['de', 'du', 'des', 'la', 'le', 'les', 'l', 'd', 'un', 'une', 'et', 'a', 'au']);

export const plat = (t: string): string => t.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/œ/g, 'oe').replace(/[^a-z0-9]+/g, ' ').trim();
const etendre = (t: string): string => { const p = ` ${plat(t)} `; return p + SYNONYMES.filter((g) => g.some((m) => p.includes(` ${m}`))).map((g) => g.join(' ')).join(' '); };
export function entree(genre: GenreEntree, id: string, nom: string, sous: string, icone: string, autres = '', aussi = ''): Entree {
  const n = etendre(`${nom} ${aussi}`), texte = etendre(`${nom} ${sous} ${autres}`);
  return { cle: `${genre}:${id}`, genre, id, nom, sous, icone, texte, mots: texte.split(' ').filter(Boolean), dansNom: n.split(' ').filter(Boolean) };
}

/** Chaque mot doit s'y trouver ; un nombre vaut un nombre entier : « 2 » ne trouve pas « 32 ». */
function points(x: Entree, voulus: string[], tout: string): number {
  let n = plat(x.nom).startsWith(tout) ? 4 : 0;
  for (const m of voulus) {
    const nombre = /^\d+$/.test(m), va = (l: string[]) => l.some((w) => (nombre ? w === m : w.startsWith(m)));
    const p = va(x.dansNom) ? 3 : va(x.mots) ? 2 : !nombre && m.length > 2 && x.texte.includes(m) ? 1 : 0;
    if (!p) return 0;
    n += p;
  }
  return n;
}
export function chercher(texte: string, index: Entree[], max = 12): Entree[] {
  const tout = plat(texte), tous = tout.split(' ').filter(Boolean), pleins = tous.filter((m) => !VIDES.has(m)), voulus = pleins.length ? pleins : tous;
  if (!voulus.length) return [];
  return index.map((x) => ({ x, n: points(x, voulus, tout) })).filter((l) => l.n > 0)
    .sort((a, b) => b.n - a.n || RANG.indexOf(a.x.genre) - RANG.indexOf(b.x.genre) || a.x.nom.localeCompare(b.x.nom, 'fr', { numeric: true })).slice(0, max).map((l) => l.x);
}

export function lieuDit(o: Objet, r: Registre): string {
  const z = r.zones.find((x) => x.id === o.lieu), e = z && r.etages.find((x) => x.id === z.etage);
  return !z ? 'Sans lieu' : z.exterieur || !e ? z.nom : `${e.nom}, ${z.nom.toLowerCase()}`;
}
export const indexerAppareils = (r: Registre): Entree[] => r.objets.filter((o) => !o.masque).map((o) => entree('appareil', o.id, o.court, `${QUOI[o.genre]} · ${lieuDit(o, r)}`, iconeDe(o), o.nom, r.zones.filter((z) => z.id === o.lieu).map((z) => `${z.court} ${z.nom}`).join('')));

/** Onglets d'un écran : la recherche y mène directement. */
export const ONGLETS: [chemin: string, nom: string, icone: string][] = [
  ['/energie/jour', 'Énergie du jour', 'zap'], ['/energie/historique', 'Historique de l’énergie', 'zap'], ['/energie/batteries', 'Batteries', 'battery-charging'], ['/energie/solaire', 'Solaire', 'sun'],
  ['/energie/usages', 'Usages', 'plug'], ['/energie/synoptique', 'Synoptique', 'zap'], ['/securite/journal', 'Journal de la maison', 'shield'],
];
export interface Fixes { ecrans: { chemin: string; titre: string; icone: string }[]; pages: [groupe: string, pages: [nom: string, adresse: string][]][]; actions: [id: string, nom: string, sous: string, icone: string][] }
export function indexer(r: Registre | undefined, automatismes: Automatisme[] | undefined, f: Fixes): Entree[] {
  return [
    ...f.actions.map(([id, nom, sous, icone]) => entree('action', id, nom, sous, icone)),
    ...(r?.zones.map((z) => entree('piece', z.id, z.court, r.etages.find((e) => e.id === z.etage)?.nom ?? 'Dehors', 'layers', z.nom)) ?? []),
    ...f.ecrans.map((e) => entree('ecran', e.chemin, e.titre, '', e.icone)), ...ONGLETS.map(([c, n, i]) => entree('ecran', c, n, '', i)),
    ...(r ? indexerAppareils(r) : []),
    ...(automatismes?.filter((a) => a.etat !== 'inactif' || a.pausable).map((a) => entree('automatisme', a.id, a.nom, THEMES.find((t) => t[0] === a.theme)?.[1] ?? '', 'workflow', 'automatisme')) ?? []),
    ...f.pages.flatMap(([g, l]) => l.map(([nom, adresse]) => entree('page', adresse, nom, `Page existante, ${g.toLowerCase()}`, 'external-link'))),
  ];
}
/** Champ vide : les derniers choix, puis les écrans. */
export function sansTexte(index: Entree[], derniers: string[], max = 9): Entree[] {
  const l = derniers.map((c) => index.find((x) => x.cle === c)).filter((x): x is Entree => !!x);
  return [...l, ...index.filter((x) => x.genre === 'ecran' && !l.includes(x))].slice(0, max);
}
