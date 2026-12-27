import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// Construit dans dist/, copié dans /usr/local/share/santuario-maison/ui (`[http] ui` du service).
// En développement, /api et /socle sont relayés vers le service lancé sur ce poste.
const cible = process.env.MAISON ?? 'http://127.0.0.1:8100';

export default defineConfig({
  plugins: [react()],
  build: { outDir: 'dist', emptyOutDir: true, sourcemap: false, assetsInlineLimit: 0 },
  server: { proxy: { '/api': cible, '/socle': cible } },
});
