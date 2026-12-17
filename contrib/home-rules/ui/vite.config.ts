import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// Construit dans dist/, copié par le déploiement dans /usr/local/share/home-rules/ui
// (`[http] ui` du service). En développement, l'API est relayée vers le service du Pi5 :
// HOME_RULES=http://<pi5>:8092 npm run dev
const cible = process.env.HOME_RULES ?? 'http://127.0.0.1:8092';

export default defineConfig({
  plugins: [react()],
  base: '/',
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    chunkSizeWarningLimit: 8000,
    sourcemap: false,
  },
  worker: { format: 'es' },
  server: {
    proxy: { '/api': cible },
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    },
  },
});
