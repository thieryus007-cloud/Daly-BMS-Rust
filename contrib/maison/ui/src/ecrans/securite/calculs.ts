/** Passages, nuit et journal de la maison : fonctions pures (docs/dashboards/ecrans/07-securite.md). */
import { moments, type Moment } from '../../dessins/moments';
import { duree, heure, hhmm } from '../../format';
import type { ATraiter, Evenement, Objet, Registre } from '../../types';

export type Serie = readonly (readonly [number, unknown])[];
const minuscule = (t: string) => t[0].toLowerCase() + t.slice(1);

/** Capteurs de présence, du dernier étage à la cave, dans l'ordre des pièces. */
export function presences(r: Registre): { id: string; nom: string; etage: string }[] {
  const rang = (o: Objet) => r.zones.findIndex((z) => z.id === o.lieu), etage = (o: Objet) => r.etages.find((e) => e.id === r.zones[rang(o)]?.etage);
  return r.objets.filter((o) => o.genre === 'presence' && !o.masque).sort((a, b) => (etage(b)?.niveau ?? -9) - (etage(a)?.niveau ?? -9) || rang(a) - rang(b)).map((o) => ({ id: o.id, nom: r.zones[rang(o)]?.court ?? o.court, etage: etage(o)?.nom ?? '' }));
}

/** « en cuisine 3 », « dans l’escalier 1 », « au bain 2 » */
export function dans(nom: string): string {
  const n = minuscule(nom);
  return /^cuisine/.test(n) ? `en ${n}` : /^(escalier|entrée)/.test(n) ? `dans l’${n}` : /^couloir/.test(n) ? `dans le ${n}` : /^chambre/.test(n) ? `dans la ${n}` : /^cantina/.test(n) ? `à la ${n}` : `au ${n}`;
}

/** Points de l'écran Sécurité à regarder, sinon la présence en cours, sinon le dernier passage. */
export function phraseSecurite(points: ATraiter[], ici: string[], dernier: { nom: string; ts: number } | null, maintenant: number): string {
  if (points.length) return `${points.length === 1 ? 'Un point' : `${points.length} points`} à regarder : ${points.map((e, i) => (i ? minuscule(e.titre) : e.titre)).join(' ; ')}.`;
  if (ici.length) return `Rien à signaler. Quelqu’un ${ici.map(dans).join(', ')}.`;
  const h = dernier && heure(dernier.ts, maintenant);
  return `Rien à signaler.${h ? ` Dernier passage ${/^\d\d:/.test(h) ? 'à ' : ''}${h}, ${minuscule(dernier.nom)}.` : ''}`;
}

/** 23 h la veille à 6 h 30, en heure locale : la nuit du changement d'heure dure une heure de plus ou de moins. */
export function bornesNuit(maintenant: number): [number, number] {
  const poser = (jours: number, h: number, m: number) => { const d = new Date(maintenant); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() + jours); d.setHours(h, m); return d.getTime(); };
  return [poser(-1, 23, 0), poser(0, 6, 30)];
}
export const montrerNuit = (maintenant: number) => { const h = new Date(maintenant).getHours(); return h >= 5 && h < 12; };
const CITES = 3;
/** « 3 passages cette nuit : cuisine 3 à 02:14, escalier 3 à 02:12 et 02:20. » */
export function phraseNuit(series: { nom: string; valeurs: Serie }[], maintenant: number): string {
  const [a, b] = bornesNuit(maintenant), l = series.map((s) => ({ nom: s.nom, m: moments(s.valeurs, a, Math.min(b, maintenant)) })).filter((x) => x.m.length), n = l.reduce((s, x) => s + x.m.length, 0);
  if (!n) return 'Aucun passage cette nuit.';
  const quand = (m: Moment[]) => (m.length > CITES ? `(${m.length} fois)` : `à ${m.map((x) => hhmm(x[0])).join(', ').replace(/, ([^,]*)$/, ' et $1')}`);
  return `${n === 1 ? 'Un passage' : `${n} passages`} cette nuit : ${l.map((x) => `${minuscule(x.nom)} ${quand(x.m)}`).join(', ')}.`;
}

/** Dernière montée au-dessus de `seuil` : le compresseur vient de démarrer. */
export function demarrage(l: Serie, seuil = 20): number | null {
  for (let i = l.length - 1; i > 0; i--) { const [x, y] = [l[i - 1][1], l[i][1]]; if (typeof x === 'number' && typeof y === 'number' && x <= seuil && y > seuil) return l[i][0]; }
  return null;
}

export type Sorte = 'passages' | 'portes' | 'alarmes' | 'changements';
export interface LigneJournal { id: string; ts: number; sorte: Sorte; icone: string; texte: string; par: string | null; objet: string | null; couleur?: string }
const COULEURS: Record<string, string> = { critique: 'var(--s-alarme-critique)', haute: 'var(--s-alarme-haute)' };

export function lignesMoments(objet: string, nom: string, valeurs: Serie, debut: number, fin: number, maintenant: number, porte = false): LigneJournal[] {
  return moments(valeurs, debut, fin).map(([a, b]) => {
    const quand = b >= maintenant ? `depuis ${hhmm(a)}` : hhmm(a) === hhmm(b) ? `à ${hhmm(a)}` : `de ${hhmm(a)} à ${hhmm(b)}`;
    return { id: `${objet}:${a}`, ts: a, sorte: porte ? 'portes' : 'passages', icone: porte ? 'door-closed' : 'footprints', texte: porte ? `${nom} : mouvement ${quand}` : `Quelqu’un ${dans(nom)}, ${quand}`, par: null, objet };
  });
}
export const lignesEvenements = (l: Evenement[]): LigneJournal[] => l.map((e) => {
  const alarme = e.type.startsWith('alarme_');
  return { id: e.id, ts: e.ts, sorte: alarme ? 'alarmes' : 'changements', icone: e.type === 'alarme_declenchee' ? 'bell' : alarme ? 'check' : 'hand', texte: e.texte + (e.duree_ms ? `, après ${duree(e.duree_ms)}` : ''), par: e.par, objet: e.objet, couleur: e.type === 'alarme_declenchee' ? COULEURS[e.gravite] : undefined };
});
export const recentes = (l: LigneJournal[]) => l.sort((a, b) => b.ts - a.ts);
