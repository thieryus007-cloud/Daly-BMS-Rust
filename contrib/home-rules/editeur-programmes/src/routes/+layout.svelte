<script lang="ts">
  import '../app.css';
  import { Toaster } from '#lib/components/ui/sonner/index.js';
  import { theme } from '#lib/theme.svelte.js';

  let { children } = $props();
</script>

{@render children()}
<Toaster theme={theme.sombre ? 'dark' : 'light'} />
