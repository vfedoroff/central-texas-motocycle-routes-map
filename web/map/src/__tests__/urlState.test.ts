import { describe, expect, it } from 'vitest';
import { buildMapHref, parseMapUrlState, serializeMapUrlParams } from '../urlState';

describe('urlState', () => {
  it('round-trips viewport, tab, layers delta, tags, and selection', () => {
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
        zips: true,
      },
      query: '1431',
      zip: '78641',
      radiusMi: 25,
      tags: ['views', 'food'],
      selection: { kind: 'place', id: 'lookout' },
    });
    const parsed = parseMapUrlState(`?${params.toString()}`);
    expect(parsed.viewport).toEqual({ lat: 30.2672, lng: -97.7431, zoom: 10.5 });
    expect(parsed.tab).toBe('places');
    expect(parsed.layers?.fuel).toBe(true);
    expect(parsed.layers?.repair).toBe(false);
    expect(parsed.layers?.zips).toBe(true);
    expect(parsed.query).toBe('1431');
    expect(parsed.zip).toBe('78641');
    expect(parsed.radiusMi).toBe(25);
    expect(parsed.tags).toEqual(['views', 'food']);
    expect(parsed.selection).toEqual({ kind: 'place', id: 'lookout' });
  });

  it('maps legacy pcat and surface URL params to coarse tags', () => {
    const parsedPlace = parseMapUrlState('?tab=places&pcat=viewpoint,film');
    expect(parsedPlace.tags).toEqual(['views', 'landmarks']);
    const parsedRoute = parseMapUrlState('?surface=dirt');
    expect(parsedRoute.tags).toEqual(['dirt']);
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
        zips: false,
      },
    });
    expect(href).toBe('/map/');
  });
});
