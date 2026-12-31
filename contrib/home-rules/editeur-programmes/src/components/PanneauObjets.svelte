<script lang="ts">
  // Panneau des objets : rôles du programme (section `santuario.objets`) et catalogue de la
  // maison. Un composant ajoute un bloc « Valeur d'un objet », une action un bloc « Commande
  // d'un objet », déjà remplis ; le rôle est créé au besoin, nommé d'après l'objet.
  import { onMount } from 'svelte';
  import { ChevronDown, ChevronRight, RefreshCw, X } from '@lucide/svelte';
  import { toast } from 'svelte-sonner';
  import { useEngine } from '#lib/Engine.js';
  import { model, roleDe, usagesRole } from '#lib/model.svelte.js';
  import { catalogue } from '#lib/objets.svelte.js';
  import { choix } from '#lib/choix.svelte.js';
  import {
    actionsPour,
    composants,
    genreObjet,
    NOMS_ACTIONS,
    nomLieu,
    roleLibre,
    type Objet,
  } from '#lib/Catalogue.js';

  interface Props {
    onClose: () => void;
  }

  let { onClose }: Props = $props();
  const { blocks } = useEngine();

  let recherche = $state('');
  let ouverts = $state<Record<string, boolean>>({});

  onMount(() => {
    void catalogue.charger();
    const t = setInterval(() => {
      if (!document.hidden) void catalogue.charger();
    }, 10000);
    return () => clearInterval(t);
  });

  const descDe = (nom: string) => blocks.find((b) => b.lib === 'santuario' && b.name === nom);

  const court = (v: unknown) => {
    const t = v == null ? '—' : typeof v === 'boolean' ? (v ? 'vrai' : 'faux') : typeof v === 'number' ? new Intl.NumberFormat('fr-FR', { maximumFractionDigits: 2 }).format(v) : String(v);
    return t.length > 18 ? t.slice(0, 17) + '…' : t;
  };

  function lire(o: Objet, cle: string) {
    const d = descDe('Entree');
    if (!d) return void toast.error('Bloc « Entree » absent de la palette du service');
    const role = roleDe(o, roleLibre);
    model
      .addBlock(d, { inputs: { objet: role, cle }, label: `${o.nom} · ${cle}` })
      .then(() => toast.success(`Ajouté : lire ${cle} de ${o.nom} (rôle ${role})`))
      .catch((e) => toast.error(String(e)));
  }

  function commander(o: Objet, action: string) {
    const bloc = o.source === 'musique' ? 'Musique' : 'Action';
    const d = descDe(bloc);
    if (!d) return void toast.error('Bloc « ' + bloc + ' » absent de la palette du service');
    const role = roleDe(o, roleLibre);
    model
      .addBlock(d, { inputs: { objet: role, action }, label: `${o.nom} : ${NOMS_ACTIONS[action] ?? action}` })
      .then(() => toast.success(`Ajouté : ${NOMS_ACTIONS[action] ?? action} ${o.nom} (rôle ${role}) ; reliez « declencher »`))
      .catch((e) => toast.error(String(e)));
  }

  function retirerRole(r: string) {
    if (usagesRole(r)) return;
    const reste = { ...model.roles };
    delete reste[r];
    model.roles = reste;
  }

  /** Lie un rôle à un autre objet (le programme reste le même : on change la liaison). */
  function changerObjet(r: string, e: MouseEvent) {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    choix.ouvert = {
      x: rect.left,
      y: rect.bottom + 2,
      titre: `Objet du rôle « ${r} »`,
      options: [...catalogue.objets]
        .sort((a, b) => a.nom.localeCompare(b.nom, 'fr'))
        .map((o) => ({ valeur: o.id, libelle: `${genreObjet(o.genre).icone} ${o.nom}`, detail: lieuDe(o) || o.id })),
      choisir: (id) => {
        model.roles = { ...model.roles, [r]: id };
      },
    };
  }

  const lieuDe = (o: Objet) => nomLieu(catalogue.lieux, o.etat.lieu) || nomLieu(catalogue.lieux, o.etat.etage);

  const liste = $derived.by(() => {
    const mots = recherche.toLowerCase().split(/\s+/).filter(Boolean);
    return catalogue.objets
      .filter((o) => {
        const t = `${o.nom} ${o.id} ${lieuDe(o)} ${genreObjet(o.genre).nom}`.toLowerCase();
        return mots.every((m) => t.includes(m));
      })
      .sort((a, b) => (lieuDe(a) || '~').localeCompare(lieuDe(b) || '~', 'fr') || a.nom.localeCompare(b.nom, 'fr'));
  });

  const groupes = $derived.by(() => {
    const g = new Map<string, Objet[]>();
    for (const o of liste) {
      const l = lieuDe(o) || 'Sans lieu';
      g.set(l, [...(g.get(l) ?? []), o]);
    }
    return [...g.entries()];
  });

  const roles = $derived(
    Object.entries(model.roles).map(([r, id]) => [r, id, catalogue.parId(id), usagesRole(r)] as const),
  );
</script>

