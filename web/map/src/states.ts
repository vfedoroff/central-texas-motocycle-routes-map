import type { ConditionSource } from './conditions';
import type { Coordinate } from './types';

export interface StateGlossaryEntry {
  term: string;
  definition: string;
}

export interface StateLink {
  label: string;
  url: string;
  group: string;
}

export interface StateCapabilities {
  has_seasonal_closures: boolean;
  has_low_water_crossings: boolean;
}

export interface SubregionConfig {
  id: string;
  name: string;
  default_bounds: [Coordinate, Coordinate];
  overlay_id?: string;
}

export interface PublicOverlay {
  id: string;
  label: string;
  url: string;
  default_visible: boolean;
}

export interface JurisdictionLink {
  label: string;
  url: string;
}

export interface StateJurisdiction {
  id: string;
  level: string;
  name: string;
  states: string[];
  provider_id?: string | null;
  note?: string;
  phone?: string;
  links?: JurisdictionLink[];
}

export interface PublicStateConfig {
  code: string;
  slug: string;
  name: string;
  status: string;
  timezone: string;
  default_bounds: [Coordinate, Coordinate];
  valid_bounds: [Coordinate, Coordinate];
  subregions: SubregionConfig[];
  overlays: PublicOverlay[];
  glossary: StateGlossaryEntry[];
  featured_routes: string[];
  links: StateLink[];
  capabilities: StateCapabilities;
  providers: string[];
  jurisdictions: StateJurisdiction[];
}

export interface StatesManifest {
  schema_version: number;
  active_states: string[];
  states: PublicStateConfig[];
}

let manifestCache: StatesManifest | null = null;
let manifestPromise: Promise<StatesManifest | null> | null = null;

export async function loadStatesManifest(): Promise<StatesManifest | null> {
  if (manifestCache) return manifestCache;
  if (typeof fetch !== 'function') return null;
  if (!manifestPromise) {
    manifestPromise = fetch('/data/states.json')
      .then((res) => {
        if (!res.ok) return null;
        return res.json() as Promise<StatesManifest>;
      })
      .then((data) => {
        if (data && Array.isArray(data.states)) {
          manifestCache = data;
          return data;
        }
        return null;
      })
      .catch(() => null);
  }
  return manifestPromise;
}

export function isMultiState(manifest: StatesManifest | null): boolean {
  return Boolean(manifest && manifest.active_states.length > 1);
}

export function primaryRegionName(manifest: StatesManifest | null): string {
  if (!manifest || manifest.states.length === 0) return 'Central Texas';
  if (manifest.states.length === 1) {
    const st = manifest.states[0];
    return st.code === 'tx' ? 'Central Texas' : st.name;
  }
  return manifest.states.map((s) => s.name).join(' & ');
}

export function defaultLiveSourceUrl(
  manifest: StatesManifest | null,
  stateCode?: string,
): string | null {
  if (!manifest || manifest.states.length === 0) return null;
  const target = stateCode
    ? manifest.states.find((s) => s.code === stateCode.toLowerCase())
    : manifest.states[0];
  if (!target) return null;
  const stateJur = target.jurisdictions.find(
    (j) => j.level === 'state' && j.links && j.links.length > 0,
  );
  return stateJur?.links?.[0]?.url ?? null;
}

export function conditionSourcesFromStates(manifest: StatesManifest | null): {
  stateRegional: ConditionSource[];
  county: ConditionSource[];
  countyHeading: string;
} {
  if (!manifest || manifest.states.length === 0) {
    return { stateRegional: [], county: [], countyHeading: 'County & Local' };
  }
  const stateRegional: ConditionSource[] = [];
  const county: ConditionSource[] = [];
  const seen = new Set<string>();

  for (const st of manifest.states) {
    for (const j of st.jurisdictions) {
      if (seen.has(j.id)) continue;
      seen.add(j.id);
      const links = (j.links ?? []).map((l) => ({ label: l.label, url: l.url }));
      const noteParts: string[] = [];
      if (j.note && j.note.trim()) noteParts.push(j.note.trim());
      if (j.phone && j.phone.trim()) noteParts.push(j.phone.trim());
      const entry: ConditionSource = {
        name: j.name,
        note: noteParts.join(' · '),
        links,
      };
      if (j.level === 'county' || j.level === 'parish' || j.level === 'borough') {
        county.push(entry);
      } else {
        stateRegional.push(entry);
      }
    }
  }

  const countyHeading =
    manifest.active_states.length === 1 && manifest.active_states[0] === 'tx'
      ? 'Hill Country Counties'
      : 'County & Local';
  return { stateRegional, county, countyHeading };
}
