// Aller-retour ouvrir → enregistrer sur les programmes d'exemple de home-rules : sans
// modification, le programme reste le même (positions ajoutées la première fois, puis
// identique) ; les valeurs en direct ne sont jamais enregistrées.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { Edge, Node } from '@xyflow/svelte';
import type { BlockDesc } from './logic-mesh';
import type { Block } from './Block';
import { enregistrer, instanceDuNoeud, prepare, recalculerConnexions, recaler } from './Program';
import type { EditorProgram } from './ProgramFormat';

const EXEMPLES = ['bouilloire-programme', 'chauffe-eau-programme', 'shorai-32-programme'];

function lire(nom: string): EditorProgram {
  const f = JSON.parse(readFileSync(new URL(`../../../exemples/${nom}.json`, import.meta.url), 'utf-8'));
  return f.programme;
}

/** Palette semblable à celle du service : toutes les broches, même celles que le programme n'écrit pas. */
function palette(p: EditorProgram): BlockDesc[] {
  const descs = new Map<string, BlockDesc>();
  for (const [uuid, b] of Object.entries(p.blocks)) {
    const cle = `${b.lib}/${b.name}`;
    const d = descs.get(cle) ?? {
      name: b.name, lib: b.lib, dis: b.name, ver: '1.0.0', category: 'test', doc: '',
      implementation: 'native' as const,
      inputs: ['libre0', 'libre1'].map((n) => ({ name: n, kind: 'null' as const })),
      outputs: [{ name: 'out', kind: 'null' as const }],
    };
    const ajouter = (liste: BlockDesc['inputs'], n: string) => {
      if (!liste.some((x) => x.name === n)) liste.push({ name: n, kind: 'null' });
    };
    for (const n of Object.keys(b.inputs ?? {})) ajouter(d.inputs, n);
    for (const l of Object.values(p.links)) {
      if (l.targetBlockUuid === uuid) ajouter(d.inputs, l.targetBlockPinName);
      if (l.sourceBlockUuid === uuid) ajouter(d.outputs, l.sourceBlockPinName);
    }
    descs.set(cle, d);
  }
  return [...descs.values()];
}

/** Ce que fait la page à l'ouverture, plus des valeurs « en direct » partout. */
function ouvrir(p: EditorProgram, pal: BlockDesc[]) {
  const { nodes, edges } = prepare(p);
  const blocs = new Map<string, { value: Block }>();
  for (const n of nodes) {
    const b = { value: instanceDuNoeud(n, pal) };
    blocs.set(n.id, b);
    n.data = b;
  }
  recalculerConnexions(blocs.values(), edges);
  for (const { value: b } of blocs.values()) {
    for (const o of Object.values(b.outputs)) o.value = 42;
    for (const i of Object.values(b.inputs)) if (i.isConnected) i.value = 'direct';
  }
  return { nodes, edges, blocs };
}

function avecPositions(p: EditorProgram, nodes: Node[]): EditorProgram {
  const q = structuredClone(p);
  for (const n of nodes) q.blocks[n.id].position ??= { x: n.position.x, y: n.position.y };
  return q;
}

describe('aller-retour des programmes d\'exemple', () => {
  for (const nom of EXEMPLES) {
    it(nom, () => {
      const p = lire(nom);
      const pal = palette(p);
      const a = ouvrir(p, pal);
      const premier = enregistrer(p, a.nodes, a.edges);
      expect(premier).toEqual(avecPositions(p, a.nodes));
      // Toutes les positions sont distinctes (disposition en colonnes).
      const pos = new Set(a.nodes.map((n) => `${n.position.x},${n.position.y}`));
      expect(pos.size).toBe(a.nodes.length);
      // Deuxième ouverture : identique, au caractère près une fois les clés triées.
      const b = ouvrir(premier, pal);
      expect(enregistrer(premier, b.nodes, b.edges)).toEqual(premier);
      expect(JSON.stringify(premier)).not.toContain('direct');
    });
  }
});

