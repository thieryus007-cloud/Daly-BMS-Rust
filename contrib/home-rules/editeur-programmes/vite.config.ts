import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';
import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';

// Éditeur graphique des programmes de home-rules (F14), servi par le service sous
// /programmes. Le build s'écrit dans l'éditeur des automatismes (ui/dist/programmes), qui
// est copié tel quel sur le Pi5. En développement, /api est relayé vers l'instance d'essai
// (HOME_RULES).
const SORTIE = '../ui/dist/programmes';

export default defineConfig(({ command }) => ({
  plugins: [
    tailwindcss(),
    sveltekit({
      preprocess: vitePreprocess(),
      adapter: adapter({ pages: SORTIE, assets: SORTIE, fallback: 'index.html' }),
      paths: {
        base: command === 'build' ? '/programmes' : '',
      },
    }),
  ],
  build: {
    target: 'esnext',
  },
  server: {
    proxy: { '/api': process.env.HOME_RULES ?? 'http://192.168.1.141:8093' },
  },
}));
