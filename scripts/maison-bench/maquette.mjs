// Une maison inventée, servie comme la vraie (ecrans/16-maquette.md) : deux niveaux, un toit, un terrain, des plans.
// Les vrais plans restent sur le Pi5 ; rien d'ici ne leur ressemble.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const IMAGE = 'iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAFklEQVR42mP4z8DwHwwZ/jMw/P//HwAzzAX76wHd6wAAAABJRU5ErkJggg==';
/** Boîte en mètres, `z` vers le haut : 24 sommets, une face par côté. */
function boite([x, y, z], [l, p, h]) {
  const faces = [[[1, 0, 0], [0, 1, 0], [0, 0, 1]], [[-1, 0, 0], [0, 0, 1], [0, 1, 0]], [[0, 1, 0], [0, 0, 1], [1, 0, 0]], [[0, -1, 0], [1, 0, 0], [0, 0, 1]], [[0, 0, 1], [1, 0, 0], [0, 1, 0]], [[0, 0, -1], [0, 1, 0], [1, 0, 0]]], pos = [], nor = [], uv = [], idx = [];
  // glTF compte la hauteur sur Y : (x, y, z) devient (x, z, -y).
  const t = ([a, b, c]) => [a, c, -b];
  for (const [n, u, v] of faces) {
    const k = pos.length / 3;
    for (const [a, b] of [[-1, -1], [1, -1], [1, 1], [-1, 1]]) { const c = [0, 1, 2].map(i => [x, y, z][i] + [l, p, h][i] / 2 * (1 + n[i] + a * u[i] + b * v[i])); pos.push(...t(c)); nor.push(...t(n)); uv.push((a + 1) / 2, (b + 1) / 2); }
    idx.push(k, k + 1, k + 2, k, k + 2, k + 3);
  }
  return { pos, nor, uv, idx };
}
export function glb(groupes) {
  const morceaux = [], vues = [], acces = []; let taille = 0;
  const ajouter = (octets, cible) => { vues.push({ buffer: 0, byteOffset: taille, byteLength: octets.length, ...(cible && { target: cible }) }); const plein = Buffer.concat([octets, Buffer.alloc((4 - octets.length % 4) % 4)]); morceaux.push(plein); taille += plein.length; return vues.length - 1; };
  const reels = (l, type, n) => { const b = Buffer.from(new Float32Array(l).buffer), axes = Array.from({ length: n }, (_, i) => l.filter((_, k) => k % n === i)); acces.push({ bufferView: ajouter(b, 34962), componentType: 5126, count: l.length / n, type, min: axes.map(a => Math.min(...a)), max: axes.map(a => Math.max(...a)) }); return acces.length - 1; };
  const nodes = [], meshes = [], racines = [];
  for (const [nom, boites] of Object.entries(groupes)) {
    const enfants = boites.map(([ou, dim], i) => { const m = boite(ou, dim), mesh = { primitives: [{ attributes: { POSITION: reels(m.pos, 'VEC3', 3), NORMAL: reels(m.nor, 'VEC3', 3), TEXCOORD_0: reels(m.uv, 'VEC2', 2) }, indices: 0, material: 0 }] }; acces.push({ bufferView: ajouter(Buffer.from(new Uint16Array(m.idx).buffer), 34963), componentType: 5123, count: m.idx.length, type: 'SCALAR' }); mesh.primitives[0].indices = acces.length - 1; meshes.push(mesh); nodes.push({ name: `${nom}-${i}`, mesh: meshes.length - 1 }); return nodes.length - 1; });
    nodes.push({ name: nom, children: enfants }); racines.push(nodes.length - 1);
  }
  const image = ajouter(Buffer.from(IMAGE, 'base64'));
  const json = Buffer.from(JSON.stringify({ asset: { version: '2.0' }, scene: 0, scenes: [{ nodes: racines }], nodes, meshes, materials: [{ pbrMetallicRoughness: { baseColorTexture: { index: 0 }, metallicFactor: 0 } }], textures: [{ source: 0 }], images: [{ bufferView: image, mimeType: 'image/png' }], accessors: acces, bufferViews: vues, buffers: [{ byteLength: taille }] })), j = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 0x20)]), b = Buffer.concat(morceaux);
  const u32 = (...l) => { const o = Buffer.alloc(l.length * 4); l.forEach((v, i) => o.writeUInt32LE(v, i * 4)); return o; };
  return Buffer.concat([u32(0x46546c67, 2, 28 + j.length + b.length), u32(j.length, 0x4e4f534a), j, u32(b.length, 0x004e4942), b]);
}

const murs = z => [[[0, 0, z], [8, .3, 2.5]], [[0, 5.7, z], [8, .3, 2.5]], [[0, 0, z], [.3, 6, 2.5]], [[7.7, 0, z], [.3, 6, 2.5]], [[4, 0, z], [.1, 6, 2.5]], [[0, 0, z - .3], [8, 6, .3]]];
const plan = nom => `<svg xmlns="http://www.w3.org/2000/svg" width="420mm" height="297mm" viewBox="0 0 420 297"><rect width="420" height="297" fill="#fff"/><path d="M60 50H360V250H60ZM210 50V250" fill="none" stroke="#22282e" stroke-width="5"/><text x="60" y="35" font-size="14" font-family="sans-serif">${nom} (maison inventée)</text></svg>`;
/** Pose les fichiers dans un dossier temporaire ; `configuration` : ce qu'il faut ajouter à celle du service. */
export function poser() {
  const dossier = mkdtempSync(join(tmpdir(), 'maquette-banc-')), ecrire = (n, t) => writeFileSync(join(dossier, n), t);
  const niveaux = [{ id: 'etage-2', nom: 'Étage 2', plan: 'etage-2.svg', note: null }, { id: 'etage-3', nom: 'Étage 3', plan: 'etage-3.svg', note: 'Cloison prévue.' }], nom = (piece, n, niveau, x, y, z) => ({ piece, nom: n, niveau, x, y, z });
  ecrire('maquette.json', JSON.stringify({ modele: 'maquette.glb', pdf: 'plans.pdf', note: 'Toiture : hypothèse.', niveaux, groupes: [{ id: 'etage-2', rang: 0 }, { id: 'etage-3', rang: 1 }, { id: 'toit', rang: 2 }, { id: 'terrain', rang: null }], noms: [nom('etage-2-cuisine', 'Cuisine', 'etage-2', 2, 3, 1), nom('etage-2-chambre', 'Chambre', 'etage-2', 6, 3, 1), nom('etage-3-chambre-1', 'Chambre 1 (prévue)', 'etage-3', 2, 3, 3.8), nom('etage-3-penderie', 'Penderie', 'etage-3', 6, 3, 3.8)] }));
  ecrire('maquette.glb', glb({ 'etage-2': murs(0), 'etage-3': murs(2.8), toit: [[[-.5, -.5, 5.3], [9, 7, .3]]], terrain: [[[-3, -4, -.8], [14, 13, .5]]] })); niveaux.forEach(n => ecrire(n.plan, plan(n.nom))); ecrire('plans.pdf', '%PDF-1.4\n%%EOF\n');
  return { dossier, configuration: `[plans]\ndossier = "${dossier.replaceAll('\\', '/')}"\n`, arreter: () => { try { rmSync(dossier, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 }); } catch { /* encore tenu */ } } };
}
