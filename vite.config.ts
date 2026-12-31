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
      load(id) {
        if (process.env.LUMA_FULL_CN === '1' && id.replaceAll('\\', '/').endsWith('/src/lib/cn.ts'))
          return "import {clsx} from 'clsx';import {twMerge} from 'tailwind-merge';export const cn=(...x)=>twMerge(clsx(x));";
        return null;
      },
      generateBundle(_, bundle) {
        const seen = new Set<string>();
        function visit(file: string) {
          if (seen.has(file)) return;
          seen.add(file);
          const chunk = bundle[file];
          if (chunk?.type !== 'chunk') return;
          for (const id of Object.keys(chunk.modules)) {
            if (id.replaceAll('\\', '/').includes('/@base-ui/')) {
              throw new Error('Static Base UI dependency: ' + file + ' -> ' + id);
            }
          }
          chunk.imports.forEach(visit);
        }
        for (const c of Object.values(bundle))
          if (c.type === 'chunk' && c.isEntry) visit(c.fileName);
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
    modulePreload: {
      polyfill: false,
      // The entry already imports these modules. Do not repeat their paths
      // in the preload dependency arrays of every async view.
      resolveDependencies(_, deps, { hostType }) {
        return hostType === 'html'
          ? deps
          : deps.filter(
              (d) => !/^assets\/(app-core|vendor-react|page-windows)-/.test(d)
            );
      },
    },
    outDir: 'dist',
    sourcemap: false,
    chunkSizeWarningLimit: 950,
    rollupOptions: {
      output: {
        onlyExplicitManualChunks: true,
        manualChunks(id) {
          if (id.includes('commonjsHelpers.js')) return 'vendor-react';
          const norm = id.replace(/\\/g, '/');
          if (!norm.includes('node_modules')) {
            if (
              /\/src\/(store|api|theme|utils|runtime|types)\//.test(norm) &&
              !norm.includes('mockClient') &&
              !norm.includes('flagshipClient') &&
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
              return 'app-core';
            if (norm.includes('/src/utils/fingerprintAudit')) return 'fingerprint-audit';
            if (
              /\/src\/components\/(BrandLogo|WindowControls|WindowsCells|LumaEmptyState)\.tsx$/.test(
                norm
              )
            )
              return 'app-core';
            if (norm.includes('/src/components/AppShell') || norm.includes('/src/components/app-shell/'))
              return 'app-core';
            if (
              norm.includes('/src/pages/WindowsPage') ||
              (norm.includes('/src/pages/windows/') &&
                !norm.includes('/windows/paged/') &&
                !norm.endsWith('/Dialogs.tsx'))
            ) {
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
              /\/(activity|arrow-down-up|arrow-left|arrow-right-left|bell|blocks|bookmark|check|chevron-down|chevron-left|chevron-right|cloud|columns-3|copy|copy-plus|cpu|database|download|ellipsis-vertical|film|folder-kanban|folder-open|funnel|git-compare-arrows|globe|grip-vertical|hard-drive|info|key-round|keyboard|layers|layout-dashboard|layout-grid|layout-list|loader-circle|minus|palette|panel-left-close|panel-left-open|pen-line|pin|play|plus|puzzle|radar|refresh-cw|rotate-ccw|search|send|settings|shield-check|smartphone|square|star|tag|terminal|trash-2|triangle-alert|wifi|x|zap)\.js$/.test(
                norm
              ))
          )
            return 'app-core';
          if (norm.includes('lucide-react/dist/esm/icons/')) return 'route-icons';
          if (norm.includes('node_modules/@tauri-apps/api/')) {
            return 'app-core';
          }

          if (norm.includes('node_modules/@tanstack/')) {
            return 'vendor-virtual';
          }
          return undefined;
        },
      },
    },
  },
});
