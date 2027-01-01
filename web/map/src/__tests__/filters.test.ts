import { describe, expect, it } from 'vitest';
import { countPlaceTagOptions, countRouteTagOptions, filterPlaces, filterRoutes } from '../filters';
import { lookupZipInTable } from '../nearMe';
import { searchItems } from '../components/SearchBox';
import type { CatalogSummary } from '../types';

const routes: CatalogSummary[] = [
  {
    key: { kind: 'route', id: 'short-twisty' },
    title: 'Lime Creek Loop',
    summary: 'Twisty Hill Country run.',
    tags: ['paved'],
    search_text: 'lime creek loop fm 1431 fm1431 1431 paved',
    bounds: [-97.95, 30.42, -97.8, 30.52],
    distance_mi: 26.7,
    surface_kind: 'paved',
    page_url: '/routes/short-twisty/',
    detail_url: '/data/routes/short-twisty.json',
  },
  {
    key: { kind: 'route', id: 'long-cruise' },
    title: 'Highland Sweep',
    summary: 'Open ranch road ride.',
    tags: ['paved'],
    search_text: 'highland sweep rm 337 rm337 337 paved',
    bounds: [-99.9, 29.6, -99.5, 29.9],
    distance_mi: 145.0,
    surface_kind: 'paved',
    page_url: '/routes/long-cruise/',
    detail_url: '/data/routes/long-cruise.json',
  },
];

const places: CatalogSummary[] = [
  {
    key: { kind: 'place', id: 'cafe-view' },
    title: 'Ridge Cafe',
    summary: 'Food with a view.',
    tags: ['food', 'views'],
    search_text: 'ridge cafe food views',
    bounds: [-98.5, 30.2, -98.5, 30.2],
    point: [-98.5, 30.2],
  },
  {
    key: { kind: 'place', id: 'memorial' },
    title: 'Old Fort',
    summary: 'Historic site.',
    tags: ['landmarks'],
    search_text: 'old fort landmarks',
    bounds: [-98.6, 30.3, -98.6, 30.3],
    point: [-98.6, 30.3],
  },
];

describe('unified filters, ZIP lookup & search', () => {
  const zips = { '78701': [-97.7426, 30.2706] as [number, number] };

  it('sorts TX ZIP matches by distance and flags out-of-Texas ZIPs', () => {
    const ok = lookupZipInTable('78701', zips);
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      const near = filterRoutes(routes, { origin: ok.coords, radiusMi: 50 });
      expect(near.map((r) => r.key.id)).toEqual(['short-twisty']);
    }

    const out = lookupZipInTable('10001', zips);
    expect(out.ok).toBe(false);
    if (!out.ok) {
      expect(out.code).toBe('outside_texas');
      expect(out.message).toContain('Central Texas');
    }
  });

  it('disables zero-match route tag options without hiding them', () => {
    const counts = countRouteTagOptions(routes, {});
    const dirt = counts.find((o) => o.value === 'dirt');
    expect(dirt).toMatchObject({ value: 'dirt', label: 'Dirt', count: 0, disabled: true });
    const paved = counts.find((o) => o.value === 'paved');
    expect(paved?.count).toBe(2);
    expect(paved?.disabled).toBe(false);
  });

  it('filters places by multi-tag AND and computes counts', () => {
    expect(filterPlaces(places, { tags: ['food', 'views'] }).map((p) => p.key.id)).toEqual([
      'cafe-view',
    ]);
    const counts = countPlaceTagOptions(places, { tags: ['food'] });
    expect(counts.find((o) => o.value === 'views')?.count).toBe(1);
    expect(counts.find((o) => o.value === 'landmarks')?.disabled).toBe(true);
  });

  it('matches road numbers with or without prefix', () => {
    const items = routes.map((r) => ({
      kind: 'route' as const,
      id: r.key.id,
      title: r.title,
      subtitle: `${r.distance_mi} mi`,
      search_text: r.search_text,
      url: `/map/?kind=route&id=${r.key.id}`,
    }));
    for (const q of ['1431', 'FM 1431', 'FM1431']) {
      const res = searchItems(items, q);
      expect(res.total).toBe(1);
      expect(res.grouped[0].items[0].id).toBe('short-twisty');
    }
  });
});
