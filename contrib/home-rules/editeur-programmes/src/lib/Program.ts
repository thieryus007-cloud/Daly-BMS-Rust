// Passage entre le format des programmes (Logic-Mesh, tel que home-rules le garde) et le
// dessin de l'éditeur.
//
// Règle d'enregistrement : le fichier ne garde que ce que l'auteur a écrit. Les valeurs des
// sorties et des entrées reliées viennent du service en direct (affichage seulement) et ne
// sont jamais enregistrées. Un programme ouvert puis enregistré sans modification reste le
// même, à la position des blocs près la première fois (un programme écrit à la main n'en a
// pas : l'éditeur les calcule à l'ouverture).
import type { Edge, Node } from '@xyflow/svelte';
import { PROGRAM_FORMAT_VERSION, type BlockDesc, type PinValue } from './logic-mesh';
import { blockInstance, cloneWidget, type Block, type Widget } from './Block';
import { widgetParDefaut } from './Widgets';
import {
  upgradeFormat,
  type EditorBlock,
  type EditorProgram,
} from './ProgramFormat';

export type { BlockEditor, EditorProgram } from './ProgramFormat';

const COLONNE = 300;
const MARGE = 30;
const ENTETE = 34;
const BROCHE = 21;

/** Hauteur approximative d'un bloc à l'écran, d'après son nombre de broches. */
function hauteur(b: EditorBlock, liens: number): number {
  const broches =
    Object.keys(b.outputs ?? {}).length + Math.max(Object.keys(b.inputs ?? {}).length, liens);
  return ENTETE + BROCHE * Math.max(broches, 2);
}

/**
 * Positions des blocs qui n'en ont pas, en colonnes de gauche à droite selon les liens
 * (une colonne de plus que le plus lointain bloc qui l'alimente), de haut en bas dans
 * l'ordre du fichier. Les blocs déjà placés ne bougent pas.
 */
function disposer(program: EditorProgram): Record<string, { x: number; y: number }> {
  const ids = Object.keys(program.blocks);
  const amont = new Map<string, string[]>(ids.map((id) => [id, []]));
  const entrants = new Map<string, number>(ids.map((id) => [id, 0]));
  for (const l of Object.values(program.links ?? {})) {
    if (amont.has(l.targetBlockUuid) && amont.has(l.sourceBlockUuid)) {
      amont.get(l.targetBlockUuid)!.push(l.sourceBlockUuid);
      entrants.set(l.targetBlockUuid, (entrants.get(l.targetBlockUuid) ?? 0) + 1);
    }
  }
  const colonne = new Map<string, number>();
  const calcul = (id: string, chemin: Set<string>): number => {
    const connue = colonne.get(id);
    if (connue !== undefined) return connue;
    if (chemin.has(id)) return 0; // boucle : on la coupe ici
    chemin.add(id);
    const c = Math.max(-1, ...amont.get(id)!.map((s) => calcul(s, chemin))) + 1;
    chemin.delete(id);
    colonne.set(id, c);
    return c;
  };
  const places: Record<string, { x: number; y: number }> = {};
  const bas = new Map<number, number>();
  for (const id of ids) {
    const b = program.blocks[id];
    if (b.position) continue;
    const c = calcul(id, new Set());
    const y = bas.get(c) ?? 0;
    places[id] = { x: c * COLONNE, y };
    bas.set(c, y + hauteur(b, entrants.get(id) ?? 0) + MARGE);
  }
  return places;
}

/**
 * Recale les blocs disposés à l'ouverture (`places`) sur leur taille réelle à l'écran : une
 * colonne est aussi large que son plus large bloc, et ses blocs s'empilent à leur hauteur
 * mesurée. Rend null tant qu'un de ces blocs n'est pas mesuré.
 */
