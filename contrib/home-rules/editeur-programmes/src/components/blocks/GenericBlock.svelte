<script lang="ts">
  import { tick } from 'svelte';
  import { Handle, Position, type IsValidConnection } from '@xyflow/svelte';
  import BlockCommons from '../BlockCommons.svelte';
  import Widget from './Widget.svelte';
  import { estAffichage, estCommande } from '#lib/Widgets.js';
  import type { Block } from '#lib/Block.js';
  import type { BlockPin } from '#lib/logic-mesh.js';
  import { model, roleDe } from '#lib/model.svelte.js';
  import {
    actionsPour,
    composants,
    genreObjet,
    liste,
    NOMS_ACTIONS,
    roleLibre,
  } from '#lib/Catalogue.js';
  import { catalogue } from '#lib/objets.svelte.js';
  import { choix, type Option } from '#lib/choix.svelte.js';
  import { isHaystackNumber, numericValue } from '#lib/utils.js';

  interface Props {
    data: { value: Block };
  }

  let { data }: Props = $props();

  const block = $derived(data.value);
  const estTable = $derived(block.desc.lib === 'santuario' && block.desc.name === 'DecisionTable');
  const numero = (n: string) => /^[a-zA-Z]+([0-9]+)$/.exec(n)?.[1];

  /** Noms des entrées et sorties numérotées d'une table de décision (listes entrees, sorties). */
  const noms = $derived(
    estTable
      ? { in: liste(block.inputs['entrees']?.value), out: liste(block.inputs['sorties']?.value) }
      : { in: [], out: [] },
  );

  function alias(nom: string, sens: 'in' | 'out'): string | undefined {
    const i = numero(nom);
    return i === undefined ? undefined : noms[sens][Number(i)];
  }

  type Ligne = [string, BlockPin, string | undefined];
  const avecAlias = (l: [string, BlockPin][], sens: 'in' | 'out'): Ligne[] =>
    l.map(([n, p]) => [n, p, alias(n, sens)]);

  const inputPins = $derived(avecAlias(entreesVisibles(), 'in'));

  const estUi = $derived(estAffichage(block.desc) || estCommande(block.desc));

  function entreesVisibles(): [string, BlockPin][] {
    // Commande : `valeur` vient de l'éditeur (consigne), pas d'un lien ni d'une valeur fixe.
    if (estCommande(block.desc)) return [];
    const entrees = Object.entries(block.inputs);
    if (estTable) {
      // Entrées numérotées : celles que nomme `entrees`, et celles qui sont reliées.
      return entrees.filter(([n, p]) => {
        const i = numero(n);
        return i === undefined || n === 'in' || p.isConnected || Number(i) < noms.in.length;
      });
    }
    // Entrées toutes numérotées (Somme, Produit) : jusqu'à la dernière utilisée, plus une.
    if (!entrees.every(([n]) => numero(n) !== undefined)) return entrees;
    let derniere = -1;
    entrees.forEach(([, p], i) => {
      if (p.isConnected || p.value != null) derniere = i;
    });
    return entrees.slice(0, Math.min(Math.max(derniere + 2, 2), entrees.length));
  }

  const outputPins = $derived(
    avecAlias(
      estTable
        ? Object.entries(block.outputs).filter(([n, p]) => {
            const i = numero(n);
            return i === undefined || p.isConnected || Number(i) < noms.out.length;
          })
        : Object.entries(block.outputs),
      'out',
    ),
  );

  const validConnection: IsValidConnection = (conn) => conn.source !== conn.target;

  const nombre = new Intl.NumberFormat('fr-FR', { maximumFractionDigits: 2 });

  function format(value: unknown, long = false): string {
    const max = long ? 22 : 8;
    if (isHaystackNumber(value)) {
      const n = numericValue(value);
      return n == null ? '-' : nombre.format(n);
    }
    if (typeof value === 'number') return nombre.format(value);
    if (typeof value === 'string') return value.length > max ? value.slice(0, max - 1) + '…' : value;
    if (typeof value === 'boolean') return value ? 'vrai' : 'faux';
    if (Array.isArray(value)) return '[…]';
    if (typeof value === 'object' && value !== null) return '{…}';
    return '';
  }

  const complet = (v: unknown) => (v == null ? '' : typeof v === 'string' ? v : JSON.stringify(v));

  // ── Choix dans une liste : objet (rôle), clé, action, front, appareil ──────────────
  const estObjet = $derived(
    block.desc.lib === 'santuario' &&
      ['Entree', 'Action', 'Musique', 'Decision'].includes(block.desc.name),
  );

  /** Objet du catalogue désigné par la broche `objet` (rôle, ou identifiant direct). */
  function objetDuBloc() {
    const v = block.inputs['objet']?.value;
    if (typeof v !== 'string') return undefined;
    return catalogue.parId(model.roles[v] ?? (v.includes(':') ? v : undefined));
  }

  const court = (v: unknown) => {
    const t = v == null ? '—' : typeof v === 'boolean' ? (v ? 'vrai' : 'faux') : String(v);
    return t.length > 24 ? t.slice(0, 23) + '…' : t;
  };

  function optionsPour(nom: string): { titre: string; options: Option[] } | null {
    if (!estObjet) return null;
    if (nom === 'appareil' && block.desc.name === 'Decision') {
      const roles = Object.entries(model.roles).map(([r, id]) => {
        const o = catalogue.parId(id);
        return { valeur: r, libelle: r, detail: o ? `${genreObjet(o.genre).icone} ${o.nom}` : id };
      });
      const pris = new Set(Object.values(model.roles));
      const autres = catalogue.objets
        .filter((o) => !pris.has(o.id))
        .sort((a, b) => a.nom.localeCompare(b.nom, 'fr'))
        .map((o) => ({ valeur: `@${o.id}`, libelle: `${genreObjet(o.genre).icone} ${o.nom}`, detail: 'nouveau rôle' }));
      return { titre: 'Appareil dont la décision est publiée', options: [...roles, ...autres] };
    }
    if (block.desc.name === 'Decision') return null;
    if (nom === 'objet') {
      const roles = Object.entries(model.roles).map(([r, id]) => {
        const o = catalogue.parId(id);
        return { valeur: r, libelle: r, detail: o ? `${genreObjet(o.genre).icone} ${o.nom}` : id };
      });
      const pris = new Set(Object.values(model.roles));
      const autres = catalogue.objets
        .filter(
          (o) =>
            !pris.has(o.id) &&
            (block.desc.name === 'Entree' || (actionsPour(o).length && (block.desc.name !== 'Musique' || o.source === 'musique'))),
        )
        .sort((a, b) => a.nom.localeCompare(b.nom, 'fr'))
        .map((o) => ({ valeur: `@${o.id}`, libelle: `${genreObjet(o.genre).icone} ${o.nom}`, detail: 'nouveau rôle' }));
      return { titre: 'Rôle (objet) du bloc', options: [...roles, ...autres] };
    }
    const o = objetDuBloc();
    if (nom === 'cle' && block.desc.name === 'Entree') {
      return {
        titre: o ? `Composants de ${o.nom}` : 'Choisir d’abord l’objet',
        options: o ? composants(o.etat).map((c) => ({ valeur: c.cle, libelle: c.cle, detail: court(c.valeur) })) : [],
      };
    }
    if (nom === 'action' && (block.desc.name === 'Action' || block.desc.name === 'Musique')) {
      const a = o ? actionsPour(o) : Object.keys(NOMS_ACTIONS);
      return {
        titre: o && !a.length ? `${o.nom} : lecture seule` : 'Action',
        options: a.map((x) => ({ valeur: x, libelle: x, detail: NOMS_ACTIONS[x] })),
      };
    }
    if (nom === 'front' && (block.desc.name === 'Action' || block.desc.name === 'Musique')) {
      return {
        titre: 'Front de « declencher »',
        options: [
          { valeur: 'montant', libelle: 'montant', detail: 'faux → vrai (par défaut)' },
          { valeur: 'descendant', libelle: 'descendant', detail: 'vrai → faux' },
        ],
      };
    }
    return null;
  }

  function ouvrir(nom: string, e: MouseEvent) {
    if (model.lectureSeule) return;
    const l = optionsPour(nom);
    if (!l) return editer(nom);
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    choix.ouvert = {
      x: r.left,
      y: r.bottom + 2,
      titre: l.titre,
      options: l.options,
      choisir: (v) => {
        if ((nom === 'objet' || nom === 'appareil') && v.startsWith('@')) {
          const o = catalogue.parId(v.slice(1));
          if (o) block.inputs[nom].value = roleDe(o, roleLibre);
        } else {
          block.inputs[nom].value = v;
        }
      },
      saisir: () => editer(nom),
    };
  }

  // ── Valeurs fixes ──────────────────────────────────────────────────────────────
  let edition = $state<string | null>(null);
  let champ: HTMLInputElement | undefined = $state(undefined);

  async function editer(nom: string) {
    if (model.lectureSeule) return;
    edition = nom;
    await tick();
    champ?.focus();
    champ?.select();
  }

  /** Texte saisi → valeur, selon le type de la broche ; vide = pas de valeur fixe. */
  function lire(texte: string, broche: BlockPin): unknown {
    const t = texte.trim();
    if (t === '') return undefined;
    const vf = /^(vrai|true)$/i.test(t) ? true : /^(faux|false)$/i.test(t) ? false : undefined;
    const n = /^-?\d+([.,]\d+)?$/.test(t) ? Number(t.replace(',', '.')) : undefined;
    switch (broche.kind) {
      case 'number':
        if (n === undefined) throw new Error(`« ${t} » n’est pas un nombre`);
        return n;
      case 'bool':
        if (vf === undefined) throw new Error(`« ${t} » : vrai ou faux`);
        return vf;
      case 'str':
        return t;
      default:
        return vf ?? n ?? t;
    }
  }

  let erreur = $state<string | null>(null);

  function valider(e: Event) {
    const nom = edition;
    if (!nom) return;
    const broche = block.inputs[nom];
    try {
      broche.value = lire((e.target as HTMLInputElement).value, broche);
      erreur = null;
      edition = null;
    } catch (err) {
      erreur = err instanceof Error ? err.message : String(err);
      (e.target as HTMLInputElement).focus();
    }
  }

  function touche(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Enter') valider(e);
    else if (e.key === 'Escape') {
      erreur = null;
      edition = null;
    }
  }
