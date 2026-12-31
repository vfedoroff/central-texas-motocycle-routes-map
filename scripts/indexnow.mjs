import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const DEFAULT_CONFIG_PATH = 'config/site.json';
const DEFAULT_SITEMAP_PATH = 'dist/sitemap.xml';
const DEFAULT_ENDPOINT = 'https://api.indexnow.org/indexnow';
const MAX_URLS_PER_BATCH = 10000;
const KEY_PATTERN = /^[A-Za-z0-9-]{8,128}$/;

export function validateKey(key) {
  return typeof key === 'string' && KEY_PATTERN.test(key);
}

function unescapeXml(value) {
  return value
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'");
}

export function parseSitemapUrls(xml) {
  const map = new Map();
  if (typeof xml !== 'string' || !xml.trim()) {
    return map;
  }
  const urlBlockRe = /<url\b[^>]*>([\s\S]*?)<\/url>/gi;
  let match;
  while ((match = urlBlockRe.exec(xml)) !== null) {
    const block = match[1];
    const locMatch = /<loc\b[^>]*>([\s\S]*?)<\/loc>/i.exec(block);
    if (!locMatch) continue;
    const loc = unescapeXml(locMatch[1].trim());
    if (!loc) continue;
    const lastmodMatch = /<lastmod\b[^>]*>([\s\S]*?)<\/lastmod>/i.exec(block);
    const lastmod = lastmodMatch ? unescapeXml(lastmodMatch[1].trim()) || null : null;
    map.set(loc, lastmod);
  }
  return map;
}

export function diffSitemapUrls(prevMap, nextMap) {
  if (!prevMap || prevMap.size === 0) {
    return Array.from(nextMap.keys());
  }
  const seen = new Set();
  const changed = [];
  const pushUnique = (loc) => {
    if (!seen.has(loc)) {
      seen.add(loc);
      changed.push(loc);
    }
  };

  for (const [loc, nextLastmod] of nextMap.entries()) {
    if (!prevMap.has(loc) || prevMap.get(loc) !== nextLastmod) {
      pushUnique(loc);
    }
  }
  for (const loc of prevMap.keys()) {
    if (!nextMap.has(loc)) {
      pushUnique(loc);
    }
  }
  return changed;
}

export function buildIndexNowPayload({ productionUrl, key, urlList }) {
  if (!validateKey(key)) {
    throw new Error('Invalid INDEXNOW_KEY format (expected 8-128 chars of [A-Za-z0-9-])');
  }
  const base = new URL(productionUrl);
  const host = base.host;
  const origin = base.origin;
  const filtered = [];
  const seen = new Set();
  for (const raw of urlList) {
    if (seen.has(raw)) continue;
    try {
      const parsed = new URL(raw);
      if (parsed.host === host) {
        seen.add(raw);
        filtered.push(raw);
      }
    } catch {
      // Skip malformed URLs
    }
  }
  return {
    host,
    key,
    keyLocation: `${origin}/${key}.txt`,
    urlList: filtered,
  };
}

export function chunkUrls(urlList, maxPerBatch = MAX_URLS_PER_BATCH) {
  if (maxPerBatch < 1) {
    throw new Error('maxPerBatch must be at least 1');
  }
  const chunks = [];
  for (let i = 0; i < urlList.length; i += maxPerBatch) {
    chunks.push(urlList.slice(i, i + maxPerBatch));
  }
  return chunks;
}

export function writeKeyFile(outDir, key) {
  if (!validateKey(key)) {
    throw new Error('Invalid INDEXNOW_KEY format (expected 8-128 chars of [A-Za-z0-9-])');
  }
  fs.mkdirSync(outDir, { recursive: true });
  const target = path.join(outDir, `${key}.txt`);
  fs.writeFileSync(target, key, 'utf8');
  return target;
}

