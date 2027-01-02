/** La maquette à un autre instant : ce que mesuraient les pièces, ce qui est prévu (docs/dashboards/ecrans/16-maquette.md § 3). */
import { hhmm } from '../../format';
import type { Nombre, Piece, PiecePrevue, Registre, Ruban } from '../../types';

export const QUART_MS = 900000, HEURES = 24, PAS = HEURES * 4;
/** L'historique se lit par paquets : le service n'accepte pas plus de six points à la fois. */
export const PAQUET = 6;
export type Suite = readonly (readonly [ts: number, v: unknown])[];
export type Series = Record<string, Suite>;
export interface Sources { temperature: string | null; presences: string[]; lampes: string[] }

/** Points à lire pour chaque pièce : le même capteur que la coupe, à défaut la sonde de l'unité. */
export function sources(r: Registre, pieces: string[]): Record<string, Sources> {
  const point = (id: string, cle: string) => `${id}/${cle}`, garde = (o: Registre['objets'][number], cle: string) => o.points.some((p) => p.cle === cle && p.historique);
  return Object.fromEntries(pieces.filter((z) => r.zones.some((x) => x.id === z)).map((z) => {
    const ici = r.objets.filter((o) => o.lieu === z), capteur = ici.find((o) => o.genre === 'climat' && !o.hors_piece && garde(o, 'temperature_c')), unite = ici.find((o) => o.genre === 'clim' && garde(o, 'current_temp'));
    return [z, {
      temperature: capteur ? point(capteur.id, 'temperature_c') : unite ? point(unite.id, 'current_temp') : null,
      presences: ici.filter((o) => o.genre === 'presence' && garde(o, 'occupied')).map((o) => point(o.id, 'occupied')),
      lampes: ici.filter((o) => o.genre === 'lampe' && garde(o, 'on')).map((o) => point(o.id, 'on')),
    }];
  }));
}
export const points = (s: Record<string, Sources>): string[] => [...new Set(Object.values(s).flatMap((x) => [...(x.temperature ? [x.temperature] : []), ...x.presences, ...x.lampes]))];
export const paquets = (l: string[]): string[][] => Array.from({ length: Math.ceil(l.length / PAQUET) }, (_, i) => l.slice(i * PAQUET, (i + 1) * PAQUET));

/** Dernière valeur connue à cet instant. */
export function valeurA(s: Suite | undefined, t: number): unknown {
  let v: unknown = null;
  for (const [ts, x] of s ?? []) { if (ts > t) break; v = x; }
  return v;
}
/** Entre deux points d'une prévision ; rien au-delà. */
function entre(l: readonly (readonly [number, number])[], t: number): Nombre {
  const i = l.findIndex(([ts]) => ts >= t); if (i < 0) return null;
  const [b, y] = l[i]; if (!i) return b - t <= 2 * QUART_MS ? y : null;
  const [a, x] = l[i - 1]; return x + ((y - x) * (t - a)) / (b - a);
}
const VIDE: Piece = { temperature_c: null, humidite_pct: null, q: null, presence: null, dernier_passage: null, lumiere: null, clim: null, icone: null, texte: null, vide: false };
/** Les pièces à cet instant. Demain : la température là où elle est prévue, et rien de ce qui ne se prévoit pas. */
export function piecesA(s: Record<string, Sources>, series: Series, prevues: readonly PiecePrevue[], t: number, maintenant: number): Record<string, Piece> {
  const vrai = (l: string[]) => (l.length ? l.some((p) => valeurA(series[p], t) === true) : null);
  return Object.fromEntries(Object.entries(s).map(([z, x]) => {
    if (t > maintenant) return [z, { ...VIDE, temperature_c: entre(prevues.find((p) => p.lieu === z)?.points ?? [], t), q: 'estimee' }];
    const v = x.temperature && valeurA(series[x.temperature], t), allumee = vrai(x.lampes);
    return [z, { ...VIDE, temperature_c: typeof v === 'number' ? v : null, q: 'mesuree', presence: vrai(x.presences), lumiere: allumee === null ? null : allumee ? 'chaude' : 'eteinte' }];
  }));
}

export interface Energie { soleil_w: Nombre; maison_w: Nombre; soc_pct: Nombre }
/** Énergie au quart d'heure qui contient l'instant. */
export function energieA(r: Ruban | undefined, t: number): Energie | null {
  if (!r) return null;
  for (const p of [r.passe, r.futur]) { const i = p.ts.findIndex((x) => x >= t && x - t < QUART_MS); if (i >= 0) return { soleil_w: p.soleil_w[i], maison_w: p.maison_w[i], soc_pct: p.soc_pct[i] }; }
  return null;
}
/** « Hier à 18:15 », « Aujourd’hui à 09:00 », « Demain à 07:30, prévu ». */
export function instantEnMots(t: number, maintenant: number): string {
  const jour = (x: number) => new Date(x).setHours(0, 0, 0, 0), j = Math.round((jour(t) - jour(maintenant)) / 86400000);
  return `${j < 0 ? 'Hier' : j > 0 ? 'Demain' : 'Aujourd’hui'} à ${hhmm(t)}${t > maintenant ? ', prévu' : ''}`;
}
