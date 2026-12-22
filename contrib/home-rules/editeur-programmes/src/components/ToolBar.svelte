<script lang="ts">
  import {
    ArrowLeft,
    Blocks,
    History,
    RotateCcw,
    Save,
    Search,
  } from '@lucide/svelte';
  import { Button } from '#lib/components/ui/button/index.js';
  import { Separator } from '#lib/components/ui/separator/index.js';
  import * as DropdownMenu from '#lib/components/ui/dropdown-menu/index.js';
  import type { BlockDesc } from '#lib/logic-mesh.js';
  import type { VersionResume } from '#lib/Api.js';

  interface Props {
    blocks: BlockDesc[];
    lectureSeule: boolean;
    enregistrement: boolean;
    onAddBlock: (block: BlockDesc) => void;
    onSave: () => void;
    onReload: () => void;
    chargerVersions: () => Promise<VersionResume[]>;
    onOpenVersion: (v: VersionResume) => void;
  }

  let {
    blocks,
    lectureSeule,
    enregistrement,
    onAddBlock,
    onSave,
    onReload,
    chargerVersions,
    onOpenVersion,
  }: Props = $props();

  let blockSearch = $state('');
  let versions = $state<VersionResume[] | null>(null);
  let erreurVersions = $state<string | null>(null);

  const blocksFiltered = $derived(
    blocks.filter((b) =>
      `${b.dis} ${b.name}`.toLowerCase().includes(blockSearch.toLowerCase()),
    ),
  );

  const categories = $derived([
    ...new Set(blocksFiltered.map((b) => b.category.toLowerCase())),
  ]);

  function blocksForCategory(category: string) {
    return blocksFiltered.filter((b) => b.category.toLowerCase() === category);
  }

  function capitalize(s: string) {
    return s.charAt(0).toUpperCase() + s.slice(1);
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
  class="flex flex-wrap items-center justify-center gap-2 rounded-lg border bg-background px-3 py-2 shadow-md max-w-[calc(100dvw-1rem)]"
>
  <Button variant="outline" class="gap-2" href="/" title="Retour à l'éditeur des automatismes">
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
          onkeydown={(e) => e.stopPropagation()}
        />
      </div>
      <DropdownMenu.Separator />
      {#if blockSearch.length > 0}
        {#each blocksFiltered as block (block.lib + '/' + block.name)}
          <DropdownMenu.Item onclick={() => onAddBlock(block)} title={block.doc}>
            <span>{capitalize(block.dis)}</span>
            <span class="ml-auto text-xs text-muted-foreground">
              {capitalize(block.category)}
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
              {capitalize(category)}
            </DropdownMenu.SubTrigger>
            <DropdownMenu.SubContent>
              {#each blocksForCategory(category) as block (block.lib + '/' + block.name)}
                <DropdownMenu.Item onclick={() => onAddBlock(block)} title={block.doc}>
                  {capitalize(block.dis)}
                </DropdownMenu.Item>
              {/each}
            </DropdownMenu.SubContent>
          </DropdownMenu.Sub>
        {/each}
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Root>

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
