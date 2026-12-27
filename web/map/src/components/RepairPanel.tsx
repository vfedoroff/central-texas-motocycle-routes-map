import { useMemo, useState } from 'preact/hooks';

export interface RepairDirectoryItem {
  name: string;
  town: string;
  address: string;
  phone: string;
  hours: string;
  shop_type: string;
  tire_service: string;
  website: string;
  note: string;
  maps_url: string;
  coordinates: [number, number];
}

interface RepairGeoJson {
  features?: Array<{
    geometry: { coordinates: [number, number] };
    properties: {
      name: string;
      town?: string;
      address?: string;
      phone?: string;
      hours?: string;
      type?: string;
      tire_service?: string;
      website?: string;
      note?: string;
      maps_url?: string;
    };
  }>;
}

function tireRank(tireService: string): number {
  if (tireService === 'confirmed') return 0;
  if (tireService.startsWith('confirmed')) return 1;
  return 2;
}

export function parseRepairGeoJson(data: RepairGeoJson): RepairDirectoryItem[] {
  const items: RepairDirectoryItem[] = (data.features ?? []).map((f) => ({
    name: f.properties.name,
    town: f.properties.town ?? '',
    address: f.properties.address ?? '',
    phone: f.properties.phone ?? '',
    hours: f.properties.hours ?? '',
    shop_type: f.properties.type ?? '',
    tire_service: f.properties.tire_service ?? '',
    website: f.properties.website ?? '',
    note: f.properties.note ?? '',
    maps_url: f.properties.maps_url ?? '',
    coordinates: f.geometry.coordinates,
  }));
  items.sort((a, b) => {
    const r = tireRank(a.tire_service) - tireRank(b.tire_service);
    if (r !== 0) return r;
    const ta = a.town.toLowerCase();
    const tb = b.town.toLowerCase();
    if (ta !== tb) return ta < tb ? -1 : 1;
    const na = a.name.toLowerCase();
    const nb = b.name.toLowerCase();
    return na < nb ? -1 : na > nb ? 1 : 0;
  });
  return items;
}

interface RepairPanelProps {
  idPrefix: 'desktop' | 'mobile';
  shops: RepairDirectoryItem[];
  loading: boolean;
  error: string | null;
  onFocusRepair: (lat: number, lon: number) => void;
}

export function RepairPanel({ idPrefix, shops, loading, error, onFocusRepair }: RepairPanelProps) {
  const [search, setSearch] = useState('');
  const [tiresOnly, setTiresOnly] = useState(false);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return shops.filter((s) => {
      if (tiresOnly && !s.tire_service.startsWith('confirmed')) return false;
      if (!q) return true;
      return (
        s.name.toLowerCase().includes(q) ||
        s.town.toLowerCase().includes(q) ||
        s.address.toLowerCase().includes(q) ||
        s.shop_type.toLowerCase().includes(q) ||
        s.note.toLowerCase().includes(q)
      );
    });
  }, [shops, search, tiresOnly]);

  return (
    <section class="fuel-panel repair-panel" aria-label="Motorcycle repair shops">
      <div class="fuel-panel-toolbar">
        <input
          id={`${idPrefix}-repair-search`}
          type="search"
          class="search-input"
          placeholder="Filter repair shops by town, name, or type..."
          aria-label="Filter repair shops"
          value={search}
          onInput={(ev) => setSearch((ev.currentTarget as HTMLInputElement).value)}
        />
        <div class="fuel-panel-meta">
          <span>
            {filtered.length === shops.length
              ? `${shops.length} validated repair shops`
              : `Showing ${filtered.length} of ${shops.length} shops`}
          </span>
          <button
            type="button"
            class={tiresOnly ? 'repair-filter-chip is-active' : 'repair-filter-chip'}
            aria-pressed={tiresOnly ? 'true' : 'false'}
            onClick={() => setTiresOnly((v) => !v)}
          >
            Tires confirmed
          </button>
        </div>
      </div>

      {loading ? (
        <div class="results-loading">Loading repair shops…</div>
      ) : error ? (
        <div class="results-error">{error}</div>
      ) : filtered.length === 0 ? (
        <div class="results-empty">
          <p>No repair shops match your filter.</p>
        </div>
      ) : (
        <ul class="fuel-panel-list">
          {filtered.map((s) => {
            const [lon, lat] = s.coordinates;
            const title = s.town ? `🔧 ${s.name} — ${s.town}` : `🔧 ${s.name}`;
            const tireBadge =
              s.tire_service === 'confirmed'
                ? { cls: 'badge-tire-confirmed', label: 'Tires confirmed' }
                : s.tire_service.startsWith('confirmed')
                  ? { cls: 'badge-tire-loose', label: 'Loose wheels' }
                  : null;
            const telHref = s.phone
              ? `tel:${s.phone.replace(/[^0-9+]/g, '')}`
              : null;

            return (
              <li key={`${s.name}-${lon}-${lat}`} class="fuel-panel-card">
                <div class="fuel-panel-card-header">
                  <h3 class="fuel-panel-card-title">{title}</h3>
                  {tireBadge && <span class={tireBadge.cls}>{tireBadge.label}</span>}
                </div>
                {s.shop_type && <p class="fuel-panel-card-routes">{s.shop_type}</p>}
                {s.address && <p class="fuel-panel-card-sub">{s.address}</p>}
                {s.hours && <p class="fuel-panel-card-sub">🕒 {s.hours}</p>}
                {s.note && <p class="fuel-panel-card-note">{s.note}</p>}
                <div class="fuel-panel-card-actions">
                  <button
                    type="button"
                    class="btn-fuel-locate"
                    onClick={() => onFocusRepair(lat, lon)}
                  >
                    Show on map
                  </button>
                  {telHref && <a href={telHref}>📞 {s.phone}</a>}
                  {s.website.trim() && (
                    <a href={s.website} target="_blank" rel="noopener noreferrer">
                      Website ↗
                    </a>
                  )}
                  {s.maps_url.trim() && (
                    <a href={s.maps_url} target="_blank" rel="noopener noreferrer">
                      Google Maps ↗
                    </a>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
