import { describe, expect, it } from 'vitest';
import {
  boundsIntersect,
  defaultCatalogFilter,
  filterPlacesOverlay,
  filterSummariesForOverview,
  filterSummariesWithLocation,
  placeGoogleMapsUrl,
  sortResultKeys,
  validateMileage,
} from '../search';
import type { CatalogIndex } from '../types';

const sampleIndex: CatalogIndex = {
  schema_version: 1,
  objects: [
    {
      key: { kind: 'route', id: 'sisters' },
      title: 'Three Twisted Sisters',
      summary: 'Classic canyon loop',
      tags: ['paved'],
      search_text: 'three twisted sisters rm 337 leakey paved',
      bounds: [-99.9, 29.6, -99.5, 29.9],
      distance_mi: 174,
    },
    {
      key: { kind: 'route', id: 'lime-creek' },
      title: 'Lime Creek Loop',
      summary: 'Short lake twisties',
      tags: ['paved'],
      search_text: 'lime creek lake travis austin paved',
      bounds: [-98.0, 30.4, -97.8, 30.5],
      distance_mi: 26.7,
    },
    {
      key: { kind: 'route', id: 'dirt-run' },
      title: 'Alpha Dirt Run',
      summary: 'Missing distance',
      tags: ['dirt'],
      search_text: 'alpha dirt run',
      bounds: [-98.5, 30.0, -98.1, 30.3],
      distance_mi: null,
    },
    {
      key: { kind: 'place', id: 'overlook' },
      title: 'Canyon Overlook',
      summary: 'Scenic stop',
      tags: ['views'],
      search_text: 'canyon overlook vista views',
      bounds: [-99.7, 29.7, -99.7, 29.7],
      point: [-99.7, 29.7],
    },
  ],
};

describe('search', () => {
  it('validates mileage bounds', () => {
    expect(validateMileage(null, null)).toBeNull();
    expect(validateMileage(10, 50)).toBeNull();
    expect(validateMileage(-1, null)?.code).toBe('negative');
    expect(validateMileage(Number.NaN, null)?.code).toBe('non_finite');
    expect(validateMileage(60, 20)?.code).toBe('inverted');
  });

  it('checks bounds intersection including edge touch', () => {
    expect(boundsIntersect([0, 0, 1, 1], [1, 1, 2, 2])).toBe(true);
    expect(boundsIntersect([0, 0, 1, 1], [2, 2, 3, 3])).toBe(false);
  });

  it('filters by query tokens, tag, and saved keys', () => {
    const filter = { ...defaultCatalogFilter(), query: 'rm 337', tags: ['paved'] };
    expect(filterSummariesWithLocation(sampleIndex, filter, null, null)).toEqual([
      { kind: 'route', id: 'sisters' },
    ]);

    const dirt = { ...defaultCatalogFilter(), tags: ['dirt'] };
    expect(filterSummariesWithLocation(sampleIndex, dirt, null, null)).toEqual([
      { kind: 'route', id: 'dirt-run' },
    ]);

    const saved = { ...defaultCatalogFilter(), savedOnly: true };
    expect(filterSummariesWithLocation(sampleIndex, saved, new Set(['route:sisters']), null)).toEqual([
      { kind: 'route', id: 'sisters' },
    ]);
  });

  it('sorts distances with missing values last in both directions', () => {
    const keys = [
      { kind: 'route' as const, id: 'sisters' },
      { kind: 'route' as const, id: 'lime-creek' },
      { kind: 'route' as const, id: 'dirt-run' },
    ];
    expect(sortResultKeys(sampleIndex, keys, 'distance_ascending').map((k) => k.id)).toEqual([
      'lime-creek',
      'sisters',
      'dirt-run',
    ]);
    expect(sortResultKeys(sampleIndex, keys, 'distance_descending').map((k) => k.id)).toEqual([
      'sisters',
      'lime-creek',
      'dirt-run',
    ]);
  });

  it('filters places overlay by tag and bounds', () => {
    expect(filterPlacesOverlay(sampleIndex, 'vista', [-100, 29, -99, 30], ['views'])).toEqual([
      { kind: 'place', id: 'overlook' },
    ]);
    expect(filterPlacesOverlay(sampleIndex, '', null, ['food'])).toEqual([]);
  });

  it('filters overview routes by userLocation/radius and savedOnly', () => {
    const overviewIndex: CatalogIndex = {
      schema_version: 1,
      objects: [
        { ...sampleIndex.objects[0], overview_url: '/data/overview/routes/sisters.geojson' },
        { ...sampleIndex.objects[1], overview_url: '/data/overview/routes/lime-creek.geojson' },
      ],
    };
    const austin: [number, number] = [-97.7426, 30.2706];
    const vp: [number, number, number, number] = [-101, 29, -97, 31];
    const nearFilter = { ...defaultCatalogFilter(), radiusMi: 50 as const };
    expect(
      filterSummariesForOverview(overviewIndex, nearFilter, vp, austin, null).map((r) => r.key.id),
    ).toEqual(['lime-creek']);

    const savedFilter = { ...defaultCatalogFilter(), savedOnly: true };
    expect(
      filterSummariesForOverview(
        overviewIndex,
        savedFilter,
        vp,
        null,
        new Set(['route:sisters']),
      ).map((r) => r.key.id),
    ).toEqual(['sisters']);
  });

  it('builds Google Maps URLs using exact coordinates for vague or rural addresses', () => {
    expect(
      placeGoogleMapsUrl('Regency Bridge ("Swinging Bridge")', 'CR 433 & CR 137, Mullin, TX 76864', [
        -98.845833, 31.410278,
      ]),
    ).toBe('https://www.google.com/maps/search/?api=1&query=31.410278,-98.845833');

    expect(
      placeGoogleMapsUrl('Onion Creek Indian Fight', 'Near Brady, TX', [-99.21, 31.14]),
    ).toBe('https://www.google.com/maps/search/?api=1&query=31.140000,-99.210000');

    expect(
      placeGoogleMapsUrl('Sam Houston (*Statue*)', '7600 TX-75, Huntsville, TX 77340', [
        -95.512, 30.661,
      ]),
    ).toBe(
      `https://www.google.com/maps/search/?api=1&query=${encodeURIComponent('Sam Houston (Statue), 7600 TX-75, Huntsville, TX 77340')}`,
    );

    expect(placeGoogleMapsUrl('Test Lakeside Stop')).toBe(
      'https://www.google.com/maps/search/?api=1&query=Test%20Lakeside%20Stop%2C%20Texas',
    );
  });
});
