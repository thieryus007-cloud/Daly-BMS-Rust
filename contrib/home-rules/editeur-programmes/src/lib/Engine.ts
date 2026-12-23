// « Moteur distant » : remplace le moteur WebAssembly de l'éditeur d'origine. Le dessin est
// la seule copie du programme jusqu'à l'enregistrement (PUT) : ajouter un bloc, un lien ou
// changer une entrée ne touche pas au service. Les valeurs affichées sont celles du
// programme en cours sur le service (GET …/direct), relues toutes les 2 s.
import type { BlockDesc, BlockNotification, EngineCommand, LinkData } from './logic-mesh';
import { api, idDuProgramme } from './Api';

const blocks: BlockDesc[] = [];

/**
 * UUID v4. `crypto.randomUUID` n'existe que dans un contexte sécurisé (https, localhost) :
 * la page est servie en http sur le réseau local.
 */
export function nouvelId(): string {
  const o = crypto.getRandomValues(new Uint8Array(16));
  o[6] = (o[6] & 0x0f) | 0x40;
  o[8] = (o[8] & 0x3f) | 0x80;
  const h = [...o].map((x) => x.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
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
    return uuid ?? nouvelId();
  },
  async removeBlock() {},
  async createLink(source: string, target: string, sourcePin: string, targetPin: string): Promise<LinkData> {
    return {
      id: nouvelId(),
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
let enPause = false;

/** Fige (ou reprend) les valeurs en direct : le programme continue de tourner sur le Pi. */
export function pauserDirect(p: boolean) {
  enPause = p;
}

function startWatch(callback: (n: BlockNotification) => void, reliee: EntreesReliees, erreur?: (e: string) => void) {
  const id = idDuProgramme();
  if (!id || minuterie) return;
  let enCours = false;
  const relire = async () => {
    if (enCours || document.hidden || enPause) return;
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
