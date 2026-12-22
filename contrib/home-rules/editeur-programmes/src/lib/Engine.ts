// « Moteur distant » : remplace le moteur WebAssembly de l'éditeur d'origine. Le dessin est
// la seule copie du programme jusqu'à l'enregistrement (PUT) : ajouter un bloc, un lien ou
// changer une entrée ne touche pas au service. Les valeurs affichées sont celles du
// programme en cours sur le service (GET …/direct), relues toutes les 2 s.
import type { BlockDesc, BlockNotification, EngineCommand, LinkData } from './logic-mesh';
import { api, idDuProgramme } from './Api';

const blocks: BlockDesc[] = [];
let charges = false;

/** À attendre avant d'afficher la page : palette des blocs admis par le service. */
export async function initialiser(): Promise<void> {
  if (charges) return;
  const b = await api.blocs();
  blocks.splice(0, blocks.length, ...b);
  charges = true;
}

const command: EngineCommand = {
  async addBlock(_name: string, uuid?: string) {
    return uuid ?? crypto.randomUUID();
  },
  async removeBlock() {},
  async createLink(source: string, target: string, sourcePin: string, targetPin: string): Promise<LinkData> {
    return {
      id: crypto.randomUUID(),
      sourceBlockUuid: source,
      targetBlockUuid: target,
      sourceBlockPinName: sourcePin,
      targetBlockPinName: targetPin,
    };
  },
  async removeLink() {},
  async writeBlockInput() {},
  async loadProgram() {},
};

/** Broches d'entrée reliées, par bloc : seules celles-là reçoivent les valeurs du service. */
export type EntreesReliees = (bloc: string, broche: string) => boolean;

let minuterie: ReturnType<typeof setInterval> | undefined;

function startWatch(callback: (n: BlockNotification) => void, reliee: EntreesReliees, erreur?: (e: string) => void) {
  const id = idDuProgramme();
  if (!id || minuterie) return;
  let enCours = false;
  const relire = async () => {
    if (enCours || document.hidden) return;
    enCours = true;
    try {
      const p = await api.direct(id);
      for (const [bloc, b] of Object.entries(p.blocks ?? {})) {
        const changes: BlockNotification['changes'] = [];
        for (const [nom, v] of Object.entries(b.outputs ?? {})) changes.push({ name: nom, source: 'output', value: v.value });
        for (const [nom, v] of Object.entries(b.inputs ?? {})) {
          if (reliee(bloc, nom)) changes.push({ name: nom, source: 'input', value: v.value });
        }
        callback({ id: bloc, changes, state: 'running' });
      }
    } catch (e) {
      erreur?.(String(e));
    } finally {
      enCours = false;
    }
  };
  void relire();
  minuterie = setInterval(relire, 2000);
}

export function useEngine() {
  return {
    start() {},
    async reset() {},
    blocks,
    command,
    startWatch,
  };
}
