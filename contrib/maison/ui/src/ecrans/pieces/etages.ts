/** Maquette et plans : ce qu'en dit le Pi5 (docs/dashboards/ecrans/16-maquette.md). Rien de la maison n'est écrit ici. */
import { ABSENT, nombre } from '../../format';
import { useLecture } from '../../lecture';
import type { Piece, Registre } from '../../types';

export interface Niveau { id: string; nom: string; plan: string | null; note: string | null }
/** Nom posé dans la maquette : mètres, `z` vers le haut ; `piece` est l'identifiant d'une pièce du registre, ou propre à la maquette. */
export interface NomPose { piece: string; nom: string; niveau: string; x: number; y: number; z: number }
/** Groupe du modèle ; `rang` : de combien d'écarts il monte quand les étages s'écartent, nul s'il se cache alors. */
export interface Groupe { id: string; rang: number | null }
export interface Sommaire { modele: string; pdf: string | null; note: string | null; niveaux: Niveau[]; groupes: Groupe[]; noms: NomPose[] }

export const fichier = (nom: string) => `/api/v1/maison/plans/${nom}`;
/** Sommaire ; `null` tant qu'il n'est pas lu, ou s'il ne se lit pas. Sans maquette sur le Pi5, il n'a aucun niveau. */
export const useSommaire = () => useLecture<Sommaire>('plans', 60);

/** `/pieces/maquette?niveau=etage-3` : un niveau inconnu vaut la maison entière. */
export const niveauDe = (s: Sommaire, demande: string | null): Niveau | null => s.niveaux.find((n) => n.id === demande) ?? null;
export const adresse = (vue: 'maquette' | 'plans', niveau?: string | null) => `/pieces/${vue}${niveau ? `?niveau=${niveau}` : ''}`;

export interface Etiquette { cle: string; nom: string; vers: string | null; temperature: string | null; allumee: boolean; presence: boolean }
/** Une pièce que l'application connaît porte son nom, ses valeurs et mène à sa page ; une autre n'a que le nom de la maquette. */
export function etiqueter(n: NomPose, r: Registre, pieces: Record<string, Piece>): Etiquette {
  const z = r.zones.find((x) => x.id === n.piece), p = z && pieces[z.id];
  return {
    cle: `${n.niveau}/${n.piece}`, nom: z?.nom ?? n.nom, vers: z ? `/pieces/${z.id}` : null,
    temperature: !p || p.temperature_c === null ? null : p.q === 'perimee' ? ABSENT : `${nombre(p.temperature_c, 1)}°`,
    allumee: p?.lumiere === 'chaude' || p?.lumiere === 'froide', presence: p?.presence === true,
  };
}
