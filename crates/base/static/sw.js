/* Keeps the empty page of a TV, so that it opens by itself when the TV is faster than the network after a power cut.
   It never keeps data: old figures must not look like new ones. */
const STORE = 'wall';
const keeps = url => url.origin === location.origin && !url.pathname.endsWith('/data') && (url.pathname.startsWith('/tv/') || url.pathname.startsWith('/tv-files/'));
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', e => e.waitUntil(self.clients.claim()));
self.addEventListener('fetch', e => {
  const url = new URL(e.request.url);
  if (e.request.method !== 'GET' || !keeps(url)) return;
  e.respondWith(answer(e.request, url));
});
async function answer(request, url) {
  let fresh, store = null;
  /* The store of the browser may be full or closed: then the page works without it. */
  try { store = await caches.open(STORE); } catch (e) { /* no store */ }
  const kept = async () => { try { return store && await store.match(request); } catch (e) { return null; } };
  try { fresh = await fetch(request); } catch (gone) {
    const old = await kept();
    if (old) return old;
    throw gone;
  }
  if (!fresh.ok) return (await kept()) || fresh;
  try {
    if (store) await store.put(request, fresh.clone());
    /* Files of earlier versions go when a new one arrives. */
    const [, first, build, name] = url.pathname.split('/');
    if (store && first === 'tv-files') for (const k of await store.keys()) { const p = new URL(k.url).pathname.split('/'); if (p[1] === first && p[3] === name && p[2] !== build) await store.delete(k); }
  } catch (e) { /* not kept this time */ }
  return fresh;
}
