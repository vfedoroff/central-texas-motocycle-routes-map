import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import {
  buildIndexNowPayload,
  chunkUrls,
  diffSitemapUrls,
  parseSitemapUrls,
  validateKey,
  writeKeyFile,
} from './indexnow.mjs';

const TEST_KEY = 'example-indexnow-key-1234';

describe('IndexNow script', () => {
  it('validates IndexNow keys strictly', () => {
    assert.equal(validateKey(TEST_KEY), true);
    assert.equal(validateKey('0123456789abcdef0123456789abcdef'), true);
    assert.equal(validateKey('short'), false);
    assert.equal(validateKey('a'.repeat(129)), false);
    assert.equal(validateKey('../escape123'), false);
    assert.equal(validateKey('bad key with spaces'), false);
    assert.equal(validateKey('bad_underscore_key'), false);
    assert.equal(validateKey(''), false);
  });

  it('parses single-line and multiline sitemap entries and unescapes XML entities', () => {
    const xml = `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>https://ride.v79tx.com/about/</loc></url>
  <url>
    <loc>https://ride.v79tx.com/routes/loop-a/</loc>
    <lastmod>2026-12-20</lastmod>
  </url>
  <url>
    <loc>https://ride.v79tx.com/search/?a=1&amp;b=2</loc>
    <lastmod>2026-12-21</lastmod>
  </url>
</urlset>`;
    const parsed = parseSitemapUrls(xml);
    assert.equal(parsed.size, 3);
    assert.equal(parsed.get('https://ride.v79tx.com/about/'), null);
    assert.equal(parsed.get('https://ride.v79tx.com/routes/loop-a/'), '2026-12-20');
    assert.equal(parsed.get('https://ride.v79tx.com/search/?a=1&b=2'), '2026-12-21');
  });

  it('diffs added, updated, removed, and unchanged URLs', () => {
    const nextMap = new Map([
      ['https://ride.v79tx.com/same/', '2026-12-01'],
      ['https://ride.v79tx.com/updated/', '2026-12-29'],
      ['https://ride.v79tx.com/added/', '2026-12-30'],
    ]);

    assert.deepEqual(diffSitemapUrls(null, nextMap), Array.from(nextMap.keys()));
    assert.deepEqual(diffSitemapUrls(new Map(), nextMap), Array.from(nextMap.keys()));

    const prevMap = new Map([
      ['https://ride.v79tx.com/same/', '2026-12-01'],
      ['https://ride.v79tx.com/updated/', '2026-12-20'],
      ['https://ride.v79tx.com/removed/', '2026-12-10'],
    ]);

    assert.deepEqual(diffSitemapUrls(prevMap, nextMap), [
      'https://ride.v79tx.com/updated/',
      'https://ride.v79tx.com/added/',
      'https://ride.v79tx.com/removed/',
    ]);

    assert.deepEqual(diffSitemapUrls(nextMap, nextMap), []);
  });

  it('builds payload scoped to production host and chunks batches', () => {
    const payload = buildIndexNowPayload({
      productionUrl: 'https://ride.v79tx.com/',
      key: TEST_KEY,
      urlList: [
        'https://ride.v79tx.com/',
        'https://ride.v79tx.com/',
        'https://other.example.com/ignored/',
        'not-a-url',
        'https://ride.v79tx.com/routes/',
      ],
    });

    assert.equal(payload.host, 'ride.v79tx.com');
    assert.equal(payload.key, TEST_KEY);
    assert.equal(payload.keyLocation, `https://ride.v79tx.com/${TEST_KEY}.txt`);
    assert.deepEqual(payload.urlList, [
      'https://ride.v79tx.com/',
      'https://ride.v79tx.com/routes/',
    ]);

    const batches = chunkUrls(['a', 'b', 'c', 'd', 'e'], 2);
    assert.deepEqual(batches, [['a', 'b'], ['c', 'd'], ['e']]);
  });

  it('writes key file without trailing newline and runs CLI --dry-run without leaking key', () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'indexnow-test-'));
    try {
      const keyPath = writeKeyFile(dir, TEST_KEY);
      assert.equal(fs.readFileSync(keyPath, 'utf8'), TEST_KEY);

      const configPath = path.join(dir, 'site.json');
      const sitemapPath = path.join(dir, 'sitemap.xml');
      const prevPath = path.join(dir, 'prev-sitemap.xml');

      fs.writeFileSync(configPath, JSON.stringify({ production_url: 'https://ride.v79tx.com' }));
      fs.writeFileSync(
        prevPath,
        `<urlset>
  <url><loc>https://ride.v79tx.com/</loc><lastmod>2026-12-01</lastmod></url>
  <url><loc>https://ride.v79tx.com/old/</loc></url>
</urlset>`,
      );
      fs.writeFileSync(
        sitemapPath,
        `<urlset>
  <url><loc>https://ride.v79tx.com/</loc><lastmod>2026-12-29</lastmod></url>
  <url><loc>https://ride.v79tx.com/new/</loc><lastmod>2026-12-29</lastmod></url>
</urlset>`,
      );

      const output = execFileSync(
        process.execPath,
        [
          'scripts/indexnow.mjs',
          '--config',
          configPath,
          '--sitemap',
          sitemapPath,
          '--prev-sitemap',
          prevPath,
          '--dry-run',
        ],
        {
          env: { ...process.env, INDEXNOW_KEY: TEST_KEY },
          encoding: 'utf8',
        },
      );

      assert.match(output, /host=ride\.v79tx\.com/);
      assert.match(output, /urls=3/);
      assert.match(output, /key=<redacted>/);
      assert.equal(output.includes(TEST_KEY), false);

      const skipOutput = execFileSync(process.execPath, ['scripts/indexnow.mjs', '--dry-run'], {
        env: { ...process.env, INDEXNOW_KEY: '' },
        encoding: 'utf8',
      });
      assert.match(skipOutput, /skipping/);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
