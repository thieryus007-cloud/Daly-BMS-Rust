<script lang="ts">
  // Éditeur graphique d'un programme de home-rules (F14). Le programme ouvert est celui de
  // `?id=` ; le dessin est la seule copie jusqu'à « Enregistrer » (PUT sur l'API, nouvelle
  // version que le service recharge). Les valeurs affichées sont celles du programme en
  // service (relues toutes les 2 s).
  import { onMount } from 'svelte';
  import {
    SvelteFlow,
    Controls,
    Background,
    MiniMap,
    Panel,
    type Connection,
    type OnConnectStartParams,
  } from '@xyflow/svelte';

  import { toast } from 'svelte-sonner';
  import type { BlockNotification } from '#lib/logic-mesh.js';

  import BlockNode from '../components/BlockNode.svelte';
  import ToolBar from '../components/ToolBar.svelte';
  import FitView from '../components/FitView.svelte';
  import PanneauObjets from '../components/PanneauObjets.svelte';
  import ListeChoix from '../components/ListeChoix.svelte';
  import { catalogue } from '#lib/objets.svelte.js';
  import { theme } from '#lib/theme.svelte.js';

  import { blockInstance, cloneWidget } from '#lib/Block.js';
  import { initialiser, nouvelId, pauserDirect, useEngine } from '#lib/Engine.js';
  import { model, blockInstances } from '#lib/model.svelte.js';
  import { enregistrer, instanceDuNoeud, prepare, recalculerConnexions, recaler } from '#lib/Program.js';
  import { api, idDuProgramme, type Automatisme, type VersionResume } from '#lib/Api.js';
  import {
    clipboardHasContent,
    clipboardRead,
    clipboardWrite,
  } from '#lib/Clipboard.js';

  const { blocks, command, startWatch } = useEngine();

  const nodeTypes = { custom: BlockNode };

  let connSource: OnConnectStartParams | undefined;
  let fitTrigger = $state(0);

  let id = $state<string | null>(null);
  let pret = $state(false);
  let erreur = $state<string | null>(null);
  let enregistrement = $state(false);
  /** Programme en service, tel que lu (base de l'enregistrement). */
  let original = $state.raw<Automatisme | null>(null);
  /** Version ancienne affichée (lecture seule), ou null pour la version en service. */
  let versionVue = $state.raw<VersionResume | null>(null);
  /** Programme tel que dessiné à l'ouverture ou au dernier enregistrement (JSON). */
  let reference = $state<string | null>(null);
  /** Ce qui sera enregistré : programme et rôles (JSON), pour savoir s'il y a des modifications. */
  const empreinteDessin = () =>
    original ? JSON.stringify([enregistrer(original.programme, model.nodes, model.edges), model.roles]) : null;
  const modifie = $derived.by(() => {
    if (!original || model.lectureSeule || reference === null) return false;
    return empreinteDessin() !== reference;
  });

  function fixerReference() {
    reference = empreinteDessin();
  }

  /** Panneau des objets ouvert (d'office sur un grand écran). */
  let panneau = $state(false);
  /** Valeurs en direct figées. */
  let enPause = $state(false);

  function onChoisirProgramme(autre: string) {
    if (autre === id || !abandonnerModifications()) return;
    window.location.href = `/programmes?id=${encodeURIComponent(autre)}`;
  }

  /** Nouveau programme vide, en observation (rien n'est envoyé aux objets). */
  async function onNouveau() {
    if (!abandonnerModifications()) return;
    const nom = prompt('Nom du nouveau programme', 'Nouveau programme')?.trim();
    if (!nom) return;
    const base =
      nom
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .slice(0, 50) || 'programme';
    for (let i = 1; i <= 20; i++) {
      const nouvel = i === 1 ? base : `${base}-${i}`;
      try {
        await api.creer({
          santuario: { id: nouvel, nom, etat: 'observation', objets: {} },
          programme: { version: 1, name: nom, blocks: {}, links: {} } as unknown as Automatisme['programme'],
        });
        window.location.href = `/programmes?id=${encodeURIComponent(nouvel)}`;
        return;
      } catch (e) {
        const m = e instanceof Error ? e.message : String(e);
        if (!/existe/.test(m)) {
          toast.error(`Création refusée : ${m}`);
          return;
        }
      }
    }
    toast.error('Création refusée : identifiant déjà pris');
  }

  function onCopier() {
    const choisis = model.nodes.filter((n) => n.selected);
    const blocs = choisis.length ? choisis : model.nodes;
    clipboardWrite(blocs, model.edges);
    toast.success(`${blocs.length} bloc(s) copié(s)`);
  }

  function onColler() {
    if (clipboardHasContent()) void pasteSelection();
    else toast.info('Rien à coller : copier d’abord des blocs');
  }

  function abandonnerModifications(): boolean {
    return !modifie || confirm('Abandonner les modifications non enregistrées ?');
  }

  /** Liste des programmes, quand aucun n'est demandé. */
  let programmes = $state<{ id: string; nom: string; etat: string }[] | null>(null);

  const date = new Intl.DateTimeFormat('fr-FR', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });

  function appliquerDirect(notification: BlockNotification) {
    if (versionVue) return;
    const blockRef = blockInstances.get(notification.id);
    if (!blockRef) return;
    blockRef.value.state = notification.state ?? 'running';
    blockRef.value.faultReason = notification.faultReason;
    for (const change of notification.changes) {
      const pins = change.source === 'input' ? blockRef.value.inputs : blockRef.value.outputs;
      if (pins[change.name]) pins[change.name].value = change.value;
    }
  }

  onMount(() => {
    (async () => {
      id = idDuProgramme();
      try {
        await initialiser();
        void catalogue.charger();
        panneau = window.innerWidth >= 1200;
        if (!id) {
          const l = await fetch('/api/automatismes').then((r) => r.json());
          programmes = (l.automatismes ?? [])
            .filter((a: { genre: string }) => a.genre === 'programme')
            .map((a: { id: string; nom: string; etat: string }) => ({ id: a.id, nom: a.nom, etat: a.etat }));
          pret = true;
          return;
        }
        await ouvrirEnService();
        pret = true;
        startWatch(
          appliquerDirect,
          (bloc, broche) => !!blockInstances.get(bloc)?.value.inputs[broche]?.isConnected,
          (e) => console.warn('valeurs en direct :', e),
        );
      } catch (e) {
        erreur = String(e instanceof Error ? e.message : e);
      }
    })();

    const handleKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)
      ) {
        return;
      }
      const mod = event.metaKey || event.ctrlKey;
      if (mod && (event.key === 's' || event.key === 'S')) {
        event.preventDefault();
        void onSave();
        return;
      }
      if (model.lectureSeule) return;
      if (mod && (event.key === 'c' || event.key === 'C')) {
        const selected = model.nodes.filter((n) => n.selected);
        if (selected.length) {
          event.preventDefault();
          clipboardWrite(selected, model.edges);
        }
        return;
      }
      if (mod && (event.key === 'v' || event.key === 'V')) {
        if (clipboardHasContent()) {
          event.preventDefault();
          void pasteSelection();
        }
      }
    };

    const avantDepart = (e: BeforeUnloadEvent) => {
      if (modifie) e.preventDefault();
    };
    window.addEventListener('keydown', handleKeyDown);
    window.addEventListener('beforeunload', avantDepart);
    return () => {
      window.removeEventListener('keydown', handleKeyDown);
      window.removeEventListener('beforeunload', avantDepart);
    };
  });

  /** Dessine un programme (remplace le dessin). */
  function dessiner(programme: unknown) {
    const { nodes: newNodes, edges: newEdges, places } = prepare(programme);
    model.clearAll();
    const nodes = newNodes.map((node) => {
      const blockValue = $state(instanceDuNoeud(node, blocks));
      const block = { value: blockValue };
      blockInstances.set(node.id, block);
      node.data = block;
      return node;
    });
    model.nodes = nodes;
    model.edges = newEdges;
    recalculerConnexions(blockInstances.values(), model.edges);
    reference = null;
    if (Object.keys(places).length) void recalerApresMesure(places);
    else {
      fixerReference();
      fitTrigger += 1;
    }
  }

  /** Recale les blocs disposés à l'ouverture une fois mesurés à l'écran (2 s au plus). */
  async function recalerApresMesure(places: Record<string, { x: number; y: number }>) {
    const fin = Date.now() + 2000;
    while (Date.now() < fin) {
      await new Promise((r) => requestAnimationFrame(r));
      const r = recaler(model.nodes, places);
      if (r) {
        model.nodes = r;
        break;
      }
    }
    fixerReference();
    fitTrigger += 1;
  }

  async function ouvrirEnService() {
    if (!id) return;
    const a = await api.lire(id);
    if (!a.programme) throw new Error(`« ${id} » n'est pas un programme`);
    original = a;
    versionVue = null;
    model.lectureSeule = false;
    model.roles = { ...(a.santuario.objets ?? {}) };
    dessiner(a.programme);
  }

  async function onReload() {
    if (!abandonnerModifications()) return;
    try {
      await ouvrirEnService();
      toast.success('Version en service rechargée');
    } catch (e) {
      toast.error(`Lecture impossible : ${e instanceof Error ? e.message : e}`);
    }
  }

  async function onOpenVersion(v: VersionResume) {
    if (!id || !abandonnerModifications()) return;
    try {
      const a = await api.version(id, v.id);
      if (!a.programme) throw new Error(`la version ${v.id} n'est pas un programme`);
      versionVue = v;
      model.lectureSeule = true;
      model.roles = { ...(a.santuario?.objets ?? {}) };
      dessiner(a.programme);
    } catch (e) {
      toast.error(`Version ${v.id} : ${e instanceof Error ? e.message : e}`);
    }
  }

  async function onRestore() {
    if (!id || !versionVue) return;
    const v = versionVue.id;
    try {
      const r = await fetch(`/api/automatismes/${encodeURIComponent(id)}/restaurer`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ version: v }),
      });
      const corps = await r.json().catch(() => ({}));
      if (!r.ok) throw new Error(corps.erreur ?? `HTTP ${r.status}`);
      await ouvrirEnService();
      toast.success(
        corps.version ? `Version ${v} restaurée (nouvelle version ${corps.version})` : `Version ${v} : déjà en service`,
      );
    } catch (e) {
      toast.error(`Restauration impossible : ${e instanceof Error ? e.message : e}`);
    }
  }

  async function onSave() {
    if (!original || model.lectureSeule || enregistrement) return;
    // Règle prioritaire (énergie) : la nouvelle version remplace aussitôt celle en service.
    if (
      original.santuario.prioritaire &&
      !confirm(`Enregistrer la règle prioritaire « ${original.santuario.nom ?? original.santuario.id} » ? La nouvelle version remplace aussitôt celle en service.`)
    )
      return;
    enregistrement = true;
    try {
      const programme = enregistrer(original.programme, model.nodes, model.edges);
      const santuario = { ...original.santuario, objets: $state.snapshot(model.roles) };
      const r = await api.ecrire({ santuario, programme });
      original = { santuario, programme };
      fixerReference();
      if (r.version == null) toast.info('Aucune modification : pas de nouvelle version');
      else toast.success(`Version ${r.version} enregistrée`);
      if (r.erreur_chargement) toast.warning(r.erreur_chargement, { duration: 15000 });
    } catch (e) {
      toast.error(`Enregistrement refusé : ${e instanceof Error ? e.message : e}`, { duration: 20000 });
    } finally {
      enregistrement = false;
    }
  }

  function onConnectStart(_event: MouseEvent | TouchEvent, params: OnConnectStartParams) {
    connSource = params;
  }

  async function onConnect(conn: Connection) {
    if (!connSource) return;
    if (connSource.handleType === 'target') {
      conn = {
        source: conn.target,
        target: conn.source,
        sourceHandle: conn.targetHandle,
        targetHandle: conn.sourceHandle,
      };
    }
    connSource = undefined;
    const data = await command.createLink(
      conn.source,
      conn.target,
      conn.sourceHandle ?? '',
      conn.targetHandle ?? '',
    );
    const link = model.edges.find(
      (e) =>
        e.target === conn.target &&
        e.source === conn.source &&
        e.sourceHandle === conn.sourceHandle &&
        e.targetHandle === conn.targetHandle,
    );
    if (link && data) {
      link.data = data;
      model.edges = [...model.edges];
    }
    recalculerConnexions(blockInstances.values(), model.edges);
  }

  async function pasteSelection() {
    const clip = clipboardRead();
    if (!clip) return;
    model.nodes = model.nodes.map((n) => (n.selected ? { ...n, selected: false } : n));
    const OFFSET = 40;
    // eslint-disable-next-line svelte/prefer-svelte-reactivity
    const idMap = new Map<string, string>();
    const newNodes = [];
    for (const cn of clip.nodes) {
      const newId = await command.addBlock(cn.desc.name, undefined, cn.desc.lib);
      idMap.set(cn.originalId, newId);
      const blockValue = $state(blockInstance(newId, cn.desc));
      blockValue.label = cn.label;
      blockValue.widget = cn.widget ? cloneWidget(cn.widget) : undefined;
      for (const [name, pin] of Object.entries(cn.inputs)) {
        if (blockValue.inputs[name] && pin.value != null && !pin.isConnected) {
          blockValue.inputs[name].value = pin.value;
        }
      }
      const block = { value: blockValue };
      blockInstances.set(newId, block);
      newNodes.push({
        id: newId,
        type: 'custom',
        position: { x: cn.position.x + OFFSET, y: cn.position.y + OFFSET },
        data: block,
        selected: true,
      });
    }
    const newEdges = [];
    for (const ce of clip.edges) {
      const newSource = idMap.get(ce.source);
      const newTarget = idMap.get(ce.target);
      if (!newSource || !newTarget) continue;
      const linkData = await command.createLink(newSource, newTarget, ce.sourceHandle, ce.targetHandle);
      newEdges.push({
        id: linkData?.id ?? nouvelId(),
        source: newSource,
        target: newTarget,
        sourceHandle: ce.sourceHandle,
        targetHandle: ce.targetHandle,
        type: 'smoothstep',
        data: linkData,
      });
    }
    model.nodes = [...model.nodes, ...newNodes];
    model.edges = [...model.edges, ...newEdges];
    recalculerConnexions(blockInstances.values(), model.edges);
    model.currentBlock = newNodes[0];
    model.currentEdge = undefined;
  }