{#snippet detail(o: Objet)}
  <div class="detail">
    {#if actionsPour(o).length}
      <div class="mb-1 flex flex-wrap items-center gap-1">
        <span class="text-xs text-muted-foreground">Commander :</span>
        {#each actionsPour(o) as a (a)}
          <button
            type="button"
            class="puce puce-action"
            disabled={model.lectureSeule}
            title={`Ajouter « ${NOMS_ACTIONS[a] ?? a} ${o.nom} » (bloc Commande d’un objet)`}
            onclick={() => commander(o, a)}>{NOMS_ACTIONS[a] ?? a}</button>
        {/each}
      </div>
      {#if !o.commandable}
        <div class="mb-1 text-xs text-(--s-attention)">Hors de la liste « proprietaire » : la commande sera refusée.</div>
      {/if}
      {#if o.protege}
        <div class="mb-1 text-xs text-(--s-attention)">Objet protégé : jamais éteint par un automatisme.</div>
      {/if}
    {:else}
      <div class="mb-1 text-xs text-muted-foreground">Lecture seule.</div>
    {/if}
    <div class="text-xs text-muted-foreground">Lire un composant :</div>
    {#each composants(o.etat) as c (c.cle)}
      <button
        type="button"
        class="ligne-composant"
        disabled={model.lectureSeule}
        title={`Ajouter « lire ${c.cle} de ${o.nom} » (bloc Valeur d’un objet)`}
        onclick={() => lire(o, c.cle)}
      >
        <span class="truncate">{c.cle}</span>
        <span class="ml-auto shrink-0 text-muted-foreground">{court(c.valeur)}</span>
      </button>
    {/each}
  </div>
{/snippet}

<aside class="panneau flex h-full w-80 shrink-0 flex-col border-l bg-background text-sm" aria-label="Objets">
  <div class="flex items-center gap-2 border-b px-3 py-2">
    <span class="font-semibold">Objets</span>
    <button type="button" class="ml-auto opacity-60 hover:opacity-100" title="Relire les valeurs" onclick={() => catalogue.charger()}>
      <RefreshCw class="h-3.5 w-3.5" />
    </button>
    <button type="button" class="opacity-60 hover:opacity-100" title="Fermer le panneau" onclick={onClose}>
      <X class="h-4 w-4" />
    </button>
  </div>
  <div class="flex-1 overflow-y-auto px-3 py-2">
    {#if catalogue.erreur}
      <div class="mb-2 text-xs text-destructive">{catalogue.erreur}</div>
    {/if}

    <div class="mb-1 font-medium">Rôles du programme</div>
    <p class="mb-2 text-xs text-muted-foreground">
      Les blocs nomment un rôle, lié ici à un objet : changer l’objet d’un rôle change tous ses blocs.
    </p>
    {#each roles as [r, id, o, n] (r)}
      <div class="role mb-1 rounded border">
        <div class="flex items-center gap-1 px-2 py-1">
          <button type="button" class="flex min-w-0 flex-1 items-center gap-1 text-left" onclick={() => (ouverts['r:' + r] = !ouverts['r:' + r])}>
            {#if ouverts['r:' + r]}<ChevronDown class="h-3.5 w-3.5 shrink-0" />{:else}<ChevronRight class="h-3.5 w-3.5 shrink-0" />{/if}
            <b class="shrink-0">{r}</b>
            <span class="truncate text-muted-foreground">→ {o ? `${genreObjet(o.genre).icone} ${o.nom}` : `${id} (absent du catalogue)`}</span>
          </button>
          <button type="button" class="puce" disabled={model.lectureSeule} title="Lier ce rôle à un autre objet" onclick={(e) => changerObjet(r, e)}>changer</button>
          <button
            type="button"
            class="puce"
            disabled={model.lectureSeule || n > 0}
            title={n > 0 ? `Utilisé par ${n} bloc(s)` : 'Retirer ce rôle'}
            onclick={() => retirerRole(r)}>×</button>
        </div>
        {#if ouverts['r:' + r] && o}
          {@render detail(o)}
        {/if}
      </div>
    {:else}
      <div class="mb-2 text-xs text-muted-foreground">Aucun rôle : choisissez un objet dans le catalogue.</div>
    {/each}

    <div class="mb-1 mt-4 font-medium">Catalogue de la maison</div>
    <input
      type="text"
      class="mb-2 w-full rounded border bg-transparent px-2 py-1 text-sm outline-none focus:border-primary"
      placeholder="Chercher (nom, lieu, genre…)"
      bind:value={recherche}
      onkeydown={(e) => e.stopPropagation()}
    />
    {#each groupes as [lieu, objets] (lieu)}
      <div class="mt-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground">{lieu}</div>
      {#each objets as o (o.id)}
        <div class="objet">
          <button type="button" class="flex w-full items-center gap-1 rounded px-1 py-0.5 text-left hover:bg-accent" onclick={() => (ouverts[o.id] = !ouverts[o.id])}>
            {#if ouverts[o.id]}<ChevronDown class="h-3.5 w-3.5 shrink-0" />{:else}<ChevronRight class="h-3.5 w-3.5 shrink-0" />{/if}
            <span class="truncate">{genreObjet(o.genre).icone} {o.nom}</span>
            {#if o.etat.disponible === false}<span class="text-xs text-(--s-attention)">indisponible</span>{/if}
            {#if Object.values(model.roles).includes(o.id)}<span class="ml-auto text-xs text-primary">rôle</span>{/if}
          </button>
          {#if ouverts[o.id]}
            {@render detail(o)}
          {/if}
        </div>
      {/each}
    {:else}
      <div class="text-xs text-muted-foreground">Aucun objet.</div>
    {/each}
  </div>
</aside>

<style>
  .detail {
    padding: 2px 8px 6px 22px;
  }
  .puce {
    font-size: 11px;
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 5px;
    line-height: 18px;
  }
  .puce:hover:not(:disabled) {
    background: var(--accent);
  }
  .puce:disabled {
    opacity: 0.4;
  }
  .puce-action {
    border-color: var(--primary);
    color: var(--primary);
  }
  .ligne-composant {
    display: flex;
    width: 100%;
    gap: 6px;
    font-size: 12px;
    padding: 1px 4px;
    border-radius: 3px;
    text-align: left;
  }
  .ligne-composant:hover:not(:disabled) {
    background: var(--accent);
  }
</style>
