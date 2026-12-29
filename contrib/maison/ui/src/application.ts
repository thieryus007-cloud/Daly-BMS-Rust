/** L'application installée : la page « Le Pi5 ne répond pas. » et les notifications demandent une adresse sécurisée
 *  (ecrans/13-plus-recherche-telephone.md § 5). Sur l'adresse simple, rien n'est installé et rien ne change. */
export function demarrerApplication() {
  if (!import.meta.env.PROD || !isSecureContext || !('serviceWorker' in navigator)) return;
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/service-worker.js').catch(() => { /* certificat accepté à la main : le navigateur refuse, l'écran marche */ });
    if ('Notification' in window && Notification.permission === 'granted') void import('./ecrans/telephone/notifications').then((n) => n.retrouver()).catch(() => { /* redit à la prochaine ouverture */ });
  });
}
