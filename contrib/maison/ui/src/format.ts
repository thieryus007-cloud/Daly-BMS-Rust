/** Mise en forme des valeurs (docs/dashboards/02-donnees.md § 1). `null` ou inconnu : « — », sans unité. */
const NB = '\u00a0';
export const ABSENT = '—';
type N = number | null | undefined;

/** Nombre français : virgule, espace fine pour les milliers, vrai signe moins. */
export function nombre(v: N, decimales = 0): string {
  if (v === null || v === undefined || !Number.isFinite(v)) return ABSENT;
  const t = v.toLocaleString('fr-FR', { minimumFractionDigits: decimales, maximumFractionDigits: decimales });
  return /[1-9]/.test(t) ? t.replace('-', '−') : t.replace('-', '');
}
/** Nombre et unité séparés, pour un grand chiffre à unité atténuée. */
export type Paire = [valeur: string, unite: string];
const paire = (v: N, d: number, unite: string): Paire => { const n = nombre(v, d); return n === ABSENT ? [n, ''] : [n, unite]; };
export const joindre = ([v, u]: Paire): string => (u ? `${v}${NB}${u}` : v);

export function puissancePaire(w: N): Paire {
  if (w === null || w === undefined) return [ABSENT, ''];
  const a = Math.abs(w);
  if (a >= 995) return paire(w / 1000, 2, 'kW');
  return paire(a < 99.5 ? w : Math.round(w / 10) * 10, 0, 'W');
}
export const puissance = (w: N): string => joindre(puissancePaire(w));
export const puissanceSignee = (w: N): string => (w !== null && w !== undefined && w > 0 ? '+' : '') + puissance(w);
export const energie = (kwh: N): string => joindre(paire(kwh, kwh !== null && kwh !== undefined && Math.abs(kwh) >= 99.95 ? 0 : 1, 'kWh'));
export const temperature = (c: N): string => joindre(paire(c, 1, '°C'));
export const consigne = (c: N): string => joindre(paire(c, 0, '°C'));
export const pourcent = (p: N): string => joindre(paire(p, 0, '%'));
export const tensionPack = (v: N): string => joindre(paire(v, 1, 'V'));
export const tensionCellule = (v: N): string => joindre(paire(v, 3, 'V'));
export const ecart = (mv: N): string => joindre(paire(mv, 0, 'mV'));
export const courant = (a: N): string => joindre(paire(a, 1, 'A'));
export const compteurKwh = (kwh: N): string => joindre(paire(kwh, 1, 'kWh'));
export const courantFin = (a: N): string => joindre(paire(a, 2, 'A'));
export const frequence = (hz: N): string => joindre(paire(hz, 1, 'Hz'));
export const apparente = (va: N): string => joindre(paire(va, 0, 'VA'));
export const irradiance = (w: N): string => joindre(paire(w, 0, 'W/m²'));
export const eclairement = (lx: N): string => joindre(paire(lx, 0, 'lx'));
/** Taille d'un fichier : 12 Mo, 3,1 Go, 53 Go. */
export const octets = (o: N): string => (o !== null && o !== undefined && o < 1e6 ? 'moins de 1 Mo' : o !== null && o !== undefined && o < 999.5e6 ? joindre(paire(o / 1e6, 0, 'Mo')) : joindre(paire(o === null || o === undefined ? o : o / 1e9, o !== null && o !== undefined && o < 9.95e9 ? 1 : 0, 'Go')));
export const argent = (e: N): string => joindre(paire(e, e !== null && e !== undefined && Math.abs(e) < 9.995 ? 2 : 0, '€'));

const deux = (n: number) => String(n).padStart(2, '0');
export const hhmm = (ts: number): string => { const d = new Date(ts); return `${deux(d.getHours())}:${deux(d.getMinutes())}`; };
const minuit = (ts: number, jours = 0): number => { const d = new Date(ts); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() + jours); return d.getTime(); };
export { minuit };
const SEMAINE = ['dim.', 'lun.', 'mar.', 'mer.', 'jeu.', 'ven.', 'sam.'];

/** « 13:18 », « demain 09:00 », « hier 18:20 », « lun. 18:20 », « 15/07 ». */
export function heure(ts: N, maintenant: number): string {
  if (!ts) return ABSENT;
  if (ts >= minuit(maintenant)) return ts < minuit(maintenant, 1) ? hhmm(ts) : ts < minuit(maintenant, 2) ? `demain ${hhmm(ts)}` : `${SEMAINE[new Date(ts).getDay()]} ${hhmm(ts)}`;
  if (ts >= minuit(maintenant, -1)) return `hier ${hhmm(ts)}`;
  const d = new Date(ts);
  return ts >= minuit(maintenant, -6) ? `${SEMAINE[d.getDay()]} ${hhmm(ts)}` : `${deux(d.getDate())}/${deux(d.getMonth() + 1)}`;
}
/** « 47 min », « 3 h 20 », « 2 j ». */
export function duree(ms: N): string {
  if (ms === null || ms === undefined) return ABSENT;
  const m = Math.round(ms / 60000);
  if (m < 60) return `${m}${NB}min`;
  if (m < 2880) return `${Math.floor(m / 60)}${NB}h${m % 60 ? `${NB}${deux(m % 60)}` : ''}`;
  return `${Math.floor(m / 1440)}${NB}j`;
}
/** « il y a 34 min » ; au-delà d'un jour, la date. */
export function age(ts: N, maintenant: number): string {
  if (!ts) return ABSENT;
  const ms = Math.max(0, maintenant - ts);
  if (ms < 60000) return `il y a ${Math.floor(ms / 1000)}${NB}s`;
  return ms < 86400000 ? `il y a ${duree(ms)}` : heure(ts, maintenant);
}
