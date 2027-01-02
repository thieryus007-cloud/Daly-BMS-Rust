/** Phrases et composition de l'écran Pièces : fonctions pures (docs/dashboards/ecrans/03-pieces.md). */
import { consigne, heure, nombre } from '../../format';
import type { Genre, Nombre, Objet, Piece, Registre, UniteClim, Zone } from '../../types';

export type GenreCarte = 'clim' | 'eau' | 'temperature' | 'batteries' | 'energie' | 'soleil' | 'exterieure' | 'autres' | 'lumiere' | 'prises' | 'musique' | 'capteurs';
export interface CarteDe { genre: GenreCarte; cote: 'gauche' | 'droite'; ordre: number; objets: Objet[] }
/** Place dans la colonne unique d'un téléphone : ce qui se commande d'abord. */
const ORDRE: Record<GenreCarte, number> = { lumiere: 1, clim: 2, eau: 3, prises: 4, musique: 5, temperature: 7, batteries: 8, energie: 8, soleil: 8, exterieure: 8, autres: 8, capteurs: 9 };

/** Cartes d'une pièce, d'après les appareils que le registre y place ; un genre absent n'en laisse aucune. */
export function composer(zone: string, r: Registre): CarteDe[] {
  const ici = r.objets.filter((o) => o.lieu === zone && !o.masque), de = (...g: Genre[]) => ici.filter((o) => g.includes(o.genre)), l: CarteDe[] = [];
  const carte = (genre: GenreCarte, cote: CarteDe['cote'], objets: Objet[]) => { if (objets.length) l.push({ genre, cote, ordre: ORDRE[genre], objets }); };
  const resume = ici.some((o) => o.id === 'energie:bilan'), propres = ['capteur:irradiance', 'toshiba:budget'];
  de('clim').forEach((o) => carte('clim', 'gauche', [o]));
  carte('eau', 'gauche', de('eau'));
  carte('temperature', 'gauche', de('climat').filter((o) => !o.hors_piece && o.points.some((p) => p.cle === 'temperature_c')).slice(0, 1));
  carte('batteries', 'gauche', de('batterie'));
  carte('energie', 'gauche', resume ? de('energie', 'solaire').filter((o) => !propres.includes(o.id)) : []);
  carte('soleil', 'gauche', ici.filter((o) => o.id === propres[0]));
  carte('exterieure', 'gauche', ici.filter((o) => o.id === propres[1]));
  carte('autres', 'gauche', resume ? [] : de('energie', 'solaire').filter((o) => !propres.includes(o.id)));
  carte('lumiere', 'droite', de('lampe'));
  carte('prises', 'droite', de('prise'));
  carte('musique', 'droite', de('enceinte'));
  carte('capteurs', 'droite', de('fumee', 'fuite', 'presence', 'mouvement', 'climat', 'air', 'bouton'));
  return l;
}

/** Dans sa pièce, un appareil qui porte le nom de la pièce dit plutôt ce qu'il est. */
const QUOI: Partial<Record<Genre, string>> = { lampe: 'Lampe', climat: 'Climat', presence: 'Présence', mouvement: 'Mouvement', fumee: 'Fumée', fuite: 'Fuite', air: 'Air' };
export const nomIci = (o: Objet, z: Zone): string => (o.court === z.court ? (QUOI[o.genre] ?? o.court) : o.court);

const NOMBRES = ['', 'La lampe est allumée.', 'Deux lampes sont allumées.', 'Trois lampes sont allumées.', 'Quatre lampes sont allumées.'];
const degre = (v: number) => (v % 1 ? `${nombre(v, 1)}\u00a0°C` : consigne(v));
/** Climatiseur en une phrase. */
export function phraseClim(u: UniteClim): string | null {
  const { relance_sous_c: bas, arret_a_c: haut, suspendue, jusqua, pilotage } = u.regle, quoi = u.mode === 'heat' ? 'Chauffage' : u.mode === 'fan_only' ? 'Ventilation' : 'Climatisation';
  if (!u.en_ligne || u.marche === null) return null;
  if (!u.marche) return pilotage === 'auto' && !suspendue && jusqua ? `Chauffage arrêté jusqu’à ${jusqua}.` : null;
  if (suspendue) return `${quoi} en marche. Réglage manuel${suspendue === 'next_slot' && jusqua ? ` jusqu’à ${jusqua}` : ', sans fin prévue'}.`;
  if (u.mode === 'heat' && pilotage === 'auto' && bas !== null && haut !== null) return `Chauffage en marche. La règle relance sous ${degre(bas)} et s’arrête à ${degre(haut)}.`;
  return u.mode === 'fan_only' || u.consigne_c === null ? `${quoi} en marche.` : `${quoi} en marche, consigne ${consigne(u.consigne_c)}.`;
}
/** Les deux premières choses vraies de la pièce. */
export function phrasePiece(p: Pick<Piece, 'presence' | 'dernier_passage' | 'vide'>, clims: UniteClim[], allumees: number, maintenant: number): string {
  if (p.vide) return 'Aucun appareil dans cette pièce.';
  const l = [...clims.map(phraseClim), p.presence ? 'Quelqu’un est là.' : null, allumees ? (NOMBRES[allumees] ?? `${allumees} lampes sont allumées.`) : null, p.presence === false && p.dernier_passage ? `Personne depuis ${heure(p.dernier_passage, maintenant)}.` : null];
  return l.filter((x) => x !== null).slice(0, 2).join(' ');
}

const minuscule = (t: string) => t[0].toLowerCase() + t.slice(1), et = (l: string[]) => (l.length > 1 ? `${l.slice(0, -1).join(', ')} et ${l.at(-1)}` : l[0]);
export function phraseMaison(r: Registre, pieces: Record<string, Piece>, maintenant: number): string {
  const z = r.zones.flatMap((x) => (pieces[x.id] ? [{ nom: minuscule(x.court), p: pieces[x.id] }] : [])), la = z.filter((x) => x.p.presence);
  if (la.length) return `Quelqu’un : ${et(la.map((x) => x.nom))}.`;
  const der = z.filter((x) => x.p.dernier_passage).sort((a, b) => b.p.dernier_passage! - a.p.dernier_passage!)[0];
  return der ? `Personne en ce moment. Dernier passage à ${heure(der.p.dernier_passage, maintenant)}, ${der.nom}.` : 'Personne en ce moment.';
}
/** Pièces du même étage, extérieurs compris, dans l'ordre du registre. */
export const voisines = (r: Registre, z: Zone): Zone[] => (z.etage ? r.zones.filter((x) => x.etage === z.etage) : [z]);
export const seuils = (u: UniteClim | undefined): [Nombre, Nombre] => [u?.regle.relance_sous_c ?? null, u?.regle.arret_a_c ?? null];
