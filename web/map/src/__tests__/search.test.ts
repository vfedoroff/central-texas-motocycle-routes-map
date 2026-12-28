import { describe, expect, it } from 'vitest';
import {
  boundsIntersect,
  defaultCatalogFilter,
  filterPlacesOverlay,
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
      search_text: 'three twisted sisters rm 337 leakey',
      bounds: [-99.9, 29.6, -99.5, 29.9],
      category: 'Twisties & Canyons',
      distance_mi: 174,
    },
    {
      key: { kind: 'route', id: 'lime-creek' },
      title: 'Lime Creek Loop',
      summary: 'Short lake twisties',
      search_text: 'lime creek lake travis austin',
      bounds: [-98.0, 30.4, -97.8, 30.5],
      category: 'Twisties & Canyons',
      distance_mi: 26.7,
    },
    {
      key: { kind: 'route', id: 'unmeasured' },
      title: 'Alpha Unmeasured',
      summary: 'Missing distance',
      search_text: 'alpha unmeasured',
      bounds: [-98.5, 30.0, -98.1, 30.3],
      category: 'Plains & Ranchlands',
      distance_mi: null,
    },
    {
      key: { kind: 'place', id: 'overlook' },
      title: 'Canyon Overlook',
      summary: 'Scenic stop',
      search_text: 'canyon overlook vista',
      bounds: [-99.7, 29.7, -99.7, 29.7],
      point: [-99.7, 29.7],
      place_category: 'viewpoint',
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

  it('filters by query tokens, category, mileage, and saved keys', () => {
    const filter = { ...defaultCatalogFilter(), query: 'rm 337', categories: ['twisties & canyons'] };
    expect(filterSummariesWithLocation(sampleIndex, filter, null, null)).toEqual([
      { kind: 'route', id: 'sisters' },
    ]);

    const mileage = { ...defaultCatalogFilter(), minDistanceMi: 20, maxDistanceMi: 40 };
    expect(filterSummariesWithLocation(sampleIndex, mileage, null, null)).toEqual([
      { kind: 'route', id: 'lime-creek' },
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
      { kind: 'route' as const, id: 'unmeasured' },
    ];
    expect(sortResultKeys(sampleIndex, keys, 'distance_ascending').map((k) => k.id)).toEqual([
      'lime-creek',
      'sisters',
      'unmeasured',
    ]);
    expect(sortResultKeys(sampleIndex, keys, 'distance_descending').map((k) => k.id)).toEqual([
      'sisters',
      'lime-creek',
      'unmeasured',
    ]);
  });

  it('filters places overlay by category and bounds', () => {
    expect(filterPlacesOverlay(sampleIndex, 'vista', [-100, 29, -99, 30], ['viewpoint'])).toEqual([
      { kind: 'place', id: 'overlook' },
    ]);
    expect(filterPlacesOverlay(sampleIndex, '', null, ['food'])).toEqual([]);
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
