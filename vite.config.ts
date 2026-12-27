import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import fs from 'node:fs';
import path from 'node:path';

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      name: 'luma-build-graph',
      generateBundle(_, bundle) {
        const graph = Object.values(bundle).flatMap((c) =>
          c.type === 'chunk'
            ? [
                {
                  file: c.fileName,
                  imports: c.imports,
                  dynamicImports: c.dynamicImports,
                  entry: c.isEntry,
                  modules: Object.entries(c.modules).map(([id, m]) => ({
                    id: id
                      .replaceAll('\\', '/')
                      .replace(path.resolve(__dirname).replaceAll('\\', '/') + '/', '')
                      .split('/node_modules/')
                      .pop()
                      ?.split('/src/')
                      .pop()
                      ?.split('/')
                      .slice(-5)
                      .join('/'),
                    renderedLength: m.renderedLength,
                  })),
                },
              ]
            : []
        );
        fs.mkdirSync('artifacts/w3', { recursive: true });
        fs.writeFileSync('artifacts/w3/graph.json', JSON.stringify(graph, null, 2));
      },
    },
  ],
  clearScreen: false,
  resolve: {
    alias: {
      '@': path.resolve(__dirname, 'src'),
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: '127.0.0.1',
  },
  build: {
    target: 'es2022',
    modulePreload: { polyfill: false },
    outDir: 'dist',
    sourcemap: false,
    chunkSizeWarningLimit: 950,
    rollupOptions: {
      output: {
        onlyExplicitManualChunks: true,
        manualChunks(id) {
          const norm = id.replace(/\\/g, '/');
          if (!norm.includes('node_modules')) {
            if (
              /\/src\/(store|api|theme|utils|runtime|types)\//.test(norm) &&
              !norm.includes('mockClient') &&
              !norm.includes('fingerprintAudit') &&
              !norm.endsWith('.css')
            )
              return 'app-core';
            if (
              /\/src\/components\/ui\/(toast|button|tooltip|input|textarea|checkbox|switch|badge|separator|dialog|tabs|popover)\.tsx$/.test(
                norm
              ) ||
              norm.endsWith('/src/lib/cn.ts')
            )
              return 'luma-ui';
            if (norm.includes('/src/utils/fingerprintAudit')) return 'fingerprint-audit';
            if (
              /\/src\/components\/(BrandLogo|WindowControls|WindowsCells|LumaEmptyState)\.tsx$/.test(
                norm
              )
            )
              return 'window-ui';
            if (norm.includes('/src/components/AppShell')) return 'app-shell';
            if (norm.includes('/src/pages/WindowsPage')) {
              return 'page-windows';
            }
            return undefined;
          }

          if (
            norm.includes('node_modules/react/') ||
            norm.includes('node_modules/react-dom/') ||
            norm.includes('node_modules/scheduler/') ||
            norm.includes('node_modules/use-sync-external-store/') ||
            norm.includes('node_modules/zustand/')
          ) {
            return 'vendor-react';
          }
          // Shared icons on the static toolbar and table paths. Group only
          // those icons to avoid eagerly loading the other route glyphs.
          if (
            norm.includes('lucide-react/dist/esm/') &&
            (!norm.includes('/icons/') ||
              /\/(key-round|layout-grid|check|loader-circle|minus|x|triangle-alert|wifi|globe|shield-check|smartphone|square|trash-2|plus|chevron-down|copy|search|chevron-right|copy-plus|download|pen-line|send|play|rotate-ccw|layers|info|zap|chevron-left|arrow-down-up|grip-vertical|ellipsis-vertical|star)\.js$/.test(
                norm
              ))
          )
            return 'window-icons';
          if (norm.includes('node_modules/@tauri-apps/')) {
            return 'vendor-tauri';
          }

          if (norm.includes('node_modules/tailwind-merge/')) return 'luma-ui';
          if (norm.includes('node_modules/@tanstack/')) {
            return 'vendor-virtual';
          }
          return undefined;
        },
      },
    },
  },
});
