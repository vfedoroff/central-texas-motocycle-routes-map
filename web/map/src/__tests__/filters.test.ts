import { describe, expect, it } from 'vitest';
import { countRouteOptions, filterRoutes } from '../filters';
import { lookupZipInTable } from '../nearMe';
import { searchItems } from '../components/SearchBox';
import type { CatalogSummary } from '../types';

const routes: CatalogSummary[] = [
  {
    key: { kind: 'route', id: 'short-twisty' },
    title: 'Lime Creek Loop',
    summary: 'Twisty Hill Country run.',
    search_text: 'lime creek loop fm 1431 fm1431 1431',
    bounds: [-97.95, 30.42, -97.8, 30.52],
    category: 'Twisties & Canyons',
    distance_mi: 26.7,
    surface_kind: 'paved',
    curviness: {
      total_turns: 100,
      turns_per_mile: 3.7,
      sweepers: 30,
      medium_turns: 50,
      tight_turns: 15,
      hairpins: 5,
      twisty_pct: 60,
      longest_straight_mi: 1.5,
      peak_5mi_turns_per_mile: 5.0,
      score: 70,
      level: 'twisty',
    },
    page_url: '/routes/short-twisty/',
    detail_url: '/data/routes/short-twisty.json',
  },
  {
    key: { kind: 'route', id: 'long-cruise' },
    title: 'Highland Sweep',
    summary: 'Open ranch road ride.',
    search_text: 'highland sweep rm 337 rm337 337',
    bounds: [-99.9, 29.6, -99.5, 29.9],
    category: 'Plains & Ranchlands',
    distance_mi: 145.0,
    surface_kind: 'paved',
    curviness: {
      total_turns: 60,
      turns_per_mile: 0.4,
      sweepers: 50,
      medium_turns: 10,
      tight_turns: 0,
      hairpins: 0,
      twisty_pct: 10,
      longest_straight_mi: 12,
      peak_5mi_turns_per_mile: 1.0,
      score: 20,
      level: 'cruising',
    },
    page_url: '/routes/long-cruise/',
    detail_url: '/data/routes/long-cruise.json',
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

  it('disables zero-match filter options without hiding them', () => {
    const counts = countRouteOptions(routes, {});
    const dirt = counts.surfaceOptions.find((o) => o.value === 'dirt');
    expect(dirt).toEqual({ value: 'dirt', label: 'Dirt', count: 0, disabled: true });
    const lt50 = counts.distOptions.find((o) => o.value === 'lt50');
    expect(lt50?.count).toBe(1);
    expect(lt50?.disabled).toBe(false);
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
