import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { trackObjectOpen, trackSearchEmpty } from '../adapters';
import { normalizeRoadQuery, stripMarkdownInline } from '../text';

export type SearchResultGroup = 'route' | 'place' | 'alert' | 'post';

export interface SearchIndexItem {
  kind: SearchResultGroup;
  id: string;
  title: string;
  subtitle: string;
  search_text: string;
  url: string;
  page_url?: string;
}

export interface SearchIndexPayload {
  schema_version: number;
  items: SearchIndexItem[];
}

const GROUP_LABELS: Record<SearchResultGroup, string> = {
  route: 'Rides',
  place: 'Stops',
  alert: 'Road Alerts',
  post: 'Blog',
};

const GROUP_ORDER: SearchResultGroup[] = ['route', 'place', 'alert', 'post'];

let indexCache: SearchIndexPayload | null = null;
let indexPromise: Promise<SearchIndexPayload> | null = null;

export function loadSearchIndex(): Promise<SearchIndexPayload> {
  if (indexCache) return Promise.resolve(indexCache);
  if (!indexPromise) {
    indexPromise = fetch('/search-index.json')
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json() as Promise<SearchIndexPayload>;
      })
      .then((data) => {
        indexCache = data;
        return data;
      })
      .catch((err) => {
        indexPromise = null;
        throw err;
      });
  }
  return indexPromise;
}

export function searchItems(
  items: SearchIndexItem[],
  rawQuery: string,
  perGroupLimit = 5,
): { grouped: { kind: SearchResultGroup; label: string; items: SearchIndexItem[] }[]; total: number } {
  const q = rawQuery.trim();
  if (!q) return { grouped: [], total: 0 };
  const norm = normalizeRoadQuery(q);
  const tokens = Array.from(
    new Set([
      ...q.toLowerCase().split(/\s+/).filter(Boolean),
      ...norm.split(/\s+/).filter(Boolean),
    ]),
  );
  // Require every raw token to match against search_text + normalized form
  const rawTokens = q.toLowerCase().split(/\s+/).filter(Boolean);
  const matched = items.filter((item) => {
    const hay = `${item.title} ${item.subtitle} ${item.search_text}`.toLowerCase();
    const hayCompact = normalizeRoadQuery(hay);
    return rawTokens.every((t) => {
      const tc = normalizeRoadQuery(t);
      return hay.includes(t) || hayCompact.includes(tc);
    });
  });

  // Sort exact title/prefix matches first
  matched.sort((a, b) => {
    const aStarts = a.title.toLowerCase().startsWith(q.toLowerCase()) ? 0 : 1;
    const bStarts = b.title.toLowerCase().startsWith(q.toLowerCase()) ? 0 : 1;
    if (aStarts !== bStarts) return aStarts - bStarts;
    if (tokens.length > 0) {
      const aIn = a.title.toLowerCase().includes(tokens[0]) ? 0 : 1;
      const bIn = b.title.toLowerCase().includes(tokens[0]) ? 0 : 1;
      if (aIn !== bIn) return aIn - bIn;
    }
    return a.title.localeCompare(b.title);
  });

  const grouped: { kind: SearchResultGroup; label: string; items: SearchIndexItem[] }[] = [];
  let total = 0;
  for (const kind of GROUP_ORDER) {
    const groupItems = matched.filter((m) => m.kind === kind).slice(0, perGroupLimit);
    if (groupItems.length > 0) {
      grouped.push({ kind, label: GROUP_LABELS[kind], items: groupItems });
      total += groupItems.length;
    }
  }
  return { grouped, total };
}

export interface SearchBoxProps {
  id: string;
  placeholder?: string;
  variant?: 'header' | 'hero' | 'sidebar';
  initialQuery?: string;
  extraAlerts?: SearchIndexItem[];
  onZipSubmit?: (zip: string) => void;
  onSelectItem?: (item: SearchIndexItem) => void;
  onQueryChange?: (q: string) => void;
}