export function recaler(
  nodes: Node[],
  places: Record<string, { x: number; y: number }>,
): Node[] | null {
  const auto = nodes.filter((n) => n.id in places);
  if (!auto.length) return nodes;
  if (auto.some((n) => !n.measured?.width || !n.measured?.height)) return null;
  const colonnes = [...new Set(auto.map((n) => places[n.id].x))].sort((a, b) => a - b);
  const largeur = colonnes.map((x) =>
    Math.max(...auto.filter((n) => places[n.id].x === x).map((n) => n.measured!.width!)),
  );
  const gauche = colonnes.map((_, i) =>
    largeur.slice(0, i).reduce((s, l) => s + Math.round(l) + 2 * MARGE, 0),
  );
  const pos = new Map<string, { x: number; y: number }>();
  colonnes.forEach((x, i) => {
    let y = 0;
    const dans = auto
      .filter((n) => places[n.id].x === x)
      .sort((a, b) => places[a.id].y - places[b.id].y);
    for (const n of dans) {
      pos.set(n.id, { x: gauche[i], y });
      y += Math.round(n.measured!.height!) + MARGE;
    }
  });
  return nodes.map((n) => (pos.has(n.id) ? { ...n, position: pos.get(n.id)! } : n));
}

/** Nœuds et arêtes du dessin pour un programme lu sur le service. */
export function prepare(saved: unknown): {
  program: EditorProgram;
  nodes: Node[];
  edges: Edge[];
  /** Blocs disposés par l'éditeur (le programme n'avait pas leur position). */
  places: Record<string, { x: number; y: number }>;
} {
  const program = upgradeFormat(structuredClone(saved));
  program.links ??= {};
  const places = disposer(program);
  const nodes: Node[] = [];
  const edges: Edge[] = [];

  for (const [uuid, block] of Object.entries(program.blocks)) {
    nodes.push({
      id: uuid,
      type: 'custom',
      position: { ...(block.position ?? places[uuid] ?? { x: 0, y: 0 }) },
      data: {
        name: block.name ?? '',
        lib: block.lib ?? '',
        label: block.label ?? '',
        inputs: block.inputs ?? {},
        outputs: {},
        widget: block.editor?.widget,
      },
    });
  }

  for (const [linkId, link] of Object.entries(program.links)) {
    edges.push({
      id: linkId,
      source: link.sourceBlockUuid,
      target: link.targetBlockUuid,
      sourceHandle: link.sourceBlockPinName,
      targetHandle: link.targetBlockPinName,
      data: { id: linkId },
    });
  }

  return { program, nodes, edges, places };
}

/**
 * Instance d'un bloc du dessin, d'après son descripteur dans la palette du service (ou, pour
 * un bloc que le service ne propose plus, d'après ce que le programme en dit).
 */
export function instanceDuNoeud(node: Node, palette: BlockDesc[]): Block {
  const data = node.data as {
    name: string;
    lib: string;
    label?: string;
    inputs?: Record<string, PinValue>;
    widget?: Widget;
  };
  const desc: BlockDesc = palette.find((b) => b.name === data.name && b.lib === data.lib) ?? {
    name: data.name,
    lib: data.lib,
    dis: data.name,
    ver: '',
    category: '',
    doc: 'Bloc absent de la palette du service',
    implementation: 'native',
    inputs: Object.keys(data.inputs ?? {}).map((n) => ({ name: n, kind: 'null' })),
    outputs: [],
  };
  const b = blockInstance(node.id, desc);
  b.label = data.label ?? '';
  b.widget = data.widget ? cloneWidget(data.widget) : widgetParDefaut(desc);
  for (const [nom, e] of Object.entries(data.inputs ?? {})) {
    if (b.inputs[nom]) b.inputs[nom].value = e.value;
  }
  return b;
}

function memePosition(a: { x: number; y: number } | undefined, b: { x: number; y: number }) {
  return !!a && a.x === b.x && a.y === b.y;
}

