<script lang="ts">
  import {
    ArrowLeft,
    Blocks,
    ChevronDown,
    ClipboardPaste,
    Copy,
    House,
    History,
    Pause,
    Play,
    Plus,
    RotateCcw,
    Save,
    Search,
  } from '@lucide/svelte';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Separator } from '#lib/components/ui/separator/index.js';
  import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
  import type { BlockDesc } from '#lib/logic-mesh.js';
  import type { VersionResume } from '#lib/Api.js';
  import { categorie, docBloc, nomBloc, rangCategorie, texteRecherche } from '#lib/Catalogue.js';
  import { api } from '#lib/Api.js';

  interface Props {
    id: string | null;
    objets: boolean;
    onObjets: () => void;
    blocks: BlockDesc[];
    lectureSeule: boolean;
    enregistrement: boolean;
    onAddBlock: (block: BlockDesc) => void;
    onSave: () => void;
    onReload: () => void;
    chargerVersions: () => Promise<VersionResume[]>;
    onOpenVersion: (v: VersionResume) => void;
    nom: string;
    enPause: boolean;
    onPause: () => void;
    onChoisirProgramme: (id: string) => void;
    onNouveau: () => void;
    onCopier: () => void;
    onColler: () => void;
  }

  let {
    id,
    objets,
    onObjets,
    blocks,
    lectureSeule,
    enregistrement,
    onAddBlock,
    onSave,
    onReload,
    chargerVersions,
    onOpenVersion,
    nom,
    enPause,
    onPause,
    onChoisirProgramme,
    onNouveau,
    onCopier,
    onColler,
  }: Props = $props();

  let programmes = $state<{ id: string; nom: string; etat: string }[] | null>(null);
  async function ouvrirProgrammes(open: boolean) {
    if (!open) return;
    programmes = null;
    try {
      programmes = await api.programmes();
    } catch {
      programmes = [];
    }
  }

  let blockSearch = $state('');
  let versions = $state<VersionResume[] | null>(null);
  let erreurVersions = $state<string | null>(null);

  const blocksFiltered = $derived(
    blocks
      .filter((b) => {
        const mots = blockSearch.toLowerCase().split(/\s+/).filter(Boolean);
        const t = texteRecherche(b);
        return mots.every((m) => t.includes(m));
      })
      .sort((a, b) => nomBloc(a).localeCompare(nomBloc(b), 'fr')),
  );

  /** Catégories, dans l'ordre du menu (la maison d'abord). */
  const categories = $derived(
    [...new Set(blocksFiltered.map((b) => categorie(b.category)))].sort(
      (a, b) => rangCategorie(a) - rangCategorie(b) || a.localeCompare(b, 'fr'),
    ),
  );

  function blocksForCategory(c: string) {
    return blocksFiltered.filter((b) => categorie(b.category) === c);
  }

  const date = new Intl.DateTimeFormat('fr-FR', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });

  async function ouvrirVersions(open: boolean) {
    if (!open) return;
    versions = null;
    erreurVersions = null;
    try {
      versions = await chargerVersions();
    } catch (e) {
      erreurVersions = String(e);
    }
  }
</script>

<div
  class="flex w-max flex-wrap items-center justify-center gap-2 rounded-lg border bg-background px-3 py-2 shadow-md max-w-[calc(100dvw-1rem)]"
