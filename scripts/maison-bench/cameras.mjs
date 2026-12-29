// Caméras et go2rtc d'essai (docs/dashboards/05-cameras-portier.md) : images dessinées ici, jamais une vraie.
import { createServer } from 'node:http';

const LIEUX = ['jardin-4', 'jardin-3', 'jardin-2', 'escalier-1'], IMAGES = 8;

/** Un jardin inventé, une balle qui se déplace d'une image à l'autre. */
const dessiner = (page, n) => page.evaluate(async (n, IMAGES) => {
  const c = document.createElement('canvas'), x = c.getContext('2d'); c.width = 800; c.height = 600; const l = [];
  for (let i = 0; i < IMAGES; i++) {
    const g = x.createLinearGradient(0, 0, 0, 330); g.addColorStop(0, ['#4f86b5', '#7fa6c4', '#33506e', '#8a8f98'][n]); g.addColorStop(1, '#dfe8ee'); x.fillStyle = g; x.fillRect(0, 0, 800, 330);
    x.fillStyle = ['#5c7f49', '#7a8f52', '#3d5638', '#77706a'][n]; x.fillRect(0, 330, 800, 270); x.fillStyle = '#c9b79c'; x.fillRect(90 + 130 * n, 190, 220, 170); x.fillStyle = '#8b4a3a'; x.beginPath(); x.moveTo(70 + 130 * n, 190); x.lineTo(200 + 130 * n, 110); x.lineTo(330 + 130 * n, 190); x.fill();
    x.fillStyle = '#e4572e'; x.beginPath(); x.arc(80 + 90 * i, 470 - 40 * Math.abs(Math.sin(i)), 26, 0, 7); x.fill();
    const o = new Uint8Array(await (await new Promise(r => c.toBlob(r, 'image/jpeg', 0.7))).arrayBuffer()); let s = ''; for (const b of o) s += String.fromCharCode(b); l.push(btoa(s));
  }
  return l;
}, n, IMAGES);

export async function demarrer(navigateur, port, nombre) {
  const page = await navigateur.newPage(), images = []; for (let n = 0; n < nombre; n++) images.push((await dessiner(page, n)).map(s => Buffer.from(s, 'base64'))); await page.close();
  const demandes = Array(nombre).fill(0), muettes = new Set(), spectateurs = Array.from({ length: nombre }, () => new Set());
  const s = createServer((q, r) => {
    const u = new URL(q.url, 'http://x'), n = Number((u.searchParams.get('src') ?? u.pathname).match(/cam-(\d)/)?.[1]) - 1;
    if (!images[n]) { r.writeHead(404).end(); return; }
    if (u.pathname !== '/api/stream.mjpeg') { demandes[n]++; if (muettes.has(n)) { q.socket.destroy(); return; } r.writeHead(200, { 'Content-Type': 'image/jpeg' }).end(images[n][demandes[n] % IMAGES]); return; }
    if (muettes.has(n)) { r.writeHead(500).end(); return; }
    r.writeHead(200, { 'Content-Type': 'multipart/x-mixed-replace; boundary=frame' }); spectateurs[n].add(r); let i = 0;
    const id = setInterval(() => { const o = images[n][i++ % IMAGES]; r.write(`--frame\r\nContent-Type: image/jpeg\r\nContent-Length: ${o.length}\r\n\r\n`); r.write(o); r.write('\r\n'); }, 90);
    r.on('close', () => { clearInterval(id); spectateurs[n].delete(r); });
  });
  await new Promise(r => s.listen(port, '127.0.0.1', r));
  const ici = `http://127.0.0.1:${port}`;
  return {
    configuration: `\n[cameras]\ngo2rtc = "${ici}"\n` + images.map((_, i) => `[[camera]]\nid = "cam-${i + 1}"\nnom = "Caméra ${i + 1}"\nlieu = "${LIEUX[i]}"\nimage = "${ici}/cam-${i + 1}.jpg"\nflux = "cam-${i + 1}"\n`).join(''),
    demandes: n => demandes[n - 1], directs: n => spectateurs[n - 1].size, taire: n => muettes.add(n - 1), rendre: n => muettes.delete(n - 1),
    arreter: () => { spectateurs.flatMap(x => [...x]).forEach(r => r.destroy()); s.closeAllConnections(); s.close(); },
  };
}
