/** Écrans muraux : profils, pénombre, décalage, cases du pied. Fonctions pures (docs/dashboards/ecrans/12-kiosque.md). */
import { heure, hhmm, minuit, pourcent, puissance, temperature } from '../../format';
import { presenter } from '../../presenter';
import type { Acces, Objet, Registre, Synthese, Valeur } from '../../types';

export type NomProfil = 'salon' | 'entree' | 'chambre';
export interface Profil { nom: string; lieu: string | null; pied: Quoi[]; penombre: { de: string; a: string }; commandes: boolean }
export const CASES = {
  soleil: 'Soleil', maison: 'Consommation', batterie: 'Batterie', eau: 'Eau chaude', lave_linge: 'Lave-linge', dehors: 'Dehors', passage: 'Dernier passage', lumieres: 'Lumières allumées', garage: 'Garage', lampe: 'Lampe de la pièce',
  clim: 'Climatiseur de la pièce', musique: 'Musique',
} as const;
export type Quoi = keyof typeof CASES;
const NUIT = { de: '22:30', a: '06:30' };
export const PROFILS: Record<NomProfil, Profil> = {
  salon: { nom: 'Salon', lieu: null, pied: ['soleil', 'maison', 'eau', 'lave_linge'], penombre: NUIT, commandes: true },
  entree: { nom: 'Entrée', lieu: null, pied: ['dehors', 'passage', 'lumieres', 'garage'], penombre: NUIT, commandes: true },
  chambre: { nom: 'Chambre', lieu: 'etage-3-chambre-1', pied: ['lampe', 'clim', 'dehors', 'batterie'], penombre: NUIT, commandes: true },
};
export const NOMS = Object.keys(PROFILS) as NomProfil[];
export type Gardes = Partial<Record<NomProfil, Partial<Profil>>>;

const horaire = (t: unknown): t is string => typeof t === 'string' && /^([01]\d|2[0-3]):[0-5]\d$/.test(t);
/** Profil gardé, complété par ses valeurs d'origine ; ce qui n'est pas connu est ignoré. */
export function profil(gardes: Gardes | null, nom: NomProfil): Profil {
  const d = PROFILS[nom], g = gardes?.[nom] ?? {}, pied = Array.isArray(g.pied) ? g.pied.filter((x) => x in CASES).slice(0, 4) : [], n = g.penombre;
  return { nom: g.nom || d.nom, lieu: g.lieu ?? d.lieu, pied: pied.length ? pied : d.pied, penombre: horaire(n?.de) && horaire(n?.a) ? n : d.penombre, commandes: g.commandes !== false };
}

/** Entre les deux heures, minuit compris ; deux heures égales : jamais. */
export function penombre(ts: number, { de, a }: Profil['penombre']): boolean {
  const h = hhmm(ts);
  return de < a ? h >= de && h < a : de > a ? h >= de || h < a : false;
}
const PAS_MS = 300000;
/** Douze positions sur un cercle, une toutes les cinq minutes : 3 px du centre, 6 px d'un bord à l'autre. */
export function decalage(ts: number): [x: number, y: number] {
  const a = ((Math.floor(ts / PAS_MS) % 12) * Math.PI) / 6;
  return [Math.round(3 * Math.cos(a) * 10) / 10, Math.round(3 * Math.sin(a) * 10) / 10];
}
/** Prochain 04:00 après `ts`. */
export function rechargement(ts: number): number {
  for (const j of [0, 1]) { const d = new Date(minuit(ts, j)); d.setHours(4); if (d.getTime() > ts) return d.getTime(); }
  return ts + 86400000;
}
/** « Réveil à 07:00 », « Réveil demain 07:00 », « Réveil lundi 07:00 ». */
export function reveil(ts: number | null | undefined, maintenant: number): string | null {
  if (!ts) return null;
  if (ts < minuit(maintenant, 1)) return `Réveil à ${hhmm(ts)}`;
  return `Réveil ${ts < minuit(maintenant, 2) ? 'demain' : new Date(ts).toLocaleDateString('fr-FR', { weekday: 'long' })} ${hhmm(ts)}`;
}
const vers = (ts: number, maintenant: number) => `${ts < minuit(maintenant, 1) ? '' : 'demain '}vers ${hhmm(ts)}`;
/** « pleine vers 14:30 », « au plus bas 72 % demain vers 09:30 ». */
export function avenir(e: Synthese['energie'], maintenant: number): string {
  if (e.pleine_ts && e.pleine_ts > maintenant) return `pleine ${vers(e.pleine_ts, maintenant)}`;
  return e.bas && e.bas.ts > maintenant ? `au plus bas ${pourcent(e.bas.soc_pct)} ${vers(e.bas.ts, maintenant)}` : (e.soc_pct ?? 0) >= 99.5 ? 'pleine' : '';
}