</script>

<svelte:head>
  <title>{original?.santuario.nom ?? id ?? 'Programmes'} — home-rules</title>
</svelte:head>

{#if erreur}
  <div class="flex h-[calc(100dvh-var(--socle-barre-h,0px)-var(--socle-bas-h,0px))] items-center justify-center p-6">
    <div class="max-w-lg rounded-lg border p-6 shadow">
      <h1 class="mb-2 text-lg font-semibold">Programme indisponible</h1>
      <p class="mb-4 text-sm text-muted-foreground">{erreur}</p>
      <a class="text-sm underline" href="/#/automatismes">Retour à l'éditeur des automatismes</a>
    </div>
  </div>
{:else if pret && !id}
  <div class="flex h-[calc(100dvh-var(--socle-barre-h,0px)-var(--socle-bas-h,0px))] items-center justify-center p-6">
    <div class="w-full max-w-lg rounded-lg border p-6 shadow">
      <h1 class="mb-4 text-lg font-semibold">Programmes</h1>
      {#if programmes && programmes.length}
        <ul class="space-y-1">
          {#each programmes as p (p.id)}
            <li>
              <a class="flex justify-between rounded px-2 py-1 hover:bg-muted" href={`?id=${encodeURIComponent(p.id)}`}>
                <span>{p.nom}</span>
                <span class="text-xs text-muted-foreground">{p.id} · {p.etat}</span>
              </a>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="text-sm text-muted-foreground">Aucun programme.</p>
      {/if}
      <a class="mt-4 inline-block text-sm underline" href="/#/automatismes">Retour à l'éditeur des automatismes</a>
    </div>
  </div>
{:else}
  <div class="flex h-[calc(100dvh-var(--socle-barre-h,0px)-var(--socle-bas-h,0px))] w-full overflow-hidden">
    <div class="relative flex-1">
      <SvelteFlow
        bind:nodes={model.nodes}
        bind:edges={model.edges}
        {nodeTypes}
        colorMode={theme.sombre ? 'dark' : 'light'}
        defaultEdgeOptions={{ type: 'smoothstep' }}
        minZoom={0.2}
        maxZoom={4}
        elevateEdgesOnSelect={true}
        nodesDraggable={!model.lectureSeule}
        nodesConnectable={!model.lectureSeule}
        deleteKey={model.lectureSeule ? null : ['Backspace', 'Delete']}
        onconnect={onConnect}
        onconnectstart={onConnectStart}
        onnodeclick={({ node }) => {
          model.currentEdge = undefined;
          model.currentBlock = node;
        }}
        onedgeclick={({ edge }) => {
          model.currentBlock = undefined;
          model.currentEdge = edge;
        }}
        ondelete={({ nodes: deletedNodes, edges: deletedEdges }) => {
          for (const node of deletedNodes ?? []) {
            command.removeBlock(node.id);
            blockInstances.delete(node.id);
          }
          recalculerConnexions(blockInstances.values(), model.edges);
          if (model.currentEdge && deletedEdges?.some((e) => e.id === model.currentEdge!.id)) {
            model.currentEdge = undefined;
          }
          if (model.currentBlock && deletedNodes?.some((n) => n.id === model.currentBlock!.id)) {
            model.currentBlock = undefined;
          }
        }}
      >
        <Background patternColor="#aaa" gap={8} />
        <!-- Au-dessus de la barre d'outils, qui occupe le bas de la page. -->
        <Controls class="mb-22! max-sm:mb-36!" />
        <MiniMap class="mb-22! hidden sm:block" />
        <FitView trigger={fitTrigger} />
        <Panel position="top-left">
          <div class="rounded-lg border bg-background/90 px-3 py-2 shadow-sm">
            <div class="font-semibold">{original?.santuario.nom ?? id}</div>
            <div class="text-xs text-muted-foreground">
              {id} · {original?.santuario.etat ?? ''}
            </div>
            {#if modifie}
              <div class="mt-1 text-xs font-medium text-(--s-attention)">● Modifications non enregistrées</div>
            {/if}
          </div>
        </Panel>
        {#if versionVue}
          <Panel position="top-center">
            <div class="flex items-center gap-3 rounded-lg border border-(--s-attention) bg-(--s-fond-attention) px-3 py-2 text-sm shadow-sm">
              <span>
                Version {versionVue.id} du {date.format(new Date(versionVue.ts))} — lecture seule
              </span>
              <button class="rounded border px-2 py-0.5 hover:bg-background" onclick={onRestore}>
                Restaurer cette version
              </button>
              <button class="rounded border px-2 py-0.5 hover:bg-background" onclick={onReload}>
                Revenir à la version en service
              </button>
            </div>
          </Panel>
        {/if}
        {#if pret}
          <Panel position="bottom-center">
            <ToolBar
              {id}
              objets={panneau}
              onObjets={() => (panneau = !panneau)}
              {blocks}
              lectureSeule={model.lectureSeule}
              {enregistrement}
              onAddBlock={(desc) => {
                model.addBlock(desc).catch((err) => toast.error(`Bloc « ${desc.dis} » : ${err}`));
              }}
              {onSave}
              {onReload}
              chargerVersions={() => api.versions(id ?? '')}
              {onOpenVersion}
              nom={original?.santuario.nom ?? id ?? ''}
              {enPause}
              onPause={() => {
                enPause = !enPause;
                pauserDirect(enPause);
              }}
              {onChoisirProgramme}
              {onNouveau}
              {onCopier}
              {onColler}
            />
          </Panel>
        {/if}
      </SvelteFlow>
    </div>
    {#if panneau && pret && id}
      <PanneauObjets onClose={() => (panneau = false)} />
    {/if}
  </div>
  <ListeChoix />
{/if}
