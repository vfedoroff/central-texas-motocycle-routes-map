import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import path from 'node:path';
import process from 'node:process';

const root = process.env.TEST_WEB_ROOT || 'dist';
const port = Number(process.env.PORT || '8000');
const apiProxy = (process.env.API_PROXY || '').trim();

if (!apiProxy) {
  const child = spawn(
    'npx',
    ['http-server', root, '-p', String(port), '-c-1', '--cors'],
    { stdio: 'inherit' },
  );

  child.on('exit', (code) => {
    process.exit(code ?? 0);
  });
} else {
  const rootDir = path.resolve(root);
  const proxyTarget = new URL(apiProxy);
  const proxyTransport = proxyTarget.protocol === 'https:' ? https : http;

  const MIME_TYPES = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'application/javascript; charset=utf-8',
    '.mjs': 'application/javascript; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
    '.svg': 'image/svg+xml',
    '.png': 'image/png',
    '.jpg': 'image/jpeg',
    '.jpeg': 'image/jpeg',
    '.webp': 'image/webp',
    '.avif': 'image/avif',
    '.ico': 'image/x-icon',
    '.gpx': 'application/gpx+xml',
    '.geojson': 'application/geo+json',
    '.xml': 'application/xml; charset=utf-8',
    '.webmanifest': 'application/manifest+json; charset=utf-8',
    '.wasm': 'application/wasm',
  };

  function handleProxy(req, res) {
    const reqUrl = req.url || '/';
    const headers = { ...req.headers, host: proxyTarget.host };
    const proxyReq = proxyTransport.request(
      {
        protocol: proxyTarget.protocol,
        hostname: proxyTarget.hostname,
        port: proxyTarget.port || (proxyTarget.protocol === 'https:' ? 443 : 80),
        method: req.method,
        path: reqUrl,
        headers,
      },
      (proxyRes) => {
        res.writeHead(proxyRes.statusCode || 502, proxyRes.headers);
        proxyRes.pipe(res);
      },
    );

    proxyReq.on('error', () => {
      if (!res.headersSent) {
        res.writeHead(502, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' });
      }
      res.end(
        JSON.stringify({
          error: 'api_proxy_unavailable',
          message: `Could not reach upstream API at ${apiProxy}`,
        }),
      );
    });

    req.pipe(proxyReq);
  }

  function resolveStaticPath(pathname) {
    let decoded;
    try {
      decoded = decodeURIComponent(pathname);
    } catch {
      return null;
    }
    const safeRel = decoded.replace(/^\/+/, '');
    const candidate = path.resolve(rootDir, safeRel);
    if (candidate !== rootDir && !candidate.startsWith(rootDir + path.sep)) {
      return null;
    }
    if (fs.existsSync(candidate)) {
      const stat = fs.statSync(candidate);
      if (stat.isDirectory()) {
        const indexPath = path.join(candidate, 'index.html');
        if (fs.existsSync(indexPath) && fs.statSync(indexPath).isFile()) {
          return indexPath;
        }
        return null;
      }
      if (stat.isFile()) return candidate;
    }
    if (!decoded.endsWith('/')) {
      const indexPath = path.join(candidate, 'index.html');
      if (
        indexPath.startsWith(rootDir + path.sep) &&
        fs.existsSync(indexPath) &&
        fs.statSync(indexPath).isFile()
      ) {
        return indexPath;
      }
    }
    return null;
  }

  const server = http.createServer((req, res) => {
    const parsed = new URL(req.url || '/', `http://127.0.0.1:${port}`);
    if (parsed.pathname === '/api/v1' || parsed.pathname.startsWith('/api/v1/')) {
      handleProxy(req, res);
      return;
    }

    const filePath = resolveStaticPath(parsed.pathname);
    if (!filePath) {
      const notFoundPath = path.join(rootDir, '404.html');
      res.writeHead(404, {
        'Content-Type': 'text/html; charset=utf-8',
        'Cache-Control': 'no-cache',
      });
      if (fs.existsSync(notFoundPath)) {
        fs.createReadStream(notFoundPath).pipe(res);
      } else {
        res.end('Not found');
      }
      return;
    }

    const ext = path.extname(filePath).toLowerCase();
    res.writeHead(200, {
      'Content-Type': MIME_TYPES[ext] || 'application/octet-stream',
      'Cache-Control': 'no-cache',
      'Access-Control-Allow-Origin': '*',
    });
    fs.createReadStream(filePath).pipe(res);
  });

  server.listen(port, '127.0.0.1', () => {
    console.log(
      `Preview server listening on http://127.0.0.1:${port} (proxying /api/v1/* -> ${apiProxy})`,
    );
  });
}