>
  <Button
    variant="outline"
    class="gap-2"
    href={id ? `/#/automatisme/${encodeURIComponent(id)}` : '/#/automatismes'}
    title="Retour à l'automatisme dans l'éditeur des automatismes"
  >
    <ArrowLeft class="h-4 w-4" />
    Automatismes
  </Button>

  <Separator orientation="vertical" class="hidden h-6 sm:block" />

  <!-- Choix d'un bloc -->
  <DropdownMenu.Root
    onOpenChange={(open) => {
      if (!open) blockSearch = '';
    }}
  >
    <DropdownMenu.Trigger disabled={lectureSeule}>
      {#snippet child({ props })}
        <Button {...props} variant="outline" class="gap-2">
          <Blocks class="h-4 w-4" />
          Ajouter un bloc
        </Button>
      {/snippet}
    </DropdownMenu.Trigger>
    <DropdownMenu.Content class="w-56" align="start">
      <div class="flex items-center gap-2 px-2 pb-1.5">
        <Search class="h-3.5 w-3.5 shrink-0 text-muted-foreground" />
        <input
          type="text"
          placeholder="Chercher…"
          class="h-7 w-full bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          bind:value={blockSearch}
          onkeydown={(e) => {
            if (e.key !== 'Escape') e.stopPropagation();
          }}
        />
      </div>
      <DropdownMenu.Separator />
      {#if blockSearch.length > 0}
        {#each blocksFiltered as block (block.lib + '/' + block.name)}
          <DropdownMenu.Item onclick={() => onAddBlock(block)} title={docBloc(block)}>
            <span>{nomBloc(block)}</span>
            <span class="ml-auto text-xs text-muted-foreground">
              {categorie(block.category)}
            </span>
          </DropdownMenu.Item>
        {/each}
        {#if blocksFiltered.length === 0}
          <div class="px-2 py-1.5 text-sm text-muted-foreground">Aucun bloc</div>
        {/if}
      {:else}
        {#each categories as category, i (category)}
          {#if i > 0}
            <DropdownMenu.Separator />
          {/if}
          <DropdownMenu.Sub>
            <DropdownMenu.SubTrigger>
              {category}
            </DropdownMenu.SubTrigger>
            <DropdownMenu.SubContent>
              {#each blocksForCategory(category) as block (block.lib + '/' + block.name)}
                <DropdownMenu.Item onclick={() => onAddBlock(block)} title={docBloc(block)}>
                  {nomBloc(block)}
                </DropdownMenu.Item>
              {/each}
            </DropdownMenu.SubContent>
          </DropdownMenu.Sub>
        {/each}
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Root>

  <Button
    variant={objets ? 'secondary' : 'outline'}
    class="gap-2"
    title="Objets de la maison : rôles du programme, composants à lire, actions"
    onclick={onObjets}
  >
    <House class="h-4 w-4" />
    Objets
  </Button>

  <Separator orientation="vertical" class="hidden h-6 sm:block" />

  <!-- Choix du programme -->
  <DropdownMenu.Root onOpenChange={ouvrirProgrammes}>
    <DropdownMenu.Trigger>
      {#snippet child({ props })}
        <Button {...props} variant="outline" class="max-w-56 gap-2" title="Ouvrir un autre programme">
          <span class="truncate">{nom}</span>
          <ChevronDown class="h-4 w-4 shrink-0" />
        </Button>
      {/snippet}
    </DropdownMenu.Trigger>
    <DropdownMenu.Content class="max-h-80 w-72 overflow-y-auto" align="start">
      {#if programmes === null}
        <div class="px-2 py-1.5 text-sm text-muted-foreground">Lecture…</div>
      {:else}
        {#each programmes as p (p.id)}
          <DropdownMenu.Item onclick={() => onChoisirProgramme(p.id)} title={p.id}>
            <span class={['truncate', p.id === id && 'font-semibold']}>{p.nom}</span>
            <span class="ml-auto text-xs text-muted-foreground">{p.etat}</span>
          </DropdownMenu.Item>
        {/each}
      {/if}
      <DropdownMenu.Separator />
      <DropdownMenu.Item onclick={onNouveau}>
        <Plus class="h-4 w-4" />
        Nouveau programme…
      </DropdownMenu.Item>
    </DropdownMenu.Content>
  </DropdownMenu.Root>

  <Button
    variant={enPause ? 'secondary' : 'outline'}
    size="icon"
    title={enPause
      ? 'Reprendre les valeurs en direct'
      : 'Figer les valeurs en direct (le programme continue de tourner sur le Pi)'}
    onclick={onPause}
  >
    {#if enPause}<Play class="h-4 w-4" />{:else}<Pause class="h-4 w-4" />{/if}
  </Button>
  <Button
    variant="outline"
    size="icon"
    title="Copier les blocs choisis (tous si aucun) — Ctrl+C"
    disabled={lectureSeule}
    onclick={onCopier}
  >
    <Copy class="h-4 w-4" />
  </Button>
  <Button
    variant="outline"
    size="icon"
    title="Coller les blocs copiés — Ctrl+V"
    disabled={lectureSeule}
    onclick={onColler}
  >
    <ClipboardPaste class="h-4 w-4" />
  </Button>

  <Separator orientation="vertical" class="hidden h-6 sm:block" />

  <Button
    variant="default"
    class="gap-2"
    title="Enregistrer une nouvelle version (le service la recharge)"
    disabled={lectureSeule || enregistrement}
    onclick={onSave}
  >
    <Save class="h-4 w-4" />
    Enregistrer
  </Button>
  <Button
    variant="outline"
    size="icon"
    title="Recharger la version en service (abandonne les modifications)"
    onclick={onReload}
  >
    <RotateCcw class="h-4 w-4" />
  </Button>

  <!-- Versions enregistrées -->
  <DropdownMenu.Root onOpenChange={ouvrirVersions}>
    <DropdownMenu.Trigger>
      {#snippet child({ props })}
        <Button {...props} variant="outline" size="icon" title="Versions enregistrées">
          <History class="h-4 w-4" />
        </Button>
      {/snippet}
    </DropdownMenu.Trigger>
    <DropdownMenu.Content class="max-h-80 w-64 overflow-y-auto" align="end">
      {#if erreurVersions}
        <div class="px-2 py-1.5 text-sm text-destructive">{erreurVersions}</div>
      {:else if versions === null}
        <div class="px-2 py-1.5 text-sm text-muted-foreground">Lecture…</div>
      {:else if versions.length === 0}
        <div class="px-2 py-1.5 text-sm text-muted-foreground">Aucune version</div>
      {:else}
        {#each versions as v, i (v.id)}
          <DropdownMenu.Item onclick={() => onOpenVersion(v)}>
            <span class="font-medium">v{v.id}</span>
            <span class="text-muted-foreground">{date.format(new Date(v.ts))}</span>
            <span class="ml-auto text-xs text-muted-foreground">
              {i === 0 ? 'en service' : v.origine}
            </span>
          </DropdownMenu.Item>
        {/each}
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Root>
</div>
