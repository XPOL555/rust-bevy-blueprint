import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Vite configuration for the blueprint editor.  It uses the React plugin to
// support JSX and HMR.  When building for production the assets are emitted
// into the `dist` directory, which our Rust server serves at runtime.
export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: {
      '/api': {
        target: 'http://localhost:3030',
        changeOrigin: true,
        rewrite: (path) => path.replace("/^/api/", ''),
      },
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
});