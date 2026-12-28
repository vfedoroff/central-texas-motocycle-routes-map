import { describe, expect, it } from 'vitest';
import { buildMapHref, parseMapUrlState, serializeMapUrlParams } from '../urlState';

describe('urlState', () => {
  it('round-trips viewport, tab, layers delta, filters, and selection', () => {
    const params = serializeMapUrlParams({
      viewport: { lat: 30.2672, lng: -97.7431, zoom: 10.5 },
      tab: 'places',
      layers: {
        routes: true,
        places: true,
        conditions: true,
        fuel: true,
        repair: false,
        deadZones: false,
      },
      query: '1431',
      zip: '78641',
      radiusMi: 25,
      distBucket: '50-100',
      characters: ['twisty', 'technical'],
      surface: 'paved',
      placeCategories: ['viewpoint', 'film'],
      town: 'Leander',
      selection: { kind: 'place', id: 'lookout' },
    });
    const parsed = parseMapUrlState(`?${params.toString()}`);
    expect(parsed.viewport).toEqual({ lat: 30.2672, lng: -97.7431, zoom: 10.5 });
    expect(parsed.tab).toBe('places');
    expect(parsed.layers?.fuel).toBe(true);
    expect(parsed.layers?.repair).toBe(false);
    expect(parsed.query).toBe('1431');
    expect(parsed.zip).toBe('78641');
    expect(parsed.radiusMi).toBe(25);
    expect(parsed.distBucket).toBe('50-100');
    expect(parsed.characters).toEqual(['twisty', 'technical']);
    expect(parsed.surface).toBe('paved');
    expect(parsed.placeCategories).toEqual(['viewpoint', 'film']);
    expect(parsed.town).toBe('Leander');
    expect(parsed.selection).toEqual({ kind: 'place', id: 'lookout' });
  });

  it('omits layers param when default layers are active', () => {
    const href = buildMapHref({
      tab: 'routes',
      layers: {
        routes: true,
        places: true,
        conditions: true,
        fuel: false,
        repair: false,
        deadZones: false,
      },
    });
    expect(href).toBe('/map/');
  });
});