/** `vers` : une adresse ; `objet` : sa feuille ; `geste` : ce qui se commande sur la case. */
export interface Case { icone: string; couleur: string; nom: string; valeur: string; sous?: string; marche?: boolean; vers?: string; objet?: Objet; geste?: 'eteindre' | 'interrupteur' }
export interface Contexte { s: Synthese; r: Registre; acces: Acces | undefined; lire: (id: string) => Valeur | undefined; allumees: number; lieu: string | null; maintenant: number }
/** Appareil d'une case ; la chambre prend ceux de sa pièce. */
export function objetDe(q: Quoi, r: Registre, lieu: string | null): Objet | undefined {
  const l = r.objets.filter((o) => !o.masque), ici = l.filter((o) => o.lieu === lieu);
  return q === 'eau' ? l.find((o) => o.genre === 'eau') : q === 'lave_linge' ? l.find((o) => o.id === 'matter:3') : q === 'musique' ? l.find((o) => o.genre === 'enceinte') : q === 'lampe' || q === 'clim' ? ici.find((o) => o.genre === q) : undefined;
}
const GARAGE = { pret: ['Prêt', 'position non mesurée'], injoignable: ['Injoignable', undefined], inconnu: ['Pas de nouvelles', undefined] } as const;
/** Une case du pied ; `null` : rien à en dire dans cette maison (aucune lampe dans la pièce, par exemple). */
export function caseDe(q: Quoi, c: Contexte): Case | null {
  const { s, r, maintenant } = c, e = s.energie, o = objetDe(q, r, c.lieu), p = o && presenter(o, (k) => c.lire(`${o.id}/${k}`), maintenant), marche = !!p?.classes.includes('marche');
  switch (q) {
    case 'soleil': return { icone: 'sun', couleur: '--m-solaire', nom: 'Soleil', valeur: puissance(e.soleil_w), vers: '/energie/solaire' };
    case 'maison': return { icone: 'house', couleur: '--m-maison', nom: 'Maison', valeur: puissance(e.maison_w), vers: '/energie/usages' };
    case 'batterie': return { icone: 'battery-charging', couleur: '--m-batterie', nom: 'Batterie', valeur: pourcent(e.soc_pct), sous: e.pleine_ts && e.pleine_ts > maintenant ? avenir(e, maintenant) : e.bas ? `au plus bas ${pourcent(e.bas.soc_pct)}` : undefined, vers: '/energie/batteries' };
    case 'dehors': return { icone: 'thermometer', couleur: '--m-frais', nom: 'Dehors', valeur: temperature(s.dehors.temperature_c), sous: s.dehors.humidite_pct === null ? undefined : `${pourcent(s.dehors.humidite_pct)} d’humidité`, vers: '/confort' };
    case 'passage': {
      const l = r.zones.flatMap((z) => (s.pieces[z.id] ? [{ nom: z.court, p: s.pieces[z.id] }] : [])), ici = l.filter((x) => x.p.presence), der = l.filter((x) => x.p.dernier_passage).sort((a, b) => b.p.dernier_passage! - a.p.dernier_passage!)[0];
      const x = ici[0] ?? der;
      return { icone: 'footprints', couleur: '--s-proc-marche', nom: ici.length ? 'Quelqu’un' : 'Dernier passage', valeur: x?.nom ?? '—', sous: ici.length > 1 ? `et ${ici.length - 1} autre${ici.length > 2 ? 's' : ''} pièce${ici.length > 2 ? 's' : ''}` : ici.length ? 'en ce moment' : x ? heure(x.p.dernier_passage, maintenant) : undefined, vers: '/securite' };
    }
    case 'lumieres': return { icone: 'lightbulb', couleur: '--s-proc-marche', nom: 'Lumières', valeur: c.allumees ? `${c.allumees} allumée${c.allumees > 1 ? 's' : ''}` : 'Éteintes', marche: c.allumees > 0, vers: '/lumieres', geste: c.allumees ? 'eteindre' : undefined };
    case 'garage': { const [valeur, sous] = GARAGE[c.acces?.porte.etat ?? 'inconnu']; return { icone: 'warehouse', couleur: '--m-autres', nom: 'Garage', valeur, sous, vers: '/securite' }; }
    default: {
      if (!o || !p) return null;
      const [couleur, nom] = { eau: ['--m-eau', 'Eau chaude'], lave_linge: ['--m-electro', 'Lave-linge'], lampe: ['--s-proc-marche', 'Lampe'], clim: ['--m-clim', 'Climatiseur'], musique: ['--m-clim', 'Musique'] }[q];
      const conseil = q === 'lave_linge' && p.etat === 'Prêt' ? s.conseils.find((x) => x.genre === 'lave_linge') : undefined;
      return { icone: p.icone, couleur, nom, valeur: conseil ? `Avant ${hhmm(conseil.fin_ts)}` : p.etat, marche, ...(q === 'musique' ? { vers: '/musique' } : { objet: o }), geste: q === 'lampe' ? 'interrupteur' : undefined };
    }
  }
}
/** La seule ligne de la pénombre ; la chambre n'en a pas. */
export const ligneNuit = (nom: NomProfil, s: Synthese | undefined): string => (nom === 'chambre' || !s ? '' : [s.dehors.temperature_c === null ? '' : `${temperature(s.dehors.temperature_c)} dehors`, `batterie ${pourcent(s.energie.soc_pct)}`].filter(Boolean).join(' · '));
