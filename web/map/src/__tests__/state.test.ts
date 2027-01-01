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
      tags: ['paved'],
      search_text: 'three sisters paved',
      bounds: [-99.8, 29.6, -99.5, 29.9],
      page_url: '/routes/sisters/',
      detail_url: '/data/routes/sisters.json',
    },
    {
      key: { kind: 'place', id: 'lookout' },
      title: 'Scenic Lookout',
      summary: 'Great ridge view.',
      tags: ['views'],
      search_text: 'scenic lookout views',
      bounds: [-99.7, 29.7, -99.7, 29.7],
      point: [-99.7, 29.7],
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
      zips: false,
    });
    expect(state.routesOverlayVisible).toBe(true);
    expect(state.placesOverlayVisible).toBe(true);
    expect(state.conditionsOverlayVisible).toBe(true);
    expect(state.fuelLayerVisible).toBe(false);
    expect(state.repairLayerVisible).toBe(false);
    expect(state.deadZonesLayerVisible).toBe(false);
    expect(state.zipsLayerVisible).toBe(false);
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

  it('remembers route tags and sort when switching to Places and back', () => {
    const state = new CatalogState();
    state.setTags(['dirt']);
    state.setSort('distance_ascending');

    state.setKind('place');
    expect(state.filter.tags).toEqual([]);
    expect(state.sort).toBe('title');

    state.setTags(['views']);
    state.setKind('route');
    expect(state.filter.tags).toEqual(['dirt']);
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
