import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../..');
const outDir = path.resolve(repoRoot, '.build/ui');

function copyDir(src: string, dst: string): void {
  fs.mkdirSync(dst, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const srcPath = path.join(src, entry.name);
    const dstPath = path.join(dst, entry.name);
    if (entry.isDirectory()) {
      copyDir(srcPath, dstPath);
    } else if (entry.isFile()) {
      fs.copyFileSync(srcPath, dstPath);
    }
  }
}

function copyAdaptersPlugin(): Plugin {
  return {
    name: 'ride-atlas-copy-adapters',
    writeBundle() {
      copyDir(path.join(__dirname, 'vendor/maplibre'), path.join(outDir, 'maplibre'));
      for (const file of [
        'maplibre-adapter.js',
        'analytics-adapter.js',
        'pwa-adapter.js',
      ]) {
        fs.copyFileSync(
          path.join(__dirname, 'js', file),
          path.join(outDir, file),
        );
      }
      // Remove maplibre-gl.css duplicate if Vite already bundled it via import.
      const dupCss = path.join(outDir, 'maplibre/maplibre-gl.css');
      if (fs.existsSync(dupCss)) {
        fs.rmSync(dupCss);
      }
    },
  };
}

export default defineConfig({
  base: '/app/',
  esbuild: {
    jsx: 'automatic',
    jsxImportSource: 'preact',
  },
  plugins: [copyAdaptersPlugin()],
  build: {
    outDir,
    emptyOutDir: true,
    assetsDir: '',
    rollupOptions: {
      input: {
        main: path.resolve(__dirname, 'index.html'),
        widgets: path.resolve(__dirname, 'src/site-widgets.tsx'),
      },
      output: {
        entryFileNames: (chunk) =>
          chunk.name === 'widgets' ? 'site-widgets-[hash].js' : 'ride-atlas-map-[hash].js',
        chunkFileNames: 'chunk-[hash].js',
        assetFileNames: 'asset-[hash][extname]',
      },
    },
  },
});