export function SearchBox({
  id,
  placeholder = 'Search rides, road numbers (1431), towns, alerts…',
  variant = 'header',
  initialQuery = '',
  extraAlerts = [],
  onZipSubmit,
  onSelectItem,
  onQueryChange,
}: SearchBoxProps) {
  const [query, setQuery] = useState(initialQuery);
  const [open, setOpen] = useState(false);
  const [items, setItems] = useState<SearchIndexItem[]>(indexCache?.items ?? []);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState(false);
  const [activeIdx, setActiveIdx] = useState(-1);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setQuery(initialQuery);
  }, [initialQuery]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, []);

  const ensureLoaded = () => {
    if (indexCache) {
      if (items.length === 0) setItems(indexCache.items);
      return;
    }
    if (loading) return;
    setLoading(true);
    setError(false);
    loadSearchIndex()
      .then((data) => {
        setItems(data.items);
        setLoading(false);
      })
      .catch(() => {
        setError(true);
        setLoading(false);
      });
  };

  const trimmed = query.trim();
  const isZip = /^\d{5}$/.test(trimmed);

  const combinedItems = useMemo(() => {
    if (extraAlerts.length === 0) return items;
    const seen = new Set(items.filter((i) => i.kind === 'alert').map((i) => i.id));
    const extras = extraAlerts.filter((a) => !seen.has(a.id));
    return [...items, ...extras];
  }, [items, extraAlerts]);

  const results = useMemo(
    () => (isZip ? { grouped: [], total: 0 } : searchItems(combinedItems, trimmed)),
    [combinedItems, trimmed, isZip],
  );

  const flatItems = useMemo(
    () => results.grouped.flatMap((g) => g.items),
    [results.grouped],
  );
  const lastEmptyQueryRef = useRef<string | null>(null);

  useEffect(() => {
    if (!open || loading || error || isZip || !trimmed || results.total > 0) {
      if (!trimmed || results.total > 0) {
        lastEmptyQueryRef.current = null;
      }
      return;
    }
    if (lastEmptyQueryRef.current === trimmed) return;
    const timer = window.setTimeout(() => {
      lastEmptyQueryRef.current = trimmed;
      trackSearchEmpty();
    }, 300);
    return () => window.clearTimeout(timer);
  }, [open, loading, error, isZip, trimmed, results.total]);

  const handleSelect = (item: SearchIndexItem) => {
    setOpen(false);
    if (onSelectItem) {
      onSelectItem(item);
    } else {
      trackObjectOpen(item.kind, item.id);
      window.location.href = item.url;
    }
  };

  const handleZipGo = (zip: string) => {
    setOpen(false);
    if (onZipSubmit) {
      onZipSubmit(zip);
    } else {
      window.location.href = `/map/?zip=${encodeURIComponent(zip)}&radius=50`;
    }
  };

  const listboxId = `${id}-listbox`;

  return (
    <div ref={wrapRef} class={`site-search site-search--${variant}`}>
      <label for={id} class="sr-only">
        Search Ride Atlas
      </label>
      <input
        id={id}
        type="search"
        class="site-search-input"
        role="combobox"
        autocomplete="off"
        aria-autocomplete="list"
        aria-expanded={open && trimmed.length > 0 ? 'true' : 'false'}
        aria-controls={listboxId}
        aria-activedescendant={
          activeIdx >= 0 && flatItems[activeIdx] ? `${id}-opt-${activeIdx}` : undefined
        }
        placeholder={placeholder}
        value={query}
        onFocus={() => {
          ensureLoaded();
          if (trimmed) setOpen(true);
        }}
        onInput={(e) => {
          const val = (e.currentTarget as HTMLInputElement).value;
          setQuery(val);
          setActiveIdx(-1);
          setOpen(val.trim().length > 0);
          ensureLoaded();
          onQueryChange?.(val);
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            setOpen(false);
            setActiveIdx(-1);
          } else if (e.key === 'ArrowDown') {
            e.preventDefault();
            setOpen(true);
            setActiveIdx((i) => (flatItems.length === 0 ? -1 : (i + 1) % flatItems.length));
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            setActiveIdx((i) =>
              flatItems.length === 0 ? -1 : (i - 1 + flatItems.length) % flatItems.length,
            );
          } else if (e.key === 'Enter') {
            if (isZip) {
              e.preventDefault();
              handleZipGo(trimmed);
            } else if (activeIdx >= 0 && flatItems[activeIdx]) {
              e.preventDefault();
              handleSelect(flatItems[activeIdx]);
            } else if (flatItems.length > 0) {
              e.preventDefault();
              handleSelect(flatItems[0]);
            }
          }
        }}
      />

      {open && trimmed.length > 0 && (
        <div id={listboxId} class="site-search-dropdown" role="listbox" aria-label="Search results">
          {isZip ? (
            <button
              type="button"
              class="site-search-zip-action"
              onClick={() => handleZipGo(trimmed)}
            >
              <strong>Find rides &amp; stops near ZIP {trimmed}</strong>
              <span>Uses offline Texas ZIP centroids · 50 mi radius</span>
            </button>
          ) : loading ? (
            <div class="site-search-status">Searching catalog…</div>
          ) : error ? (
            <div class="site-search-status">
              Search index is temporarily unavailable.{' '}
              <a href="/map/">Open the interactive map</a> to browse.
            </div>
          ) : results.total === 0 ? (
            <div class="site-search-empty">
              <p>No matches for &ldquo;{trimmed}&rdquo;.</p>
              <p class="site-search-empty-hint">
                Try a road number like <button type="button" class="link-inline-btn" onClick={() => { setQuery('337'); setOpen(true); onQueryChange?.('337'); }}>337</button>, a town like{' '}
                <button type="button" class="link-inline-btn" onClick={() => { setQuery('Fredericksburg'); setOpen(true); onQueryChange?.('Fredericksburg'); }}>Fredericksburg</button>, or{' '}
                <a href="/map/">browse the map</a>.
              </p>
            </div>
          ) : (
            (() => {
              let runningIdx = 0;
              return results.grouped.map((group) => (
                <div key={group.kind} class="site-search-group">
                  <div class="site-search-group-label">{group.label}</div>
                  {group.items.map((item) => {
                    const idx = runningIdx++;
                    const active = idx === activeIdx;
                    return (
                      <a
                        key={`${item.kind}:${item.id}`}
                        id={`${id}-opt-${idx}`}
                        role="option"
                        aria-selected={active ? 'true' : 'false'}
                        href={item.url}
                        class={active ? 'site-search-option is-active' : 'site-search-option'}
                        onMouseEnter={() => setActiveIdx(idx)}
                        onClick={(e) => {
                          if (onSelectItem) {
                            e.preventDefault();
                            handleSelect(item);
                          } else {
                            trackObjectOpen(item.kind, item.id);
                          }
                        }}
                      >
                        <span class="site-search-option-title">
                          {stripMarkdownInline(item.title)}
                        </span>
                        <span class="site-search-option-sub">{item.subtitle}</span>
                      </a>
                    );
                  })}
                </div>
              ));
            })()
          )}
        </div>
      )}
    </div>
  );
}
