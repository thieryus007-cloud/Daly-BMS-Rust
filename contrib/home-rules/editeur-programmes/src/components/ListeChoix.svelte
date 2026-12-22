<script lang="ts">
  // Liste de choix d'une broche (objet, clé, action…), au-dessus de la page.
  import { tick } from 'svelte';
  import { choix } from '#lib/choix.svelte.js';

  let recherche = $state('');
  let champ: HTMLInputElement | undefined = $state(undefined);

  const o = $derived(choix.ouvert);
  const options = $derived(
    (o?.options ?? []).filter((x) =>
      `${x.libelle} ${x.valeur} ${x.detail ?? ''}`.toLowerCase().includes(recherche.toLowerCase()),
    ),
  );

  $effect(() => {
    if (o) {
      recherche = '';
      tick().then(() => champ?.focus());
    }
  });

  /** Position gardée dans la fenêtre. */
  const style = $derived.by(() => {
    if (!o) return '';
    const l = 300, h = 360;
    const x = Math.min(o.x, window.innerWidth - l - 8);
    const y = o.y + h > window.innerHeight - 8 ? Math.max(8, window.innerHeight - h - 8) : o.y;
    return `left:${x}px;top:${y}px;width:${l}px;max-height:${h}px`;
  });

  function touche(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') choix.fermer();
    if (e.key === 'Enter' && options.length === 1) {
      o?.choisir(options[0].valeur);
      choix.fermer();
    }
  }
</script>

{#if o}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-40" onclick={() => choix.fermer()}></div>
  <div
    class="liste-choix fixed z-50 flex flex-col overflow-hidden rounded-md border bg-popover text-popover-foreground shadow-lg"
    {style}
    role="listbox"
    aria-label={o.titre}
  >
    <div class="border-b px-2 py-1.5 text-xs font-medium text-muted-foreground">{o.titre}</div>
    <input
      bind:this={champ}
      bind:value={recherche}
      class="border-b bg-transparent px-2 py-1 text-sm outline-none"
      placeholder="Chercher…"
      onkeydown={touche}
    />
    <div class="flex-1 overflow-y-auto py-1">
      {#each options as x (x.valeur)}
        <button
          type="button"
          role="option"
          aria-selected="false"
          class="flex w-full items-baseline gap-2 px-2 py-1 text-left text-sm hover:bg-accent"
          onclick={() => {
            o.choisir(x.valeur);
            choix.fermer();
          }}
        >
          <span class="truncate">{x.libelle}</span>
          {#if x.detail}<span class="ml-auto shrink-0 truncate text-xs text-muted-foreground">{x.detail}</span>{/if}
        </button>
      {:else}
        <div class="px-2 py-1 text-sm text-muted-foreground">Aucun choix</div>
      {/each}
    </div>
    {#if o.saisir}
      <button
        type="button"
        class="border-t px-2 py-1.5 text-left text-xs text-muted-foreground hover:bg-accent"
        onclick={() => {
          const s = o.saisir;
          choix.fermer();
          s?.();
        }}
      >
        Saisir une autre valeur…
      </button>
    {/if}
  </div>
{/if}
