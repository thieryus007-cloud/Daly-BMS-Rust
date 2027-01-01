/** La maquette en volume. Chargé à part, à l'ouverture de son onglet : three.js ne pèse sur aucun autre écran. */
import { Box3, DirectionalLight, HemisphereLight, Mesh, PerspectiveCamera, Scene, Sphere, TextureLoader, Vector3, WebGLRenderer, type Material, type MeshStandardMaterial, type Object3D } from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import type { NomPose, Sommaire } from './etages';

const ANGLE = 38, ECART_M = 2.6, RUE = new Vector3(-0.75, 0.45, 1), DESSUS = new Vector3(0, 1, 0.34);
export interface Vue { montrer: (niveau: string | null, ecarte: boolean) => void; tourner: (degres: number) => void; fermer: () => void }

/** Dessine dans `hote`. `placer` reçoit la place de chaque nom, en pixels. Une image n'est calculée que si la vue change. */
export async function ouvrir(hote: HTMLElement, adresse: string, s: Sommaire, placer: (places: { x: number; y: number }[]) => void): Promise<Vue> {
  const toile = document.createElement('canvas'), context = toile.getContext('webgl2', { antialias: true, alpha: true }); if (!context) throw new Error('WebGL absent');
  const rendu = new WebGLRenderer({ canvas: toile, context, antialias: true, alpha: true }), scene = new Scene(), cam = new PerspectiveCamera(ANGLE, 1, 0.1, 500), ctl = new OrbitControls(cam, rendu.domElement);
  rendu.setPixelRatio(Math.min(devicePixelRatio, 2)); rendu.shadowMap.enabled = true; rendu.shadowMap.autoUpdate = false; ctl.enableDamping = true;
  let image = 0, modele: Object3D | null = null;
  const fermer = () => {
    cancelAnimationFrame(image); taille.disconnect(); ctl.dispose();
    scene.traverse((o) => { if (o instanceof Mesh) { o.geometry.dispose(); ([] as Material[]).concat(o.material).forEach((m) => { (m as MeshStandardMaterial).map?.dispose(); m.dispose(); }); } });
    rendu.dispose(); rendu.forceContextLoss(); rendu.domElement.remove();
  };
  const groupe = (id: string) => modele?.getObjectByName(id), point = new Vector3(), poser = (n: NomPose) => point.set(n.x, n.z + (groupe(n.niveau)?.position.y ?? 0), -n.y).project(cam);
  const dessiner = () => {
    image = 0; ctl.update(); rendu.render(scene, cam);
    const { clientWidth: l, clientHeight: h } = hote; placer(s.noms.map((n) => { const p = poser(n); return { x: ((p.x + 1) / 2) * l, y: ((1 - p.y) / 2) * h }; }));
  };
  const demander = () => { image ||= requestAnimationFrame(dessiner); };
  const taille = new ResizeObserver(() => { const { clientWidth: l, clientHeight: h } = hote; if (!l || !h) return; cam.aspect = l / h; cam.updateProjectionMatrix(); rendu.setSize(l, h); demander(); });
  /** Toute la partie visible tient dans la vue, même sur un téléphone tenu droit. */
  const cadrer = (sens: Vector3) => {
    const b = new Box3(); s.groupes.forEach((g) => { const o = groupe(g.id); if (o?.visible) b.expandByObject(o); });
    const centre = b.getCenter(new Vector3()), t = Math.tan((ANGLE * Math.PI) / 360), avant = sens.clone().normalize(), droite = new Vector3(0, 1, 0).cross(avant).normalize(), haut = avant.clone().cross(droite); let d = 0;
    for (const x of [b.min.x, b.max.x]) for (const y of [b.min.y, b.max.y]) for (const z of [b.min.z, b.max.z]) { const c = new Vector3(x, y, z).sub(centre); d = Math.max(d, c.dot(avant) + Math.max(Math.abs(c.dot(haut)) / t, Math.abs(c.dot(droite)) / (t * cam.aspect))); }
    ctl.target.copy(centre); ctl.maxDistance = d * 4; cam.position.copy(centre).addScaledVector(avant, d * 1.04); demander();
  };
  try {
    // Les images du modèle passent par une balise, pas par une requête : la politique de sécurité des pages reste la même.
    const lecteur = new GLTFLoader().register((p) => { (p as unknown as { textureLoader: TextureLoader }).textureLoader = new TextureLoader(); return { name: 'images-en-balise' }; });
    const r = await fetch(adresse); if (!r.ok) throw new Error(`HTTP ${r.status}`);
    modele = (await lecteur.parseAsync(await r.arrayBuffer(), '')).scene;
  } catch (e) { taille.disconnect(); rendu.dispose(); rendu.forceContextLoss(); throw e; }
  modele.traverse((o) => {
    if (!(o instanceof Mesh)) return; const l = ([] as MeshStandardMaterial[]).concat(o.material), verre = l.some((m) => m.transparent);
    o.castShadow = !verre; o.receiveShadow = true; l.forEach((m) => { if (m.map) m.map.anisotropy = 8; if (m.transparent) m.depthWrite = false; });
  });
  const { center, radius } = new Box3().setFromObject(modele).getBoundingSphere(new Sphere()), soleil = new DirectionalLight('#fff1dc', 2.1);
  soleil.position.copy(center).add(new Vector3(-16, 20, 25).setLength(radius * 2.4)); soleil.target.position.copy(center); soleil.castShadow = true; soleil.shadow.mapSize.set(2048, 2048); soleil.shadow.bias = -0.0006; soleil.shadow.normalBias = 0.03;
  Object.assign(soleil.shadow.camera, { left: -radius, right: radius, top: radius, bottom: -radius, near: 0.5, far: radius * 5 });
  scene.add(new HemisphereLight('#f4f8ff', '#b9b0a2', 1.7), soleil, soleil.target, modele); hote.prepend(rendu.domElement); taille.observe(hote); ctl.addEventListener('change', demander);
  const { clientWidth: l, clientHeight: h } = hote; cam.aspect = l / Math.max(1, h);
  return {
    montrer(niveau, ecarte) {
      for (const g of s.groupes) { const o = groupe(g.id); if (!o) continue; o.visible = niveau ? g.id === niveau : !ecarte || g.rang !== null; o.position.y = !niveau && ecarte ? (g.rang ?? 0) * ECART_M : 0; }
      rendu.shadowMap.needsUpdate = true; cadrer(niveau ? DESSUS : RUE);
    },
    tourner(degres) { cam.position.sub(ctl.target).applyAxisAngle(new Vector3(0, 1, 0), (degres * Math.PI) / 180).add(ctl.target); demander(); },
    fermer,
  };
}