</script>

<BlockCommons data={block}>
  {#if estUi}
    <Widget {block} />
    <div class="pin-separator"></div>
  {/if}
  {#each outputPins as [name, output, a] (name)}
    <div class="pin-row pin-row-output" title={a ? `${name} : ${a}` : name}>
      {#if a}<span class="pin-alias">{a}</span>{/if}
      <span class="pin-name">{name}</span>
      <span class="pin-value" title={complet(output.value)}>
        {output.value != null ? format(output.value) : ''}
      </span>
      <Handle
        id={output.name}
        isValidConnection={validConnection}
        type="source"
        position={Position.Right}
        class="handle-dot handle-output"
      />
    </div>
  {/each}

  {#if outputPins.length > 0 && inputPins.length > 0}
    <div class="pin-separator"></div>
  {/if}

  {#each inputPins as [name, input, a] (name)}
    <div class="pin-row pin-row-input">
      <Handle
        id={input.name}
        isValidConnection={validConnection}
        type="target"
        position={Position.Left}
        class="handle-dot handle-input"
      />
      <span class="pin-name" title={a ? `${name} : ${a}` : name}>{name}</span>
      {#if a}<span class="pin-alias" title={a}>{format(a.split('.').pop())}</span>{/if}
      {#if edition === name}
        <input
          bind:this={champ}
          class={['pin-edit nodrag nopan', erreur && 'pin-edit-erreur']}
          type="text"
          value={complet(input.value)}
          title={erreur ?? 'Entrée : valider ; Échap : annuler ; vide : pas de valeur fixe'}
          onblur={valider}
          onkeydown={touche}
        />
      {:else if !input.isConnected && !model.lectureSeule}
        <button
          type="button"
          class="pin-value pin-fixe nodrag"
          title={input.value != null ? `${complet(input.value)} (modifier)` : 'Donner une valeur fixe'}
          onclick={(e) => ouvrir(name, e)}
        >
          {input.value != null ? format(input.value, true) : '·'}
        </button>
      {:else}
        <span class="pin-value" title={complet(input.value)}>
          {input.value != null ? format(input.value) : ''}
        </span>
      {/if}
    </div>
  {/each}
</BlockCommons>

<style>
  .pin-row {
    display: flex;
    align-items: center;
    padding: 1px 8px;
    gap: 6px;
    min-height: 20px;
    position: relative;
  }

  .pin-row-output {
    justify-content: flex-end;
  }

  .pin-row-input {
    justify-content: flex-start;
  }

  .pin-name {
    font-size: 11px;
  }

  .pin-value {
    font-size: 10px;
    opacity: 0.6;
  }

  .pin-alias {
    font-size: 10px;
    font-style: italic;
    color: var(--primary);
  }

  .pin-fixe {
    opacity: 0.9;
    border-bottom: 1px dashed currentColor;
    cursor: text;
    background: none;
    padding: 0 2px;
  }

  .pin-fixe:hover {
    background: var(--accent);
  }

  .pin-edit {
    font-size: 11px;
    min-width: 9rem;
    border: 1px solid var(--primary);
    border-radius: 3px;
    padding: 0 3px;
    background: var(--background);
  }

  .pin-edit-erreur {
    border-color: #e0405b;
  }

  .pin-separator {
    border-top: 1px solid var(--border);
    margin: 2px 8px;
  }

  :global(.handle-dot) {
    width: 8px !important;
    height: 8px !important;
    border-radius: 50% !important;
    min-width: 0 !important;
    border: 1.5px solid white !important;
  }

  :global(.handle-input) {
    background: #6b9eff !important;
  }

  :global(.handle-output) {
    background: #6bcf7f !important;
  }
</style>