describe('modifications', () => {
  it('lien retiré, bloc ajouté, entrée écrite, libellé effacé, bloc déplacé', () => {
    const p = lire('bouilloire-programme');
    const pal = palette(p);
    const { nodes, edges, blocs } = ouvrir(p, pal);
    // Les liens vers les entrées in1 et in2 du « Plus de 1300 W » disparaissent (in2 venait
    // du curseur « réglage puissance ») : les entrées ne sont plus reliées et leur valeur en
    // direct n'est pas enregistrée.
    const g2 = '3c1f7a52-6d0e-4b8a-9f21-5a7e2b9c1d13';
    const reste = edges.filter((e) => !(e.target === g2 && (e.targetHandle === 'in1' || e.targetHandle === 'in2')));
    expect(reste.length).toBe(edges.length - 2);
    recalculerConnexions(blocs.values(), reste);
    expect(blocs.get(g2)!.value.inputs.in1.isConnected).toBe(false);
    expect(blocs.get(g2)!.value.inputs.in2.isConnected).toBe(false);
    // Nouvelle valeur fixe, libellé effacé, bloc déplacé.
    blocs.get(g2)!.value.inputs.in2.value = 1400;
    blocs.get(g2)!.value.label = '';
    const deplace = nodes.map((n) => (n.id === g2 ? { ...n, position: { x: 10.4, y: 20.6 } } : n));
    // Nouveau bloc, relié.
    const neuf: Node = { id: 'neuf', type: 'custom', position: { x: 1, y: 2 }, data: {} };
    const desc = pal.find((d) => d.name === 'Not') ?? {
      name: 'Not', lib: 'core', dis: 'Not', ver: '1.0.0', category: 'logic', doc: '',
      implementation: 'native' as const, inputs: [{ name: 'in', kind: 'bool' as const }], outputs: [{ name: 'out', kind: 'bool' as const }],
    };
    neuf.data = { value: instanceDuNoeud({ ...neuf, data: { name: 'Not', lib: 'core' } }, [desc]) };
    const lien: Edge = { id: 'xy-edge', source: g2, target: 'neuf', sourceHandle: 'out', targetHandle: 'in', data: { id: 'lien-neuf' } };
    const s = enregistrer(p, [...deplace, neuf], [...reste, lien]);
    expect(s.blocks[g2].inputs).toEqual({ in2: { value: 1400 } });
    expect(s.blocks[g2].label).toBeUndefined();
    expect(s.blocks[g2].position).toEqual({ x: 10, y: 21 });
    expect(s.blocks.neuf).toEqual({ name: 'Not', lib: 'core', position: { x: 1, y: 2 } });
    expect(s.links['lien-neuf']).toEqual({
      id: 'lien-neuf', sourceBlockPinName: 'out', sourceBlockUuid: g2, targetBlockPinName: 'in', targetBlockUuid: 'neuf',
    });
    expect(Object.keys(s.links).length).toBe(Object.keys(p.links).length - 1);
    expect(Object.values(s.blocks).every((b) => !b.outputs)).toBe(true);
  });
});