function parseArgs(argv) {
  const opts = {
    configPath: DEFAULT_CONFIG_PATH,
    sitemapPath: DEFAULT_SITEMAP_PATH,
    prevSitemapPath: null,
    writeKeyDir: null,
    all: false,
    dryRun: false,
    endpoint: DEFAULT_ENDPOINT,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const nextValue = () => {
      if (i + 1 >= argv.length) {
        throw new Error(`Missing value for ${arg}`);
      }
      i += 1;
      return argv[i];
    };
    if (arg === '--config') {
      opts.configPath = nextValue();
    } else if (arg === '--sitemap') {
      opts.sitemapPath = nextValue();
    } else if (arg === '--prev-sitemap') {
      opts.prevSitemapPath = nextValue();
    } else if (arg === '--write-key') {
      opts.writeKeyDir = nextValue();
    } else if (arg === '--endpoint') {
      opts.endpoint = nextValue();
    } else if (arg === '--all') {
      opts.all = true;
    } else if (arg === '--dry-run') {
      opts.dryRun = true;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

function redactKey(text, key) {
  if (!key || typeof text !== 'string') return text;
  return text.split(key).join('<redacted>');
}

export async function main(argv = process.argv.slice(2)) {
  const opts = parseArgs(argv);
  const key = (process.env.INDEXNOW_KEY || '').trim();

  if (!key) {
    console.log('IndexNow: INDEXNOW_KEY is not set; skipping.');
    return 0;
  }
  if (!validateKey(key)) {
    console.error('IndexNow: INDEXNOW_KEY is invalid (expected 8-128 chars of [A-Za-z0-9-]).');
    return 1;
  }

  if (opts.writeKeyDir) {
    writeKeyFile(opts.writeKeyDir, key);
    console.log(`IndexNow: wrote key verification file to ${path.join(opts.writeKeyDir, '<redacted>.txt')}`);
    return 0;
  }

  const configRaw = fs.readFileSync(opts.configPath, 'utf8');
  const config = JSON.parse(configRaw);
  const productionUrl = config.production_url;
  if (!productionUrl) {
    console.error(`IndexNow: missing production_url in ${opts.configPath}`);
    return 1;
  }

  const sitemapXml = fs.readFileSync(opts.sitemapPath, 'utf8');
  const nextMap = parseSitemapUrls(sitemapXml);

  let prevMap = null;
  if (!opts.all && opts.prevSitemapPath && fs.existsSync(opts.prevSitemapPath)) {
    const prevXml = fs.readFileSync(opts.prevSitemapPath, 'utf8');
    if (prevXml.trim()) {
      prevMap = parseSitemapUrls(prevXml);
    }
  }

  const candidateUrls = opts.all
    ? Array.from(nextMap.keys())
    : diffSitemapUrls(prevMap, nextMap);

  const payload = buildIndexNowPayload({
    productionUrl,
    key,
    urlList: candidateUrls,
  });

  if (payload.urlList.length === 0) {
    console.log('IndexNow: no sitemap URL or lastmod changes detected; skipping.');
    return 0;
  }

  if (opts.dryRun) {
    console.log(
      `IndexNow (dry-run): host=${payload.host} endpoint=${opts.endpoint} key=<redacted> keyLocation=<redacted> urls=${payload.urlList.length}`,
    );
    for (const url of payload.urlList.slice(0, 10)) {
      console.log(`  - ${url}`);
    }
    if (payload.urlList.length > 10) {
      console.log(`  ... and ${payload.urlList.length - 10} more`);
    }
    return 0;
  }

  const batches = chunkUrls(payload.urlList, MAX_URLS_PER_BATCH);
  for (let idx = 0; idx < batches.length; idx += 1) {
    const batch = batches[idx];
    const body = JSON.stringify({
      host: payload.host,
      key: payload.key,
      keyLocation: payload.keyLocation,
      urlList: batch,
    });
    let res;
    try {
      res = await fetch(opts.endpoint, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json; charset=utf-8',
        },
        body,
      });
    } catch (err) {
      const msg = redactKey(err instanceof Error ? err.message : String(err), key);
      console.error(`IndexNow: network error on batch ${idx + 1}/${batches.length}: ${msg}`);
      return 1;
    }

    if (res.status === 200 || res.status === 202) {
      console.log(
        `IndexNow: submitted ${batch.length} URL(s) (batch ${idx + 1}/${batches.length}) -> HTTP ${res.status}`,
      );
    } else {
      const rawText = await res.text().catch(() => '');
      const snippet = redactKey(rawText.slice(0, 300), key);
      console.error(
        `IndexNow: failed batch ${idx + 1}/${batches.length} -> HTTP ${res.status}${snippet ? `: ${snippet}` : ''}`,
      );
      return 1;
    }
  }

  return 0;
}

const isDirectRun =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;

if (isDirectRun) {
  main()
    .then((code) => {
      process.exitCode = code;
    })
    .catch((err) => {
      const key = (process.env.INDEXNOW_KEY || '').trim();
      const msg = redactKey(err instanceof Error ? err.message : String(err), key);
      console.error(`IndexNow: ${msg}`);
      process.exitCode = 1;
    });
}
