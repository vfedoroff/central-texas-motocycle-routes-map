import { spawn } from 'node:child_process';
import net from 'node:net';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');
const previewScript = path.join(__dirname, 'preview.mjs');

function isPortFree(port, host = '127.0.0.1') {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.once('error', () => resolve(false));
    server.once('listening', () => {
      server.close(() => resolve(true));
    });
    server.listen(port, host);
  });
}

async function findFreePort(start, count = 20) {
  for (let p = start; p < start + count; p += 1) {
    if (await isPortFree(p)) return p;
  }
  throw new Error(`No free port found in range ${start}-${start + count - 1}`);
}

async function waitForHealth(url, timeoutMs = 120_000, isAborted = () => false) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (isAborted()) return false;
    try {
      const resp = await fetch(url);
      if (resp.ok) return true;
    } catch {
      // still compiling or starting
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  return false;
}

function terminateChild(child) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  try {
    if (process.platform !== 'win32' && child.pid) {
      process.kill(-child.pid, 'SIGTERM');
    } else {
      child.kill('SIGTERM');
    }
  } catch {
    // already exited
  }
}

async function main() {
  const requestedApiPort = Number(process.env.API_PORT || '8080');
  const requestedWebPort = Number(process.env.PORT || '8000');
  const engagementBackend = process.env.ENGAGEMENT_BACKEND || 'memory';

  const apiPort = await findFreePort(requestedApiPort);
  const webPort = process.env.PORT
    ? requestedWebPort
    : await findFreePort(requestedWebPort);

  if (process.env.PORT && !(await isPortFree(webPort))) {
    console.error(`Port ${webPort} is already in use. Stop the process or pass another PORT.`);
    process.exit(1);
  }

  let shuttingDown = false;
  let apiChild = null;
  let webChild = null;

  const shutdown = (code = 0) => {
    if (shuttingDown) return;
    shuttingDown = true;
    terminateChild(webChild);
    terminateChild(apiChild);
    // Give process groups a brief moment to terminate gracefully
    setTimeout(() => process.exit(code), 150);
  };

  process.on('SIGINT', () => shutdown(0));
  process.on('SIGTERM', () => shutdown(0));

  console.log(`Starting ride-atlas-api (Go) on http://127.0.0.1:${apiPort} (ENGAGEMENT_BACKEND=${engagementBackend})...`);
  apiChild = spawn(process.env.GO || 'go', ['run', './cmd/ride-atlas-api'], {
    cwd: repoRoot,
    detached: process.platform !== 'win32',
    stdio: 'inherit',
    env: {
      ...process.env,
      PORT: String(apiPort),
      CONTENT_ROOT: repoRoot,
      ENGAGEMENT_BACKEND: engagementBackend,
      CORS_ALLOWED_ORIGINS: `http://127.0.0.1:${webPort},http://localhost:${webPort}`,
    },
  });

  apiChild.on('exit', (code) => {
    if (!shuttingDown) {
      console.error(`ride-atlas-api exited unexpectedly (code ${code ?? 'unknown'}).`);
      shutdown(code ?? 1);
    }
  });

  const healthy = await waitForHealth(
    `http://127.0.0.1:${apiPort}/api/v1/health`,
    120_000,
    () => shuttingDown,
  );
  if (!healthy) {
    if (!shuttingDown) {
      console.error('Timed out waiting for ride-atlas-api health check.');
      shutdown(1);
    }
    return;
  }

  webChild = spawn(process.execPath, [previewScript], {
    cwd: repoRoot,
    detached: process.platform !== 'win32',
    stdio: 'inherit',
    env: {
      ...process.env,
      PORT: String(webPort),
      API_PROXY: `http://127.0.0.1:${apiPort}`,
    },
  });

  webChild.on('exit', (code) => {
    if (!shuttingDown) {
      shutdown(code ?? 0);
    }
  });

  console.log('');
  console.log('Ride Atlas dev server ready:');
  console.log(`  Site: http://127.0.0.1:${webPort}/`);
  console.log(`  API:  http://127.0.0.1:${apiPort}/api/v1 (ENGAGEMENT_BACKEND=${engagementBackend})`);
  console.log('Press Ctrl+C to stop both processes.');
  console.log('');
}

main().catch((err) => {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
});
