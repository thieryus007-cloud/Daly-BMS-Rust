// Appels à l'API de home-rules (même origine que la page).
import type { BlockDesc, Program } from './logic-mesh';

/** Un automatisme de type programme, tel que l'API le rend et l'enregistre. */
export interface Automatisme {
  santuario: { id: string; nom?: string; etat?: string; objets?: Record<string, string>; [k: string]: unknown };
  programme: Program;
}

export interface VersionResume {
  id: number;
  origine: string;
  taille: number;
  ts: number;
}

async function requete<T>(chemin: string, init?: RequestInit): Promise<T> {
  const r = await fetch(chemin, init);
  const texte = await r.text();
  let corps: unknown = null;
  try {
    corps = texte ? JSON.parse(texte) : null;
  } catch {
    corps = texte;
  }
  if (!r.ok) {
    const e = corps as { erreur?: string } | string | null;
    throw new Error((typeof e === 'object' && e?.erreur) || (typeof e === 'string' && e) || `HTTP ${r.status}`);
  }
  return corps as T;
}

export const api = {
  blocs: () => requete<BlockDesc[]>('/api/programmes/blocs'),
  lire: (id: string) => requete<Automatisme>(`/api/automatismes/${encodeURIComponent(id)}`),
  ecrire: (a: Automatisme) =>
    requete<{ version: number | null; erreur_chargement: string | null }>(
      `/api/automatismes/${encodeURIComponent(a.santuario.id)}`,
      { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(a) },
    ),
  versions: (id: string) => requete<VersionResume[]>(`/api/automatismes/${encodeURIComponent(id)}/versions`),
  version: (id: string, v: number) =>
    requete<Automatisme>(`/api/automatismes/${encodeURIComponent(id)}/versions/${v}`),
  direct: (id: string) => requete<Program>(`/api/automatismes/${encodeURIComponent(id)}/direct`),
};

/** Identifiant du programme ouvert : `?id=` de l'adresse. */
export function idDuProgramme(): string | null {
  return new URLSearchParams(window.location.search).get('id');
}
