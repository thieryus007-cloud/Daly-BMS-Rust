// Application installée : une page « Le Pi5 ne répond pas. » quand il est arrêté, et la réception des notifications.
// Seule cette page est gardée, jamais une donnée de la maison (docs/dashboards/ecrans/13-plus-recherche-telephone.md § 5).
const GARDE = 'maison-1', PAGE = '/hors-ligne.html', FICHIERS = [PAGE, '/hors-ligne.js', '/icone.svg', '/socle/design-tokens.css', '/socle/inter.woff2'];
const ATTENTE_MS = 8000; // hors de la maison, le Pi5 ne refuse pas : il ne répond jamais

self.addEventListener('install', (e) => e.waitUntil(caches.open(GARDE).then((c) => c.addAll(FICHIERS.map((f) => new Request(f, { cache: 'reload' })))).then(() => self.skipWaiting())));
self.addEventListener('activate', (e) => e.waitUntil(caches.keys().then((l) => Promise.all(l.filter((n) => n !== GARDE).map((n) => caches.delete(n)))).then(() => self.clients.claim())));

self.addEventListener('fetch', (e) => {
  const u = new URL(e.request.url), nom = u.pathname.split('/').pop();
  if (e.request.method !== 'GET' || u.origin !== location.origin) return;
  // Un écran, pas un fichier à télécharger ni une route du service.
  if (e.request.mode === 'navigate' && !nom.includes('.') && !u.pathname.startsWith('/api/')) e.respondWith(fetch(e.request, { signal: AbortSignal.timeout(ATTENTE_MS) }).catch(() => caches.match(PAGE)));
  else if (FICHIERS.includes(u.pathname)) e.respondWith(fetch(e.request).catch(() => caches.match(u.pathname)));
});

self.addEventListener('push', (e) => {
  let m = {};
  try { m = e.data.json(); } catch { /* message vide : il faut tout de même montrer quelque chose */ }
  e.waitUntil(self.registration.showNotification(m.titre ?? 'Maison', { body: m.corps ?? 'À voir sur les écrans de la maison.', tag: m.marque, renotify: Boolean(m.marque), icon: '/icone-192.png', lang: 'fr', data: { chemin: m.chemin ?? '/' } }));
});
self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  const vers = new URL(e.notification.data?.chemin ?? '/', location.origin).href;
  e.waitUntil(self.clients.matchAll({ type: 'window' }).then(([page]) => (page ? page.focus().then((p) => p.navigate(vers)) : null)).catch(() => null).then((p) => p ?? self.clients.openWindow(vers)));
});
