import type { Edge, Node } from '@xyflow/svelte';
import type { BlockDesc } from './logic-mesh';
import { SvelteMap } from 'svelte/reactivity';
import { blockInstance, type Block } from './Block';
import { useEngine } from './Engine';
import { recalculerConnexions } from './Program';

const { command } = useEngine();

// Registry of live block instances keyed by node id. `SvelteMap` rather
// than a plain `Map` so the registry itself is a reactive source —
// callers that iterate or check membership inside `$derived`/`$effect`
// re-run when blocks are added/removed.
export const blockInstances = new SvelteMap<string, { value: Block }>();

/**
 * Central reactive model for the flow.
 *
 * Uses a class so that properties can be freely reassigned from any module.
 * @xyflow/svelte v1 requires $state.raw for nodes/edges (immutable array replacements).
 */
class FlowModel {
  nodes = $state.raw<Node[]>([]);
  edges = $state.raw<Edge[]>([]);
  currentBlock = $state<Node | undefined>(undefined);
  currentEdge = $state<Edge | undefined>(undefined);
  /** Block to outline as a widget's source while its indicator is hovered. */
  highlightedBlock = $state<string | undefined>(undefined);

  /** Version ancienne affichée : rien ne se modifie. */
  lectureSeule = $state(false);

  async addBlock(desc: BlockDesc): Promise<Block> {
    const id = await command.addBlock(desc.name, undefined, desc.lib);
    const blockValue = $state(blockInstance(id, desc));
    const block = { value: blockValue };

    let position = this.currentBlock
      ? {
          x:
            (this.currentBlock.position.x || 0) +
            (this.currentBlock.measured?.width ?? 200) +
            50,
          y: this.currentBlock.position.y || 0,
        }
      : { x: 250, y: 5 };
    // Plus bas tant que la place est prise (taille estimée du nouveau bloc).
    const L = 220, H = 40 + 21 * (desc.inputs.length + desc.outputs.length), MARGE = 20;
    const occupe = (p: { x: number; y: number }) =>
      this.nodes.some((n) => {
        const w = n.measured?.width ?? 200, h = n.measured?.height ?? 100;
        return (
          p.x < n.position.x + w + MARGE && n.position.x < p.x + L + MARGE &&
          p.y < n.position.y + h + MARGE && n.position.y < p.y + H + MARGE
        );
      });
    for (let i = 0; i < 500 && occupe(position); i++) {
      position = { x: position.x, y: position.y + 40 };
    }

    this.nodes = [...this.nodes, { id, type: 'custom', position, data: block }];
    blockInstances.set(id, block);
    this.currentBlock = this.nodes.find((n) => n.id === id);

    return block.value;
  }

  removeBlock(id: string) {
    this.nodes = this.nodes.filter((n) => n.id !== id);
    this.edges = this.edges.filter((e) => e.source !== id && e.target !== id);
    command.removeBlock(id);
    blockInstances.delete(id);
    recalculerConnexions(blockInstances.values(), this.edges);
    if (this.currentBlock?.id === id) this.currentBlock = undefined;
  }

  removeEdgeById(id: string) {
    this.edges = this.edges.filter((e) => e.id !== id);
  }

  clearAll() {
    this.nodes = [];
    this.edges = [];
    blockInstances.clear();
    this.currentBlock = undefined;
    this.currentEdge = undefined;
    this.highlightedBlock = undefined;
  }
}

export const model = new FlowModel();
