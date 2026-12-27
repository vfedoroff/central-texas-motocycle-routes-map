import { describe, expect, it } from 'vitest';
import { CatalogState, PAGE_SIZE } from '../state';

describe('CatalogState', () => {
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
