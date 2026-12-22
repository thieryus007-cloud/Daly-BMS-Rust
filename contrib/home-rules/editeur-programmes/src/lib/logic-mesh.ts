// Types du paquet `logic-mesh` (dépôt rracariu/logic-mesh, web/packages/logic-mesh,
// licence BSD-3 : LICENSE-logic-mesh), recopiés pour se passer du moteur WebAssembly :
// dans home-rules, un programme ne s'exécute que sur le service (Pi5).

export type Kind =
  | 'null' | 'remove' | 'marker' | 'na' | 'bool' | 'number' | 'str' | 'uri' | 'ref' | 'symbol'
  | 'date' | 'time' | 'dateTime' | 'coord' | 'xstr' | 'list' | 'dict' | 'grid';

export interface BlockPin {
  name: string;
  kind: Kind;
  value?: unknown;
  isConnected?: boolean;
}

export interface BlockDesc {
  name: string;
  dis: string;
  lib: string;
  ver: string;
  category: string;
  doc: string;
  implementation: 'native' | 'external';
  inputs: BlockPin[];
  outputs: BlockPin[];
  runCondition?: 'change' | 'always';
}

export type BlockState = 'running' | 'fault' | 'disabled' | 'terminated';

export interface BlockNotification {
  id: string;
  changes: { name: string; source: string; value: unknown }[];
  state: BlockState;
  faultReason?: string;
}

export type LinkData = {
  id?: string;
  sourceBlockPinName: string;
  sourceBlockUuid: string;
  targetBlockPinName: string;
  targetBlockUuid: string;
};

export interface Position {
  x: number;
  y: number;
}

export interface PinValue {
  value: unknown;
  isConnected: boolean;
}

export type EditorMetadata = Record<string, unknown>;

export interface ProgramBlock<Editor extends EditorMetadata = EditorMetadata> {
  name: string;
  lib: string;
  ver?: string;
  label?: string;
  position?: Position;
  editor?: Editor;
  inputs?: Record<string, PinValue>;
  outputs?: Record<string, PinValue>;
}

export interface Program<Editor extends EditorMetadata = EditorMetadata> {
  version: number;
  name?: string;
  description?: string;
  blocks: Record<string, ProgramBlock<Editor>>;
  links: Record<string, LinkData>;
}

/** Version du format des programmes lue et écrite par l'éditeur (Logic-Mesh 2.x). */
export const PROGRAM_FORMAT_VERSION = 1;

/** Ce que l'éditeur demande au moteur ; ici sans effet sur le service (voir Engine.ts). */
export interface EngineCommand {
  addBlock(name: string, uuid?: string, lib?: string): Promise<string>;
  removeBlock(id: string): Promise<void>;
  createLink(source: string, target: string, sourcePin: string, targetPin: string): Promise<LinkData | undefined>;
  removeLink(id: string): Promise<void>;
  writeBlockInput(id: string, pin: string, value: unknown): Promise<void>;
  loadProgram(program: Program): Promise<void>;
}

/** Connecteurs JS de l'éditeur d'origine : absents ici (gardés pour les types). */
export type ConnectorCallback = (address: string, value: unknown) => void;
export type JsConnector = { name: string };
