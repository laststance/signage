import { resolve } from 'node:path'

import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

const root = import.meta.dirname

export default defineConfig({
  root: 'app',
  // Keep Rust errors from `tauri dev` on screen.
  clearScreen: false,
  // `devUrl` in src-tauri/tauri.conf.json names this port.
  server: { port: 1420, strictPort: true },
  build: {
    outDir: resolve(root, 'out'),
    emptyOutDir: true,
    // macOS 13.0 has the WebKit of Safari 16.
    target: 'safari16',
    rolldownOptions: {
      input: {
        index: resolve(root, 'app/index.html'),
        settings: resolve(root, 'app/settings.html'),
      },
    },
  },
  resolve: {
    alias: {
      '@/app': resolve(root, 'app'),
      '@/lib': resolve(root, 'lib'),
    },
  },
  plugins: [react(), tailwindcss()],
  test: {
    root,
    environment: 'jsdom',
    include: ['app/**/*.test.tsx', 'lib/**/*.test.tsx'],
    setupFiles: ['app/test-setup.ts'],
    restoreMocks: true,
  },
})
