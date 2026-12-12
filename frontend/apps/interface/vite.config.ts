import { fileURLToPath, URL } from 'node:url';
import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import { iconFont } from '../../packages/shared/build/iconFont';

export default defineConfig({
  base: process.env.VITE_BASE ?? '/',
  plugins: [vue(), iconFont()],
  resolve: {
    alias: {
      '@chalie/shared': fileURLToPath(new URL('../../packages/shared/src', import.meta.url)),
    },
  },
  css: {
    preprocessorOptions: { scss: { api: 'modern-compiler' } },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL('./index.html', import.meta.url)),
        login: fileURLToPath(new URL('./login/index.html', import.meta.url)),
        onboarding: fileURLToPath(new URL('./on-boarding/index.html', import.meta.url)),
      },
    },
  },
});
