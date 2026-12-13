import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tauri from './src-tauri/tauri.conf.json';

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // The version release tags are checked against, so the status bar matches the download.
  define: { __APP_VERSION__: JSON.stringify(tauri.version) },
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: { target: 'es2022', sourcemap: false },
  test: { environment: 'node', include: ['src/**/*.test.ts'] },
});
