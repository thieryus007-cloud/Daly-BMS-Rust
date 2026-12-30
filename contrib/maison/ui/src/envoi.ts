/** Écriture ponctuelle vers le service (`/api/v1/maison/…`) : la phrase du refus, ou la réponse. Les commandes d'appareils passent par `commande.ts`. */
export interface Envoi<T> { donnees: T | null; erreur: string | null }
export async function envoyer<T = unknown>(methode: 'POST' | 'PUT' | 'DELETE', chemin: string, corps?: unknown): Promise<Envoi<T>> {
  try {
    const r = await fetch(`/api/v1/maison/${chemin}`, { method: methode, headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, ...(corps !== undefined && { body: JSON.stringify(corps) }) });
    const j = await r.json().catch(() => null) as (T & { erreur?: string }) | null;
    return r.ok ? { donnees: j, erreur: null } : { donnees: null, erreur: j?.erreur ?? 'La demande n’a pas abouti.' };
  } catch { return { donnees: null, erreur: 'Le service ne répond pas.' }; }
}
