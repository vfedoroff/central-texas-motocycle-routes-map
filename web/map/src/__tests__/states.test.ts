import { describe, expect, it } from 'vitest';
import { filterPlaces, filterRoutes } from '../filters';
import { conditionSourcesFromStates, defaultLiveSourceUrl, isMultiState, type StatesManifest } from '../states';
import type { CatalogSummary } from '../types';

const txManifest: StatesManifest = {
  schema_version: 1,
  active_states: ['tx'],
  states: [
    {
      code: 'tx',
      slug: 'texas',
      name: 'Texas',
      status: 'active',
      timezone: 'America/Chicago',
      default_bounds: [[-100.2, 29.6], [-96.6, 31.0]],
      valid_bounds: [[-107.0, 25.5], [-93.0, 36.6]],
      subregions: [],
      overlays: [{ id: 'hill-country', label: 'Hill Country', url: '/data/overlays/tx/hill-country.geojson', default_visible: true }],
      glossary: [],
      featured_routes: [],
      links: [],
      capabilities: { has_seasonal_closures: false, has_low_water_crossings: true },
      providers: ['txdot-drivetexas'],
      jurisdictions: [
        { id: 'txdot', level: 'state', name: 'DriveTexas — TxDOT', states: ['tx'], links: [{ label: 'Open', url: 'https://drivetexas.org' }] },
        { id: 'kerr', level: 'county', name: 'Kerr County', states: ['tx'], phone: '830-257-2993', links: [{ label: 'Closures', url: 'https://kerrcountytx.gov' }] },
      ],
    },
  ],
};

describe('states manifest helpers and filtering', () => {
  it('hides multi-state UI while only one state is active', () => {
    expect(isMultiState(null)).toBe(false);
    expect(isMultiState(txManifest)).toBe(false);
    expect(isMultiState({ ...txManifest, active_states: ['tx', 'fl'] })).toBe(true);
  });

  it('groups state and county jurisdictions from /data/states.json', () => {
    const groups = conditionSourcesFromStates(txManifest);
    expect(groups.countyHeading).toBe('Hill Country Counties');
    expect(groups.stateRegional).toHaveLength(1);
    expect(groups.county).toHaveLength(1);
    expect(groups.county[0].name).toBe('Kerr County');
    expect(defaultLiveSourceUrl(txManifest, 'tx')).toBe('https://drivetexas.org');
  });

  it('filters routes and places by optional state code', () => {
    const items: CatalogSummary[] = [
      { key: { kind: 'route', id: 'tx-r' }, title: 'TX', summary: '', search_text: 'tx', bounds: [-99, 30, -98, 31], state: 'tx' },
      { key: { kind: 'route', id: 'fl-r' }, title: 'FL', summary: '', search_text: 'fl', bounds: [-82, 29, -81, 30], state: 'fl' },
    ];
    expect(filterRoutes(items, { state: 'tx' }).map((r) => r.key.id)).toEqual(['tx-r']);
    expect(filterPlaces(items, { state: 'fl' }).map((r) => r.key.id)).toEqual(['fl-r']);
  });
});