/**
 * Programme à enregistrer, à partir du programme ouvert (`original`) et du dessin. Ce qui
 * n'est pas dessiné (nom, description, clés inconnues d'un bloc) est repris de l'original.
 */
export function enregistrer(
  original: EditorProgram,
  nodes: Node[],
  edges: Edge[],
): EditorProgram {
  const { blocks: blocsOriginaux, links: liensOriginaux, ...reste } = structuredClone(original);
  const program: EditorProgram = {
    ...reste,
    version: original.version ?? PROGRAM_FORMAT_VERSION,
    blocks: {},
    links: {},
  };

  for (const node of nodes) {
    const bloc = (node.data as { value: Block }).value;
    const avant = blocsOriginaux[node.id];
    const b: EditorBlock = avant ?? { name: bloc.desc.name, lib: bloc.desc.lib };
    delete b.outputs;

    if (!memePosition(avant?.position, node.position)) {
      b.position = { x: Math.round(node.position.x), y: Math.round(node.position.y) };
    }

    if (bloc.label) b.label = bloc.label;
    else delete b.label;

    // Réglage d'un bloc d'affichage ou de commande (consigne de départ comprise).
    if (bloc.widget) {
      const w = cloneWidget(bloc.widget);
      b.editor = {
        ...(avant?.editor ?? {}),
        widget: JSON.parse(JSON.stringify(w)),
      };
    }

    const entrees: Record<string, { value: unknown; isConnected?: boolean }> = {};
    for (const [nom, broche] of Object.entries(bloc.inputs)) {
      if (broche.isConnected || broche.value == null) continue;
      entrees[nom] = { value: broche.value };
      if (avant?.inputs?.[nom] && 'isConnected' in avant.inputs[nom]) {
        entrees[nom].isConnected = false;
      }
    }
    if (Object.keys(entrees).length || avant?.inputs) {
      b.inputs = entrees as EditorBlock['inputs'];
    } else {
      delete b.inputs;
    }

    program.blocks[node.id] = b;
  }

  for (const edge of edges) {
    const id = (edge.data as { id?: string } | undefined)?.id ?? edge.id;
    const avant = liensOriginaux?.[id];
    program.links[id] = {
      ...(avant && !('id' in avant) ? {} : { id }),
      sourceBlockPinName: edge.sourceHandle ?? '',
      sourceBlockUuid: edge.source,
      targetBlockPinName: edge.targetHandle ?? '',
      targetBlockUuid: edge.target,
    };
  }

  return program;
}

/** Valeurs fixes des entrées reliées pendant la séance, rendues si le lien est retiré. */
const fixesSousLien = new Map<string, unknown>();

/**
 * Recalcule quelles broches sont reliées, d'après les arêtes du dessin. Une entrée qui
 * devient reliée garde de côté sa valeur fixe ; quand elle ne l'est plus, elle la retrouve
 * (sinon elle reste vide : la valeur venue du service n'est jamais enregistrée comme valeur
 * fixe).
 */
export function recalculerConnexions(blocs: Iterable<{ value: Block }>, edges: Edge[]) {
  const entrees = new Set(edges.map((e) => `${e.target}\u0000${e.targetHandle ?? ''}`));
  const sorties = new Set(edges.map((e) => `${e.source}\u0000${e.sourceHandle ?? ''}`));
  for (const { value: b } of blocs) {
    for (const [nom, broche] of Object.entries(b.inputs)) {
      const cle = `${b.id}\u0000${nom}`;
      const reliee = entrees.has(cle);
      if (!broche.isConnected && reliee && broche.value != null) fixesSousLien.set(cle, broche.value);
      if (broche.isConnected && !reliee) {
        broche.value = fixesSousLien.get(cle) as typeof broche.value;
        fixesSousLien.delete(cle);
      }
      broche.isConnected = reliee;
    }
    for (const [nom, broche] of Object.entries(b.outputs)) {
      broche.isConnected = sorties.has(`${b.id}\u0000${nom}`);
    }
  }
}
