import { describe, expect, it } from 'vitest';
import { CatalogState, DEFAULT_LAYER_STATE, PAGE_SIZE } from '../state';
import type { CatalogIndex } from '../types';

const sampleIndex: CatalogIndex = {
  schema_version: 1,
  objects: [
    {
      key: { kind: 'route', id: 'sisters' },
      title: 'Three Sisters',
      summary: 'Twisty loop.',
      tags: [],
      search_text: 'three sisters twisty',
      bounds: [-99.8, 29.6, -99.5, 29.9],
      category: 'Twisties & Canyons',
      page_url: '/routes/sisters/',
      detail_url: '/data/routes/sisters.json',
    },
    {
      key: { kind: 'place', id: 'lookout' },
      title: 'Scenic Lookout',
      summary: 'Great ridge view.',
      tags: [],
      search_text: 'scenic lookout',
      bounds: [-99.7, 29.7, -99.7, 29.7],
      point: [-99.7, 29.7],
      place_category: 'viewpoint',
      page_url: '/places/lookout/',
      detail_url: '/data/places/lookout.json',
    },
  ],
};

describe('CatalogState', () => {
  it('enables routes, places, and alerts layers by default', () => {
    const state = new CatalogState();
    expect(DEFAULT_LAYER_STATE).toEqual({
      routes: true,
      places: true,
      conditions: true,
      fuel: false,
      repair: false,
      deadZones: false,
    });
    expect(state.routesOverlayVisible).toBe(true);
    expect(state.placesOverlayVisible).toBe(true);
    expect(state.conditionsOverlayVisible).toBe(true);
    expect(state.fuelLayerVisible).toBe(false);
    expect(state.repairLayerVisible).toBe(false);
    expect(state.deadZonesLayerVisible).toBe(false);
    expect(state.visiblePlaceKeys(sampleIndex)).toEqual([{ kind: 'place', id: 'lookout' }]);
  });

  it('closes any open drawer when switching catalog kind', () => {
    const state = new CatalogState();
    state.selectWithPriorContext({ kind: 'route', id: 'sisters' });
    expect(state.selectedKey).toEqual({ kind: 'route', id: 'sisters' });
    state.setKind('place');
    expect(state.selectedKey).toBeNull();
    expect(state.priorResultsContext).toBeNull();
    expect(state.placesOverlayVisible).toBe(true);
  });

  it('remembers route filters and sort when switching to Places and back', () => {
    const state = new CatalogState();
    state.setCategories(['Twisties & Canyons']);
    expect(state.setMileage(10, 80)).toBeNull();
    state.setSort('distance_ascending');

    state.setKind('place');
    expect(state.filter.categories).toEqual([]);
    expect(state.filter.minDistanceMi).toBeNull();
    expect(state.sort).toBe('title');

    state.setCategories(['viewpoint']);
    state.setKind('route');
    expect(state.filter.categories).toEqual(['Twisties & Canyons']);
    expect(state.filter.minDistanceMi).toBe(10);
    expect(state.filter.maxDistanceMi).toBe(80);
    expect(state.sort).toBe('distance_ascending');
  });

  it('restores prior results context and pagination on back', () => {
    const state = new CatalogState();
    state.setQuery('hill');
    state.setSort('distance_descending');
    state.page = 2;
    state.selectWithPriorContext({ kind: 'route', id: 'sisters' });

    state.restoreBackToResults();
    expect(state.selectedKey).toBeNull();
    expect(state.filter.query).toBe('hill');
    expect(state.sort).toBe('distance_descending');
    expect(state.page).toBe(2);
  });

  it('handles pagination slices deterministically', () => {
    const state = new CatalogState();
    const items = Array.from({ length: PAGE_SIZE + 5 }, (_, i) => ({
      kind: 'route' as const,
      id: `r-${i}`,
    }));
    expect(state.totalPages(items.length)).toBe(2);
    expect(state.pageSlice(items)).toHaveLength(PAGE_SIZE);
    state.page = 1;
    expect(state.pageSlice(items)).toHaveLength(5);
  });
});
