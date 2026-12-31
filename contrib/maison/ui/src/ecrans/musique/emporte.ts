import { octets } from '../../format';

export interface Copies { titre: string; jours: number; copies: { source: string; fichier: boolean; octets: number }[] }

/** Conséquence d'une suppression, dite avant de confirmer. */
export function emporte({ copies, jours }: Copies): string {
  const f = copies.filter((c) => c.fichier), ou = [...new Set(f.map((c) => c.source))].join(', '), total = octets(f.reduce((s, c) => s + c.octets, 0)), retour = `Vous pourrez le remettre pendant ${jours} jours.`;
  if (!f.length) return `Il n’a pas de fichier : il quitte la bibliothèque et vos listes d’ici, pas votre compte YouTube Music. ${retour}`;
  return `${f.length > 1 ? `Ses ${f.length} fichiers partent` : 'Son fichier part'} à la corbeille (${ou}, ${total}). ${retour}`;
}