describe('disposition', () => {
  it('recale les colonnes sur la taille mesurée, sans chevauchement', () => {
    // Programme écrit à la main : aucun bloc n'a de position.
    const p = lire('shorai-32-programme');
    for (const b of Object.values(p.blocks)) delete b.position;
    const { nodes, places } = prepare(p);
    expect(Object.keys(places).length).toBe(nodes.length);
    expect(recaler(nodes, places)).toBeNull(); // pas encore mesurés
    // Tailles « à l'écran » bien plus grandes que l'estimation (tables de décision).
    const mesures = nodes.map((n, i) => ({ ...n, measured: { width: 250 + 40 * i, height: 500 + 30 * i } }));
    const r = recaler(mesures, places)!;
    const boites = r.map((n) => ({ x: n.position.x, y: n.position.y, w: n.measured!.width!, h: n.measured!.height! }));
    const chevauchements = boites.flatMap((a, i) =>
      boites.slice(i + 1).filter((b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h),
    );
    expect(chevauchements).toEqual([]);
    // Ordre des colonnes gardé : chaque bloc reste à droite de ceux qui l'alimentent.
    const x = new Map(r.map((n) => [n.id, n.position.x]));
    const liens = Object.values(p.links);
    expect(liens.length).toBeGreaterThan(0);
    for (const l of liens) {
      expect(x.get(l.sourceBlockUuid)!).toBeLessThan(x.get(l.targetBlockUuid)!);
    }
  });
});

describe('affichages et commandes', () => {
  const C = '00000000-0000-4000-8000-0000000000c1';
  const D = '00000000-0000-4000-8000-0000000000d1';
  const L = '00000000-0000-4000-9000-0000000000e1';
  const programme = (): EditorProgram =>
    ({
      version: 1,
      blocks: {
        [C]: {
          name: 'Slider', lib: 'santuario', position: { x: 0, y: 0 },
          editor: { widget: { kind: 'Slider', config: { value: 21, min: 15, max: 25, step: 0.5, unit: '°C' } } },
        },
        [D]: { name: 'Display', lib: 'santuario', position: { x: 300, y: 0 } },
      },
      links: { [L]: { id: L, sourceBlockUuid: C, sourceBlockPinName: 'out', targetBlockUuid: D, targetBlockPinName: 'in' } },
    }) as unknown as EditorProgram;
  const pal: BlockDesc[] = [
    { name: 'Slider', lib: 'santuario', dis: 'Slider', ver: '', category: 'ui', doc: '', implementation: 'native',
      inputs: [{ name: 'valeur', kind: 'null' }], outputs: [{ name: 'out', kind: 'number' }] },
    { name: 'Display', lib: 'santuario', dis: 'Display', ver: '', category: 'ui', doc: '', implementation: 'native',
      inputs: [{ name: 'in', kind: 'null' }], outputs: [{ name: 'out', kind: 'null' }] },
  ];

  it('le réglage est repris tel quel, un afficheur reçoit le réglage par défaut', () => {
    const p = programme();
    const { nodes, edges, blocs } = ouvrir(p, pal);
    const r = enregistrer(p, nodes, edges);
    expect(r.blocks[C]).toEqual(p.blocks[C]);
    expect(r.blocks[D].editor).toEqual({ widget: { kind: 'Display', config: { label: '', unit: '' } } });
    expect(r.blocks[C].inputs).toBeUndefined();
    // Une consigne changée dans l'éditeur devient la valeur de départ.
    blocs.get(C)!.value.widget!.config = { ...blocs.get(C)!.value.widget!.config, value: 23.5 };
    const r2 = enregistrer(p, nodes, edges);
    expect(r2.blocks[C].editor?.widget?.config?.value).toBe(23.5);
    expect(p.blocks[C].editor).toEqual(programme().blocks[C].editor);
  });
});

describe('lien retiré', () => {
  it('une entrée reliée puis déliée retrouve sa valeur fixe', () => {
    const G = '00000000-0000-4000-8000-0000000000a1';
    const S = '00000000-0000-4000-8000-0000000000a2';
    const p = {
      version: 1,
      blocks: {
        [G]: { name: 'GreaterThan', lib: 'core', label: 'Plus de 1000 W', position: { x: 0, y: 0 }, inputs: { in2: { value: 1000 } } },
        [S]: { name: 'Add', lib: 'core', position: { x: 300, y: 0 } },
      },
      links: {},
    } as unknown as EditorProgram;
    const pal: BlockDesc[] = [
      { name: 'GreaterThan', lib: 'core', dis: 'GreaterThan', ver: '', category: 'logic', doc: '', implementation: 'native',
        inputs: [{ name: 'in1', kind: 'null' }, { name: 'in2', kind: 'null' }], outputs: [{ name: 'out', kind: 'bool' }] },
      { name: 'Add', lib: 'core', dis: 'Add', ver: '', category: 'math', doc: '', implementation: 'native',
        inputs: [{ name: 'in1', kind: 'number' }], outputs: [{ name: 'out', kind: 'number' }] },
    ];
    const { nodes, edges, blocs } = ouvrir(p, pal);
    const g = blocs.get(G)!.value;
    const arete = { id: 'e1', source: S, target: G, sourceHandle: 'out', targetHandle: 'in2' } as Edge;
    recalculerConnexions(blocs.values(), [...edges, arete]);
    expect(g.inputs.in2.isConnected).toBe(true);
    g.inputs.in2.value = 1300; // valeur en direct pendant que le lien existe
    recalculerConnexions(blocs.values(), edges);
    expect(g.inputs.in2.isConnected).toBe(false);
    expect(g.inputs.in2.value).toBe(1000);
    expect(enregistrer(p, nodes, edges).blocks[G].inputs).toEqual({ in2: { value: 1000 } });
  });
});
