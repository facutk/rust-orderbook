import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Served by the Rust server at /, with the Vite dev server proxying
// /status and all /api/* requests to the backend during development.
export default defineConfig({
  base: '/',
  plugins: [react()],
  server: {
    proxy: {
      '/status': 'http://127.0.0.1:3000',
      '/api': 'http://127.0.0.1:3000',
    },
  },
});
