import { useMemo, useState } from 'preact/hooks';
import { QuickCheckinButton, QuickLikeButton } from '../engagement/components';

export interface FuelDirectoryItem {
  id?: string | null;
  name: string;
  brand?: string | null;
  address?: string | null;
  description?: string | null;
  note?: string | null;
  routes_summary?: string | null;
  maps_url: string;
  place_url?: string | null;
  osm_url?: string | null;
  source: string;
  updated_on: string;
  coordinates: [number, number];
}

interface FuelGeoJson {
  features?: Array<{
    geometry: { coordinates: [number, number] };
    properties: Omit<FuelDirectoryItem, 'coordinates'>;
  }>;
}

export function parseFuelGeoJson(data: FuelGeoJson): FuelDirectoryItem[] {
  const items: FuelDirectoryItem[] = (data.features ?? []).map((f) => ({
    id: f.properties.id ?? null,
    name: f.properties.name,
    brand: f.properties.brand,
    address: f.properties.address,
    description: f.properties.description,
    note: f.properties.note,
    routes_summary: f.properties.routes_summary,
    maps_url: f.properties.maps_url,
    place_url: f.properties.place_url,
    osm_url: f.properties.osm_url,
    source: f.properties.source ?? '',
    updated_on: f.properties.updated_on ?? '',
    coordinates: f.geometry.coordinates,
  }));
  items.sort((a, b) => {
    const aFav = Boolean(a.place_url) || a.source === 'curated';
    const bFav = Boolean(b.place_url) || b.source === 'curated';
    if (aFav !== bFav) return aFav ? -1 : 1;
    const na = a.name.toLowerCase();
    const nb = b.name.toLowerCase();
    return na < nb ? -1 : na > nb ? 1 : 0;
  });
  return items;
}

interface FuelPanelProps {
  idPrefix: 'desktop' | 'mobile';
  stops: FuelDirectoryItem[];
  loading: boolean;
  error: string | null;
  onFocusFuel: (lat: number, lon: number) => void;
}

export function FuelPanel({ idPrefix, stops, loading, error, onFocusFuel }: FuelPanelProps) {
  const [search, setSearch] = useState('');

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return stops;
    return stops.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        (s.brand ?? '').toLowerCase().includes(q) ||
        (s.address ?? '').toLowerCase().includes(q) ||
        (s.routes_summary ?? '').toLowerCase().includes(q) ||
        (s.description ?? '').toLowerCase().includes(q),
    );
  }, [stops, search]);

  return (
    <section class="fuel-panel" aria-label="Fuel stops">
      <div class="fuel-panel-toolbar">
        <input
          id={`${idPrefix}-fuel-search`}
          type="search"
          class="search-input"
          placeholder="Filter fuel stops by brand, town, or route..."
          aria-label="Filter fuel stops"
          value={search}
          onInput={(ev) => setSearch((ev.currentTarget as HTMLInputElement).value)}
        />
        <div class="fuel-panel-meta">
          <span>
            {filtered.length === stops.length
              ? `${stops.length} rider-filtered fuel stops`
              : `Showing ${filtered.length} of ${stops.length} fuel stops`}
          </span>
          <a href="/sources/" class="fuel-panel-sources-link">
            Data sources
          </a>
        </div>
      </div>

      {loading ? (
        <div class="results-loading">Loading fuel stops…</div>
      ) : error ? (
        <div class="results-error">{error}</div>
      ) : filtered.length === 0 ? (
        <div class="results-empty">
          <p>No fuel stops match your filter.</p>
        </div>
      ) : (
        <ul class="fuel-panel-list">
          {filtered.map((s) => {
            const [lon, lat] = s.coordinates;
            const isCurated = Boolean(s.place_url) || s.source === 'curated';
            const badgeLabel =
              s.source === 'curated' && !s.place_url ? '★ Favorite' : 'Featured stop';
            return (
              <li key={`${s.name}-${lon}-${lat}`} class="fuel-panel-card">
                <div class="fuel-panel-card-header">
                  <div class="fuel-panel-card-heading">
                    <h3 class="fuel-panel-card-title">⛽ {s.name}</h3>
                    {isCurated && <span class="badge-curated-fuel">{badgeLabel}</span>}
                  </div>
                  {s.id && (
                    <div class="card-header-actions">
                      <QuickLikeButton kind="place" id={s.id} title={s.name} />
                      <QuickCheckinButton kind="place" id={s.id} title={s.name} />
                    </div>
                  )}
                </div>
                {s.address && <p class="fuel-panel-card-sub">{s.address}</p>}
                {s.description && <p class="fuel-panel-card-sub">{s.description}</p>}
                {s.note && <p class="fuel-panel-card-note">{s.note}</p>}
                {s.routes_summary && (
                  <p class="fuel-panel-card-routes">Along: {s.routes_summary}</p>
                )}
                <div class="fuel-panel-card-actions">
                  <button
                    type="button"
                    class="btn-fuel-locate"
                    onClick={() => onFocusFuel(lat, lon)}
                  >
                    Show on map
                  </button>
                  <a href={s.maps_url} target="_blank" rel="noopener noreferrer">
                    Google Maps ↗
                  </a>
                  {s.osm_url && (
                    <a href={s.osm_url} target="_blank" rel="noopener noreferrer">
                      OSM ↗
                    </a>
                  )}
                  {s.place_url && <a href={s.place_url}>Place details →</a>}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
