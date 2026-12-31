import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, transformWithEsbuild, type Plugin } from 'vite';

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

function stripSourceMappingUrl(filePath: string): void {
  if (!fs.existsSync(filePath)) return;
  const content = fs.readFileSync(filePath, 'utf8');
  const stripped = content.replace(/\n?\/\/# sourceMappingURL=[^\r\n]+\s*$/, '\n');
  if (stripped !== content) {
    fs.writeFileSync(filePath, stripped);
  }
}

function copyAdaptersPlugin(): Plugin {
  return {
    name: 'ride-atlas-copy-adapters',
    async writeBundle() {
      copyDir(path.join(__dirname, 'vendor/maplibre'), path.join(outDir, 'maplibre'));
      stripSourceMappingUrl(path.join(outDir, 'maplibre/maplibre-gl.mjs'));
      stripSourceMappingUrl(path.join(outDir, 'maplibre/maplibre-gl-worker.mjs'));
      const replacements = new Map<string, string>();
      for (const file of [
        'maplibre-adapter.js',
        'analytics-adapter.js',
        'pwa-adapter.js',
      ]) {
        const srcPath = path.join(__dirname, 'js', file);
        const raw = fs.readFileSync(srcPath, 'utf8');
        const result = await transformWithEsbuild(raw, file, {
          loader: 'js',
          minify: true,
          target: 'es2020',
        });
        const hash = crypto.createHash('sha256').update(result.code).digest('hex').slice(0, 8);
        const stem = file.replace(/\.js$/, '');
        const hashedName = `${stem}-${hash}.js`;
        fs.writeFileSync(path.join(outDir, hashedName), result.code);
        replacements.set(`/app/${file}`, `/app/${hashedName}`);
      }
      const indexHtmlPath = path.join(outDir, 'index.html');
      if (fs.existsSync(indexHtmlPath)) {
        let html = fs.readFileSync(indexHtmlPath, 'utf8');
        for (const [orig, hashed] of replacements) {
          html = html.split(orig).join(hashed);
        }
        fs.writeFileSync(indexHtmlPath, html);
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
