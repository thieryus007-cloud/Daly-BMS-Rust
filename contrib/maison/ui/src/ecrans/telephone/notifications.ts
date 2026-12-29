/** Abonnement de ce navigateur aux notifications. Le service garde l'adresse de l'appareil et ne la redonne jamais. */
import { octets } from './calculs';

const BASE = '/api/v1/maison/notifications', ENTETES = { 'Content-Type': 'application/json', 'X-Santuario': '1' };
export interface Appareil { id: string; nom: string; cree_ts: number; recu_ts: number | null }
export interface Abonnes { cle: string | null; appareils: Appareil[] }

async function demander(chemin: string, o?: RequestInit): Promise<Response> {
  const r = await fetch(BASE + chemin, { headers: ENTETES, ...o }).catch(() => { throw new Error('Le service ne répond pas.'); });
  if (!r.ok) throw new Error(((await r.json().catch(() => null)) as { erreur?: string } | null)?.erreur ?? 'La demande n’a pas abouti.');
  return r;
}
export const possible = () => 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window;
export const lister = (): Promise<Abonnes> => demander('').then((r) => r.json());
export const essayer = (id: string) => demander(`/${id}/essai`, { method: 'POST' });

const declarer = (s: PushSubscription): Promise<string> => {
  const j = s.toJSON();
  return demander('', { method: 'POST', body: JSON.stringify({ point: j.endpoint, p256dh: j.keys?.p256dh, auth: j.keys?.auth }) }).then((r) => r.json()).then((x: { id: string }) => x.id);
};
/** L'abonnement déjà fait dans ce navigateur, redit au service au cas où il l'aurait perdu. */
export async function retrouver(): Promise<string | null> {
  if (!possible() || Notification.permission !== 'granted') return null;
  const s = await (await navigator.serviceWorker.getRegistration())?.pushManager.getSubscription();
  return s ? declarer(s) : null;
}
export async function abonner(cle: string): Promise<string | null> {
  if (await Notification.requestPermission() !== 'granted') return null;
  const { pushManager } = await navigator.serviceWorker.ready;
  await (await pushManager.getSubscription())?.unsubscribe(); // faite avec une autre clé, elle bloquerait la nouvelle
  const s = await pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: octets(cle) }).catch(() => { throw new Error('Le service de notification du navigateur n’a pas répondu.'); });
  return declarer(s);
}
/** `ici` : cet appareil. Un autre se retire de la liste, son navigateur l'apprendra au prochain envoi. */
export async function retirer(id: string, ici: boolean) {
  await demander(`/${id}`, { method: 'DELETE' });
  if (ici) await (await (await navigator.serviceWorker.getRegistration())?.pushManager.getSubscription())?.unsubscribe();
}
