<script lang="ts">
  import type { Block } from '#lib/Block.js';
  import GenericBlock from './blocks/GenericBlock.svelte';

  interface Props {
    data: { value: Block };
  }

  let { data }: Props = $props();
</script>

<GenericBlock {data} />
