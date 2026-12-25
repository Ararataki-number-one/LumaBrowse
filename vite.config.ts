import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import path from 'node:path';

export default defineConfig({
  plugins: [react(), tailwindcss()],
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
    outDir: 'dist',
    sourcemap: false,
    chunkSizeWarningLimit: 950,
    rollupOptions: {
      output: {
        manualChunks(id) {
          const norm = id.replace(/\\/g, '/');
          if (!norm.includes('node_modules')) {
            if (norm.includes('/src/components/ui/')) {
              return 'luma-ui';
            }
            if (norm.includes('/src/pages/WindowsPage')) {
              return 'page-windows';
            }
            return undefined;
          }
          if (
            norm.includes('node_modules/@base-ui/') ||
            norm.includes('node_modules/@floating-ui/') ||
            norm.includes('node_modules/tabbable/') ||
            norm.includes('node_modules/class-variance-authority/') ||
            norm.includes('node_modules/clsx/') ||
            norm.includes('node_modules/tailwind-merge/')
          ) {
            return 'vendor-base-ui';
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
          if (norm.includes('node_modules/@tauri-apps/')) {
            return 'vendor-tauri';
          }
          if (norm.includes('node_modules/lucide-react/')) {
            return 'vendor-icons';
          }
          if (norm.includes('node_modules/@tanstack/')) {
            return 'vendor-virtual';
          }
          if (
            norm.includes('node_modules/antd/') ||
            norm.includes('node_modules/@ant-design/') ||
            norm.includes('node_modules/rc-') ||
            norm.includes('node_modules/@rc-component/') ||
            norm.includes('node_modules/dayjs/')
          ) {
            return 'vendor-antd';
          }
          return undefined;
        },
      },
    },
  },
});
