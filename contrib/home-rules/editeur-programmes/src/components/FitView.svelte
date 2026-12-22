<script lang="ts">
  import { tick } from 'svelte';
  import { useSvelteFlow } from '@xyflow/svelte';
  import { model } from '#lib/model.svelte.js';

  interface Props {
    /** Increment to request a re-fit. */
    trigger: number;
    padding?: number;
  }

  let { trigger, padding = 0.15 }: Props = $props();
  const { fitView, getNode, getZoom, setCenter, flowToScreenPosition } = useSvelteFlow();

  // Bloc ajouté hors de la vue (sous la barre d'outils, au bord) : la vue se centre dessus.
  $effect(() => {
    const id = model.aMontrer;
    if (!id) return;
    const attente = setTimeout(() => {
      model.aMontrer = null;
      const n = getNode(id);
      const conteneur = document.querySelector('.svelte-flow')?.getBoundingClientRect();
      if (!n || !conteneur) return;
      const w = n.measured?.width ?? 200, h = n.measured?.height ?? 100;
      const a = flowToScreenPosition({ x: n.position.x, y: n.position.y });
      const b = flowToScreenPosition({ x: n.position.x + w, y: n.position.y + h });
      // Marge du bas : barre d'outils et mini-carte.
      const visible = a.x >= conteneur.left && a.y >= conteneur.top && b.x <= conteneur.right && b.y <= conteneur.bottom - 140;
      if (!visible) setCenter(n.position.x + w / 2, n.position.y + h / 2, { zoom: getZoom(), duration: 300 });
    }, 80);
    return () => clearTimeout(attente);
  });

  $effect(() => {
    // Re-run whenever `trigger` changes; `void` discards the read so
    // ESLint doesn't flag the dependency as an unused expression, and
    // tick() lets the new nodes mount first so SvelteFlow can measure
    // them before fitting.
    void trigger;
    tick().then(() => {
      // Cap at 1× so small layouts don't get blown up to fill the viewport
      // (SvelteFlow's `maxZoom` of 4 would otherwise let fitView zoom in).
      fitView({ padding, maxZoom: 1 });
    });
  });
</script>
