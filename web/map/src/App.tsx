import { useCallback, useEffect, useMemo, useRef, useState } from 'preact/hooks';
import {
  type ConsentStatus,
  type JsMapAdapter,
  type LazyLayerId,
  flatToNestedBounds,
  getConsent,
  initAnalytics,
  setConsent as persistConsent,
  trackFilterApply,
  trackObjectOpen,
  trackSearchEmpty,
} from './adapters';
import { ConditionsPanel, type ConditionsStatusState } from './components/ConditionsPanel';
import { Controls } from './components/Controls';
import { Details } from './components/Details';
import { type FuelDirectoryItem, FuelPanel, parseFuelGeoJson } from './components/FuelPanel';
import { PrivacyModal } from './components/PrivacyModal';
import { type RepairDirectoryItem, RepairPanel, parseRepairGeoJson } from './components/RepairPanel';
import { Results } from './components/Results';
import { AccountHeaderControl } from './engagement/components';
import { getEngagementSnapshot, openReportDialog } from './engagement/store';
import { routeAlertSummaryMap } from './conditions';
import {
  type CountedOption,
  countRouteOptions,
  filterPlaces,
  normalizePlaceTown,
} from './filters';
import {
  LoaderState,
  MAX_ATTACHED_LAYERS,
  distanceToViewportCenterSq,
  sortAndCapCandidates,
} from './loader';
import { loadTexasZipTable, lookupZipInTable } from './nearMe';
import { boundsIntersect, filterSummariesForOverview, routeNearPlaces } from './search';
import { CatalogState, type PanelSection } from './state';
import { placeCategoryLabel } from './text';
import { SearchBox, type SearchIndexItem } from './components/SearchBox';
import {
  type DistanceBucket,
  type RadiusMi,
  type RideCharacter,
  type SurfaceFilter,
  type UrlTab,
  buildMapHref,
  parseMapUrlState,
  serializeMapUrlParams,
} from './urlState';
import {
  type CatalogIndex,
  type ObjectDetail,
  type ObjectKey,
  type RoadCondition,
  objectKeyStr,
} from './types';

function urlTabFromState(st: CatalogState): UrlTab {
  if (st.panel === 'conditions') return 'alerts';
  if (st.panel === 'fuel') return 'fuel';
  if (st.panel === 'repair') return 'repair';
  return st.filter.kind === 'place' ? 'places' : 'routes';
}

function parseObjectKeyStr(keyStr: string): ObjectKey | null {
  const idx = keyStr.indexOf(':');
  if (idx === -1) return null;
  const kind = keyStr.slice(0, idx);
  const id = keyStr.slice(idx + 1);
  if ((kind === 'route' || kind === 'place' || kind === 'road') && id) {
    return { kind, id };
  }
  return null;
}

function buildLayerFlags(st: CatalogState) {
  return {
    routes: st.routesOverlayVisible,
    places: st.placesOverlayVisible,
    conditions: st.conditionsOverlayVisible,
    fuel: st.fuelLayerVisible,
    repair: st.repairLayerVisible,
    deadZones: st.deadZonesLayerVisible,
  };
}

function syncUrlFromState(
  st: CatalogState,
  viewport: { lat: number; lng: number; zoom: number } | null,
  replace = false,
): void {
  const params = serializeMapUrlParams({
    viewport,
    tab: urlTabFromState(st),
    layers: buildLayerFlags(st),
    query: st.filter.query,
    zip: st.activeZip,
    near: !st.activeZip && st.sortByNearMe ? st.userLocation : null,
    radiusMi: st.filter.radiusMi,
    distBucket: st.filter.distBucket,
    characters: st.filter.characters,
    surface: st.filter.surface,
    placeCategories: st.filter.kind === 'place' ? st.filter.categories : [],
    town: st.filter.town,
    selection: st.selectedKey,
  });
  const qs = params.toString();
  const nextUrl = `${window.location.pathname}${qs ? `?${qs}` : ''}${window.location.hash}`;
  if (replace) window.history.replaceState(null, '', nextUrl);
  else window.history.pushState(null, '', nextUrl);
}

export interface AppProps {
  mode?: 'full' | 'hero';
}

export function App({ mode = 'full' }: AppProps) {
  const isHero = mode === 'hero';
  const stateRef = useRef<CatalogState>(null as unknown as CatalogState);
  if (stateRef.current === null) {
    const initial = new CatalogState();
    if (!isHero && typeof window !== 'undefined') {
      const parsedInit = parseMapUrlState(window.location.search);
      if (parsedInit.layers) {
        initial.routesOverlayVisible = parsedInit.layers.routes;
        initial.placesOverlayVisible = parsedInit.layers.places;
        initial.conditionsOverlayVisible = parsedInit.layers.conditions;
        initial.fuelLayerVisible = parsedInit.layers.fuel;
        initial.repairLayerVisible = parsedInit.layers.repair;
        initial.deadZonesLayerVisible = parsedInit.layers.deadZones;
      }
      if (parsedInit.tab === 'alerts') {
        initial.panel = 'conditions';
        initial.conditionsOverlayVisible = true;
      } else if (parsedInit.tab === 'fuel') {
        initial.panel = 'fuel';
        initial.fuelLayerVisible = true;
      } else if (parsedInit.tab === 'repair') {
        initial.panel = 'repair';
        initial.repairLayerVisible = true;
      } else if (parsedInit.tab === 'places') {
        initial.panel = 'catalog';
        initial.setKind('place');
        initial.placesOverlayVisible = true;
      }
    }
    stateRef.current = initial;
  }
  const loaderRef = useRef(new LoaderState());
  const overviewBundleStatusRef = useRef<'idle' | 'loading' | 'done'>('idle');
  const mapRef = useRef<JsMapAdapter | null>(null);
  const detailReqIdRef = useRef(0);
  const lastSelectedKeyRef = useRef<ObjectKey | null>(null);
  const urlMoveTimerRef = useRef<number | null>(null);
  const [, setTick] = useState(0);
  const bump = useCallback(() => setTick((t) => t + 1), []);

  const [index, setIndex] = useState<CatalogIndex | null>(null);
  const [indexLoading, setIndexLoading] = useState(true);
  const [indexError, setIndexError] = useState<string | null>(null);
  const [detail, setDetail] = useState<ObjectDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [mobileSnap, setMobileSnap] = useState<'collapsed' | 'half' | 'expanded'>('half');
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [consent, setConsent] = useState<ConsentStatus>('unset');
  const [privacyOpen, setPrivacyOpen] = useState(false);
  const [layersOpen, setLayersOpen] = useState(false);
  const [nearMeError, setNearMeError] = useState<string | null>(null);
  const [alertCount, setAlertCount] = useState(0);
  const [conditionsAlerts, setConditionsAlerts] = useState<RoadCondition[]>([]);
  const [conditionsStatus, setConditionsStatus] = useState<ConditionsStatusState>({ kind: 'idle' });
  const [activeAlertId, setActiveAlertId] = useState<string | null>(null);
  const [fuelStops, setFuelStops] = useState<FuelDirectoryItem[]>([]);
  const [fuelLoaded, setFuelLoaded] = useState(false);
  const [fuelLoading, setFuelLoading] = useState(false);
  const [fuelError, setFuelError] = useState<string | null>(null);
  const [repairShops, setRepairShops] = useState<RepairDirectoryItem[]>([]);
  const [repairLoaded, setRepairLoaded] = useState(false);
  const [repairLoading, setRepairLoading] = useState(false);
  const [repairError, setRepairError] = useState<string | null>(null);
  const [geometryWarning, setGeometryWarning] = useState(false);
  const [roadsLimitExceeded, setRoadsLimitExceeded] = useState(false);
  const [layerErrors, setLayerErrors] = useState<Partial<Record<LazyLayerId, string>>>({});

  const indexRef = useRef<CatalogIndex | null>(null);
  indexRef.current = index;

  const loadIndex = useCallback(() => {
    setIndexLoading(true);
    setIndexError(null);
    fetch('/catalog-index.json')
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json() as Promise<CatalogIndex>;
      })
      .then((data) => {
        setIndex(data);
        setIndexLoading(false);
      })
      .catch((err) => {
        setIndexError(err instanceof Error ? err.message : String(err));
        setIndexLoading(false);
      });
  }, []);

  const loadDetail = useCallback((key: ObjectKey) => {
    const idx = indexRef.current;
    const reqId = ++detailReqIdRef.current;
    const summary = idx?.objects.find((o) => objectKeyStr(o.key) === objectKeyStr(key));
    const detailUrl = summary?.detail_url ?? `/data/${key.kind}s/${key.id}.json`;
    setDetail(null);
    setDetailLoading(true);
    setDetailError(null);
    fetch(detailUrl)
      .then((res) => {
        if (res.status === 404) throw new Error('Object not found');
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json() as Promise<ObjectDetail>;
      })
      .then((data) => {
        if (reqId !== detailReqIdRef.current) return;
        setDetail(data);
        setDetailLoading(false);
        if (!data.geometry_url && mapRef.current && data.coordinates && data.coordinates.length >= 2) {
          const [lon, lat] = data.coordinates;
          mapRef.current.setSelection(key, {
            type: 'Feature',
            geometry: { type: 'Point', coordinates: [lon, lat] },
            properties: {
              title: data.title,
              place_category: data.place_category ?? '',
              summary: data.summary ?? '',
            },
          });
          mapRef.current.fitBounds([
            [lon - 0.02, lat - 0.02],
            [lon + 0.02, lat + 0.02],
          ]);
          if (!isHero) {
            const cz = mapRef.current.getCenterZoom?.();
            const isNearPlace =
              cz && Math.abs(cz.lat - lat) < 0.05 && Math.abs(cz.lng - lon) < 0.05;
            syncUrlFromState(
              stateRef.current,
              isNearPlace ? cz : { lat, lng: lon, zoom: cz && cz.zoom > 10 ? cz.zoom : 13 },
              true,
            );
          }
        }
        if (data.geometry_url && mapRef.current) {
          fetch(data.geometry_url)
            .then((r) => (r.ok ? r.json() : null))
            .then((feat) => {
              if (reqId !== detailReqIdRef.current) return;
              if (feat && mapRef.current) {
                const props = (feat.properties ?? {}) as Record<string, unknown>;
                const enrichedFeat = {
                  ...feat,
                  properties: {
                    ...props,
                    is_dirt: Boolean(props.is_dirt ?? (data.category === 'Dirt Roads')),
                  },
                };
                mapRef.current.setSelection(key, enrichedFeat);
                if (data.bounds) mapRef.current.fitBounds(flatToNestedBounds(data.bounds));
                else mapRef.current.reframeSelection();
                if (!isHero) {
                  syncUrlFromState(
                    stateRef.current,
                    mapRef.current.getCenterZoom?.() ?? null,
                    true,
                  );
                }
              }
            })
            .catch(() => {});
        }
      })
      .catch((err) => {
        if (reqId !== detailReqIdRef.current) return;
        setDetail(null);
        setDetailError(err instanceof Error ? err.message : String(err));
        setDetailLoading(false);
      });
  }, [isHero]);

  const handleSelect = useCallback(
    (key: ObjectKey) => {
      lastSelectedKeyRef.current = key;
      stateRef.current.selectWithPriorContext(key);
      if (!isHero) {
        syncUrlFromState(stateRef.current, mapRef.current?.getCenterZoom?.() ?? null, false);
      }
      trackObjectOpen(key.kind, key.id);
      setMobileSnap('half');
      bump();
      loadDetail(key);
    },
    [bump, loadDetail, isHero],
  );

  const handleSelectPlaceFromRoute = useCallback(
    (placeKey: ObjectKey) => {
      const fromRoute = stateRef.current.selectedKey;
      if (fromRoute && fromRoute.kind === 'route') {
        stateRef.current.selectPlaceFromRoute(placeKey, fromRoute);
      } else {
        stateRef.current.selectWithPriorContext(placeKey);
      }
      if (!isHero) {
        syncUrlFromState(stateRef.current, mapRef.current?.getCenterZoom?.() ?? null, false);
      }
      trackObjectOpen(placeKey.kind, placeKey.id);
      bump();
      loadDetail(placeKey);
    },
    [bump, loadDetail, isHero],
  );

  const handleSelectRef = useRef(handleSelect);
  handleSelectRef.current = handleSelect;
  const loadDetailRef = useRef(loadDetail);
  loadDetailRef.current = loadDetail;

  const ensureFuelLoaded = useCallback(() => {
    if (fuelLoaded || fuelLoading) return;
    setFuelLoading(true);
    setFuelError(null);
    fetch('/data/fuel-stops.geojson')
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((data) => {
        setFuelStops(parseFuelGeoJson(data));
        setFuelLoaded(true);
        setFuelLoading(false);
      })
      .catch((err) => {
        setFuelError(err instanceof Error ? err.message : String(err));
        setFuelLoading(false);
      });
  }, [fuelLoaded, fuelLoading]);

  const ensureRepairLoaded = useCallback(() => {
    if (repairLoaded || repairLoading) return;
    setRepairLoading(true);
    setRepairError(null);
    fetch('/data/repair-shops.geojson')
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((data) => {
        setRepairShops(parseRepairGeoJson(data));
        setRepairLoaded(true);
        setRepairLoading(false);
      })
      .catch((err) => {
        setRepairError(err instanceof Error ? err.message : String(err));
        setRepairLoading(false);
      });
  }, [repairLoaded, repairLoading]);

  useEffect(() => {
    if (!isHero) {
      initAnalytics();
      setConsent(getConsent());
      window.CatalogPWA?.initServiceWorker?.();
      window.CatalogPWA?.getSavedKeys?.()
        .then((keys) => {
          if (!Array.isArray(keys)) return;
          for (const k of keys) {
            stateRef.current.savedKeys.add(typeof k === 'string' ? k : objectKeyStr(k));
          }
          bump();
        })
        .catch(() => {});
    }

    const parsed = isHero ? parseMapUrlState('') : parseMapUrlState(window.location.search);
    if (parsed.layers) {
      stateRef.current.routesOverlayVisible = parsed.layers.routes;
      stateRef.current.placesOverlayVisible = parsed.layers.places;
      stateRef.current.conditionsOverlayVisible = parsed.layers.conditions;
      stateRef.current.fuelLayerVisible = parsed.layers.fuel;
      stateRef.current.repairLayerVisible = parsed.layers.repair;
      stateRef.current.deadZonesLayerVisible = parsed.layers.deadZones;
    }
    if (parsed.tab === 'alerts') {
      stateRef.current.panel = 'conditions';
      stateRef.current.conditionsOverlayVisible = true;
    } else if (parsed.tab === 'fuel') {
      stateRef.current.panel = 'fuel';
      stateRef.current.fuelLayerVisible = true;
    } else if (parsed.tab === 'repair') {
      stateRef.current.panel = 'repair';
      stateRef.current.repairLayerVisible = true;
    } else if (parsed.tab === 'places') {
      stateRef.current.panel = 'catalog';
      stateRef.current.setKind('place');
      stateRef.current.placesOverlayVisible = true;
    }
    if (parsed.query) stateRef.current.setQuery(parsed.query);
    if (parsed.distBucket) stateRef.current.setDistBucket(parsed.distBucket);
    if (parsed.characters.length > 0) stateRef.current.setCharacters(parsed.characters);
    if (parsed.surface) stateRef.current.setSurface(parsed.surface);
    if (parsed.placeCategories.length > 0 && stateRef.current.filter.kind === 'place') {
      stateRef.current.setCategories(parsed.placeCategories);
    }
    if (parsed.town) stateRef.current.setTown(parsed.town);
    if (parsed.near) {
      stateRef.current.setOrigin(parsed.near, null, parsed.radiusMi ?? 50);
    } else if (parsed.zip) {
      loadTexasZipTable()
        .then((table) => {
          const res = lookupZipInTable(parsed.zip!, table);
          if (res.ok) {
            stateRef.current.setOrigin(res.coords, res.zip, parsed.radiusMi ?? 50);
            mapRef.current?.setUserLocation(res.coords[1], res.coords[0], 0);
            bump();
          } else {
            setNearMeError(res.message);
          }
        })
        .catch(() => {});
    }
    if (parsed.selection) {
      lastSelectedKeyRef.current = parsed.selection;
      stateRef.current.selectKey(parsed.selection);
    }

    loadIndex();

    if (typeof window.createMap === 'function') {
      const adapter = window.createMap('map-canvas', {
        onSelect: (key) => handleSelectRef.current(key),
        onBoundsChanged: (bounds, initial) => {
          const flat: [number, number, number, number] = [
            bounds[0][0],
            bounds[0][1],
            bounds[1][0],
            bounds[1][1],
          ];
          stateRef.current.viewportBounds = flat;
          if (!initial) {
            stateRef.current.setPendingBounds(flat);
            if (!isHero) {
              if (urlMoveTimerRef.current !== null) window.clearTimeout(urlMoveTimerRef.current);
              urlMoveTimerRef.current = window.setTimeout(() => {
                syncUrlFromState(
                  stateRef.current,
                  mapRef.current?.getCenterZoom?.() ?? null,
                  true,
                );
              }, 250);
            }
          }
          bump();
        },
        onUserLocation: (lat, lon) => {
          setNearMeError(null);
          stateRef.current.setOrigin([lon, lat], null, stateRef.current.filter.radiusMi ?? 50);
          bump();
        },
        onPassiveUserLocation: (lat, lon) => {
          stateRef.current.setUserLocation([lon, lat]);
          bump();
        },
        onLocationError: (msg) => {
          setNearMeError(msg);
        },
        onConditionsUpdate: (update) => {
          const u = update as {
            error?: string;
            updated?: string;
            total?: number;
            alerts?: RoadCondition[];
          };
          if (u.error) {
            setConditionsStatus({ kind: 'error', message: u.error });
          } else {
            const list = Array.isArray(u.alerts) ? u.alerts : [];
            setConditionsAlerts(list);
            setAlertCount(u.total ?? list.length);
            setConditionsStatus({
              kind: 'ready',
              updated: u.updated ?? '',
              total: u.total ?? list.length,
            });
          }
        },
        onConditionSelect: (id) => setActiveAlertId(id),
        onLayerError: (layer, message) => {
          setLayerErrors((prev) => ({ ...prev, [layer]: message }));
        },
        onLayerLoaded: (layer) => {
          setLayerErrors((prev) => {
            if (!(layer in prev)) return prev;
            const next = { ...prev };
            delete next[layer];
            return next;
          });
        },
      });
      mapRef.current = adapter;
      if (parsed.viewport) {
        adapter.setCenterZoom?.(parsed.viewport.lat, parsed.viewport.lng, parsed.viewport.zoom);
      }
      if (stateRef.current.conditionsOverlayVisible) {
        setConditionsStatus((prev) => (prev.kind === 'ready' ? prev : { kind: 'loading' }));
        adapter.setConditions(true, stateRef.current.conditionsFilter, false, true);
      }
      adapter.probeGrantedLocation();
      if (stateRef.current.fuelLayerVisible) {
        adapter.setFuelLayer(true);
        ensureFuelLoaded();
      }
      if (stateRef.current.repairLayerVisible) {
        adapter.setRepairLayer(true);
        ensureRepairLoaded();
      }
      if (stateRef.current.deadZonesLayerVisible) {
        adapter.setDeadZonesLayer(true);
      }
      if (!stateRef.current.routesOverlayVisible) {
        adapter.setRoutesVisible(false);
      }
      return () => {
        if (urlMoveTimerRef.current !== null) window.clearTimeout(urlMoveTimerRef.current);
        adapter.destroy?.();
        mapRef.current = null;
      };
    }
  }, []);

  const prevMobileSnapRef = useRef(mobileSnap);
  useEffect(() => {
    if (prevMobileSnapRef.current === mobileSnap) return;
    prevMobileSnapRef.current = mobileSnap;
    const t1 = window.setTimeout(() => mapRef.current?.reframeForPanelSnap(), 350);
    const t2 = window.setTimeout(() => mapRef.current?.reframeForPanelSnap(), 500);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, [mobileSnap]);

  useEffect(() => {
    if (isHero) return;
    const onPopState = () => {
      const parsed = parseMapUrlState(window.location.search);
      const sel = parsed.selection;
      if (sel) {
        lastSelectedKeyRef.current = sel;
        stateRef.current.selectKey(sel);
        loadDetailRef.current(sel);
      } else {
        detailReqIdRef.current += 1;
        stateRef.current.restoreBackToResults();
        setDetail(null);
        setDetailError(null);
        setDetailLoading(false);
        mapRef.current?.clearSelection();
      }
      bump();
    };
    window.addEventListener('popstate', onPopState);
    return () => window.removeEventListener('popstate', onPopState);
  }, [bump, isHero]);

  useEffect(() => {
    if (!index) return;
    if (mapRef.current) {
      const routeMeta = index.objects
        .filter((o) => o.key.kind === 'route')
        .map((o) => ({
          id: o.key.id,
          title: o.title,
          color: o.color ?? '#2563eb',
          bounds: o.bounds,
        }));
      mapRef.current.setRouteIndex(routeMeta);
    }
    if (stateRef.current.selectedKey && !detail && !detailLoading && !detailError) {
      loadDetailRef.current(stateRef.current.selectedKey);
    }
  }, [index]);

  const st = stateRef.current;

  // Synchronize conditions overlay and passive geolocation probe.
  const shouldFetchConditions =
    st.conditionsOverlayVisible ||
    st.panel === 'conditions' ||
    st.selectedKey?.kind === 'route';
  useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    map.setConditions(st.conditionsOverlayVisible, st.conditionsFilter, false, shouldFetchConditions);
  }, [st.conditionsOverlayVisible, st.conditionsFilter, shouldFetchConditions]);

  useEffect(() => {
    if (st.panel === 'conditions' && !st.userLocation) {
      mapRef.current?.probeGrantedLocation();
    }
  }, [st.panel, st.userLocation]);

  const routeMetaById = useMemo(() => {
    const map = new Map<string, { title: string; color: string }>();
    if (!index) return map;
    for (const o of index.objects) {
      if (o.key.kind === 'route') {
        map.set(o.key.id, { title: o.title, color: o.color ?? '#2563eb' });
      }
    }
    return map;
  }, [index]);

  const routeAlertCounts = useMemo(
    () => routeAlertSummaryMap(conditionsAlerts, index),
    [conditionsAlerts, index],
  );

  const catalogPlacesCount = useMemo(
    () => (index ? index.objects.filter((o) => o.key.kind === 'place').length : 0),
    [index],
  );

  const unavailableKeys = useMemo(() => {
    if (!st.filter.savedOnly || !index) return [];
    const present = new Set(index.objects.map((o) => objectKeyStr(o.key)));
    const out: ObjectKey[] = [];
    for (const raw of st.savedKeys) {
      if (present.has(raw)) continue;
      const parsed = parseObjectKeyStr(raw);
      if (parsed && parsed.kind === st.filter.kind) out.push(parsed);
    }
    return out;
  }, [index, st.filter.savedOnly, st.filter.kind, st.savedKeys.size, st.filterGeneration]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || !index) return;
    const byId = new Map(index.objects.map((o) => [objectKeyStr(o.key), o]));
    const keys = stateRef.current.visiblePlaceKeys(index);
    const points = keys
      .map((k) => byId.get(objectKeyStr(k)))
      .filter((o): o is NonNullable<typeof o> => Boolean(o && o.point))
      .map((o) => ({
        key: o.key,
        title: o.title,
        summary: o.summary,
        lat: o.point![1],
        lon: o.point![0],
        point: o.point,
        coordinates: o.point,
        category: o.place_category ?? o.category ?? 'other',
        place_category: o.place_category,
      }));
    map.setPlaces(points);
  });

  // Load/detach routes passing within 1 mile of visible places when "Show nearby routes" is enabled.
  const nearbyLayerKeysRef = useRef<Set<string>>(new Set());
  const selectedKeyStr = st.selectedKey ? objectKeyStr(st.selectedKey) : null;
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !index) return;
    const clearNearby = () => {
      for (const id of nearbyLayerKeysRef.current) {
        map.removeOverview({ kind: 'route', id });
      }
      nearbyLayerKeysRef.current.clear();
    };
    if (
      selectedKeyStr !== null ||
      stateRef.current.filter.kind !== 'place' ||
      !stateRef.current.nearbyRoutesVisible
    ) {
      clearNearby();
      return;
    }
    const byId = new Map(index.objects.map((o) => [objectKeyStr(o.key), o]));
    const placePoints = stateRef.current
      .visiblePlaceKeys(index)
      .map((k) => byId.get(objectKeyStr(k))?.point)
      .filter((p): p is [number, number] => Boolean(p));
    if (placePoints.length === 0) {
      clearNearby();
      return;
    }
    let cancelled = false;
    const routes = index.objects.filter((o) => o.key.kind === 'route' && o.overview_url);
    Promise.all(
      routes.map(async (r) => {
        try {
          let feat = loaderRef.current.cache.get(`route:${r.key.id}`) as
            | {
                properties?: Record<string, unknown>;
                geometry?: { type?: string; coordinates?: [number, number][] };
              }
            | undefined;
          if (!feat) {
            const res = await fetch(r.overview_url!);
            if (!res.ok) return null;
            feat = (await res.json()) as {
              properties?: Record<string, unknown>;
              geometry?: { type?: string; coordinates?: [number, number][] };
            };
          }
          const coords = feat.geometry?.coordinates;
          if (!Array.isArray(coords) || !routeNearPlaces(coords, placePoints)) return null;
          feat.properties = {
            ...(feat.properties ?? {}),
            color: r.color ?? '#2563eb',
            is_dirt: Boolean(feat.properties?.is_dirt ?? (r.category === 'Dirt Roads')),
          };
          return { route: r, feat };
        } catch {
          return null;
        }
      }),
    ).then((hits) => {
      if (cancelled) return;
      clearNearby();
      for (const hit of hits) {
        if (!hit) continue;
        map.setOverview(hit.route.key, hit.feat);
        nearbyLayerKeysRef.current.add(hit.route.key.id);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [
    index,
    selectedKeyStr,
    stateRef.current.filter.kind,
    stateRef.current.nearbyRoutesVisible,
    stateRef.current.filterGeneration,
  ]);

  // Pump overview loader when viewport or filters change.
  const pumpLoader = useCallback(() => {
    const map = mapRef.current;
    const loader = loaderRef.current;
    if (!map || overviewBundleStatusRef.current === 'loading') return;
    let next = loader.nextRequest();
    while (next) {
      const req = next;
      const reqGen = loader.generation;
      fetch(req.overviewUrl)
        .then((res) => (res.ok ? res.json() : null))
        .then((feat) => {
          const { add, remove } = loader.completeRequest(reqGen, req.key, feat);
          if (remove) {
            const [kind, ...rest] = remove.split(':');
            map.removeOverview({ kind: kind as ObjectKey['kind'], id: rest.join(':') });
          }
          if (add) map.setOverview(add[0], add[1]);
          setGeometryWarning(loader.hasError);
          pumpLoader();
        })
        .catch(() => {
          loader.completeRequest(reqGen, req.key, null);
          setGeometryWarning(loader.hasError);
          pumpLoader();
        });
      next = loader.nextRequest();
    }
  }, []);

  const syncOverviewTargets = useCallback(() => {
    const map = mapRef.current;
    if (!map || !index || !st.viewportBounds) return;
    if (st.selectedKey) {
      setRoadsLimitExceeded(false);
      return;
    }
    if (overviewBundleStatusRef.current === 'idle') {
      overviewBundleStatusRef.current = 'loading';
      fetch('/data/overview/routes.geojson')
        .then((res) => (res.ok ? res.json() : null))
        .then((fc: { features?: Array<{ properties?: { id?: string } }> } | null) => {
          const loader = loaderRef.current;
          if (fc && Array.isArray(fc.features)) {
            for (const feat of fc.features) {
              const id = feat?.properties?.id;
              if (id && !loader.cache.contains(`route:${id}`)) {
                loader.cache.insert(`route:${id}`, feat);
              }
            }
          }
          const activeMap = mapRef.current;
          const remaining = [];
          for (const cand of loader.pendingQueue) {
            const keyId = objectKeyStr(cand.key);
            const cached = loader.cache.get(keyId);
            if (cached !== undefined) {
              if (activeMap && loader.targetKeys.has(keyId) && !loader.attachedLayers.has(keyId)) {
                loader.attachedLayers.add(keyId);
                activeMap.setOverview(cand.key, cached);
              }
            } else {
              remaining.push(cand);
            }
          }
          loader.pendingQueue = remaining;
          overviewBundleStatusRef.current = 'done';
          pumpLoader();
          bump();
        })
        .catch(() => {
          overviewBundleStatusRef.current = 'done';
          pumpLoader();
          bump();
        });
    }
    const matching = filterSummariesForOverview(index, st.filter, st.viewportBounds);
    const candidates = matching.map((s) => ({
      key: s.key,
      overviewUrl: s.overview_url!,
      bounds: s.bounds,
      color: s.color ?? null,
      centerDistanceSq: distanceToViewportCenterSq(s.bounds, st.viewportBounds!),
    }));
    const [capped, exceeded] = sortAndCapCandidates(
      candidates,
      st.selectedKey,
      MAX_ATTACHED_LAYERS,
    );
    setRoadsLimitExceeded(exceeded);
    const { toRemove, toAdd } = loaderRef.current.setTargetCandidates(st.filterGeneration, capped);
    for (const id of toRemove) {
      const [kind, ...rest] = id.split(':');
      map.removeOverview({ kind: kind as ObjectKey['kind'], id: rest.join(':') });
    }
    for (const [k, feat] of toAdd) map.setOverview(k, feat);
    pumpLoader();
  }, [index, st, pumpLoader, bump]);

  useEffect(() => {
    syncOverviewTargets();
  });

  const handleRetryGeometry = useCallback(() => {
    const loader = loaderRef.current;
    loader.hasError = false;
    setGeometryWarning(false);
    // Bump filterGeneration passed to setTargetCandidates so failed entries are re-queued.
    const map = mapRef.current;
    if (!map || !index || !st.viewportBounds) return;
    const matching = filterSummariesForOverview(index, st.filter, st.viewportBounds);
    const candidates = matching.map((s) => ({
      key: s.key,
      overviewUrl: s.overview_url!,
      bounds: s.bounds,
      color: s.color ?? null,
      centerDistanceSq: distanceToViewportCenterSq(s.bounds, st.viewportBounds!),
    }));
    const [capped, exceeded] = sortAndCapCandidates(
      candidates,
      st.selectedKey,
      MAX_ATTACHED_LAYERS,
    );
    setRoadsLimitExceeded(exceeded);
    const { toRemove, toAdd } = loader.setTargetCandidates(-1 - loader.generation, capped);
    for (const id of toRemove) {
      const [kind, ...rest] = id.split(':');
      map.removeOverview({ kind: kind as ObjectKey['kind'], id: rest.join(':') });
    }
    for (const [k, feat] of toAdd) map.setOverview(k, feat);
    pumpLoader();
  }, [index, st, pumpLoader]);

  const resultKeys = useMemo(() => {
    if (!index) return [];
    const base = st.currentResults(index);
    if (!st.syncToViewport || !st.viewportBounds || st.filter.appliedBounds) return base;
    const byKey = new Map(index.objects.map((o) => [objectKeyStr(o.key), o]));
    return base.filter((k) => {
      const s = byKey.get(objectKeyStr(k));
      return s ? boundsIntersect(s.bounds, st.viewportBounds!) : false;
    });
  }, [
    index,
    st.filterGeneration,
    st.savedKeys.size,
    st.sort,
    st.sortByNearMe,
    st.syncToViewport,
    st.viewportBounds,
    st.routesOverlayVisible,
    st.placesOverlayVisible,
  ]);

  useEffect(() => {
    if (index && !indexLoading && resultKeys.length === 0 && st.filter.query.trim()) {
      trackSearchEmpty();
    }
  }, [index, indexLoading, resultKeys.length, st.filter.query]);

  const pageKeys = st.pageSlice(resultKeys);
  const pageSummaries = useMemo(() => {
    if (!index) return [];
    const byId = new Map(index.objects.map((o) => [objectKeyStr(o.key), o]));
    return pageKeys
      .map((k) => byId.get(objectKeyStr(k)))
      .filter((s): s is NonNullable<typeof s> => Boolean(s));
  }, [index, pageKeys]);

  const clearActiveSelection = useCallback(() => {
    detailReqIdRef.current += 1;
    st.closeDrawer();
    setDetail(null);
    setDetailError(null);
    setDetailLoading(false);
    mapRef.current?.clearSelection();
  }, [st]);

  const handlePanelChange = (next: PanelSection) => {
    st.panel = next;
    clearActiveSelection();
    if (next === 'conditions') {
      st.conditionsOverlayVisible = true;
      setConditionsStatus((prev) => (prev.kind === 'ready' ? prev : { kind: 'loading' }));
      mapRef.current?.setConditions(true, st.conditionsFilter, false, true);
      if (!st.userLocation) mapRef.current?.probeGrantedLocation();
    } else if (next === 'fuel') {
      st.fuelLayerVisible = true;
      mapRef.current?.setFuelLayer(true);
      ensureFuelLoaded();
    } else if (next === 'repair') {
      st.repairLayerVisible = true;
      mapRef.current?.setRepairLayer(true);
      ensureRepairLoaded();
    }
    syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
    bump();
  };

  const handleRetryLayer = (layer: LazyLayerId) => {
    setLayerErrors((prev) => {
      const next = { ...prev };
      delete next[layer];
      return next;
    });
    mapRef.current?.retryLayer?.(layer);
    if (layer === 'fuel') {
      setFuelLoaded(false);
      setFuelError(null);
      ensureFuelLoaded();
    } else if (layer === 'repair') {
      setRepairLoaded(false);
      setRepairError(null);
      ensureRepairLoaded();
    }
  };

  const LAYER_LABELS: Record<LazyLayerId, string> = {
    fuel: 'Fuel stops',
    repair: 'Repair shops',
    dead_zones: 'No Cell (FCC)',
  };

  const handleToggleSave = (key: ObjectKey) => {
    const nowSaved = st.toggleSavedKey(key);
    if (nowSaved) window.CatalogPWA?.saveObject?.(key.kind, key.id);
    else window.CatalogPWA?.removeSaved?.(key.kind, key.id);
    bump();
  };

  const handleBack = () => {
    const prevKey = lastSelectedKeyRef.current ?? st.selectedKey;
    detailReqIdRef.current += 1;
    st.restoreBackToResults();
    setDetail(null);
    setDetailError(null);
    setDetailLoading(false);
    mapRef.current?.clearSelection();
    syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
    bump();
    if (prevKey) {
      window.setTimeout(() => {
        const candidates = [
          document.getElementById(`desktop-card-${prevKey.id}`),
          document.getElementById(`mobile-card-${prevKey.id}`),
        ];
        for (const el of candidates) {
          if (el && (el.offsetParent !== null || el.clientWidth > 0)) {
            el.focus();
            return;
          }
        }
      }, 40);
    }
  };

  const handleSetConsent = (next: ConsentStatus) => {
    persistConsent(next);
    setConsent(next);
  };

  const handleZipSubmit = useCallback(
    async (rawZip: string, radius: RadiusMi) => {
      const trimmed = rawZip.trim();
      if (!/^\d{5}$/.test(trimmed)) {
        setNearMeError('Enter a 5-digit Texas ZIP code (for example, 78701).');
        return;
      }
      try {
        const table = await loadTexasZipTable();
        const res = lookupZipInTable(trimmed, table);
        if (!res.ok) {
          setNearMeError(res.message);
          return;
        }
        setNearMeError(null);
        st.setOrigin(res.coords, res.zip, radius);
        mapRef.current?.setUserLocation(res.coords[1], res.coords[0], 0);
        if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
        bump();
      } catch {
        setNearMeError('Could not load the offline ZIP table right now.');
      }
    },
    [st, isHero, bump],
  );

  const handleSearchSelectItem = useCallback(
    (item: SearchIndexItem) => {
      if (item.kind === 'route' || item.kind === 'place') {
        st.panel = 'catalog';
        st.setKind(item.kind);
        handleSelect({ kind: item.kind, id: item.id });
      } else if (item.kind === 'alert') {
        handlePanelChange('conditions');
      } else {
        window.location.href = item.url;
      }
    },
    [st, handleSelect],
  );

  const routeCatalog = useMemo(
    () => (index ? index.objects.filter((o) => o.key.kind === 'route') : []),
    [index],
  );
  const placeCatalog = useMemo(
    () => (index ? index.objects.filter((o) => o.key.kind === 'place') : []),
    [index],
  );

  const routeOptionCounts = useMemo(
    () =>
      countRouteOptions(routeCatalog, {
        query: st.filter.query,
        distBucket: st.filter.distBucket,
        characters: st.filter.characters,
        surface: st.filter.surface,
        origin: st.sortByNearMe ? st.userLocation : null,
        radiusMi: st.filter.radiusMi,
      }),
    [routeCatalog, st.filterGeneration, st.sortByNearMe, st.userLocation],
  );

  const placeCatOptions: CountedOption<string>[] = useMemo(() => {
    const cats = Array.from(
      new Set(
        placeCatalog
          .map((p) => p.place_category?.toLowerCase())
          .filter((c): c is string => Boolean(c)),
      ),
    ).sort();
    return cats.map((cat) => {
      const count = filterPlaces(placeCatalog, {
        query: st.filter.query,
        placeCategories: [cat],
        town: st.filter.town,
        origin: st.sortByNearMe ? st.userLocation : null,
        radiusMi: st.filter.radiusMi,
      }).length;
      return { value: cat, label: placeCategoryLabel(cat), count, disabled: count === 0 };
    });
  }, [placeCatalog, st.filterGeneration, st.sortByNearMe, st.userLocation]);

  const townOptions: CountedOption<string>[] = useMemo(() => {
    const towns = new Set<string>();
    for (const p of placeCatalog) {
      const t = p.town ?? normalizePlaceTown(p.address);
      if (t) towns.add(t);
    }
    return Array.from(towns)
      .sort((a, b) => a.localeCompare(b))
      .map((town) => {
        const count = filterPlaces(placeCatalog, {
          query: st.filter.query,
          placeCategories: st.filter.kind === 'place' ? st.filter.categories : [],
          town,
          origin: st.sortByNearMe ? st.userLocation : null,
          radiusMi: st.filter.radiusMi,
        }).length;
        return { value: town, label: town, count, disabled: count === 0 };
      });
  }, [placeCatalog, st.filterGeneration, st.sortByNearMe, st.userLocation]);

  const sharedControlsProps = {
    panel: st.panel,
    kind: st.filter.kind,
    query: st.filter.query,
    categories: st.filter.categories,
    minDistance: st.filter.minDistanceMi,
    maxDistance: st.filter.maxDistanceMi,
    distBucket: st.filter.distBucket,
    characters: st.filter.characters,
    surface: st.filter.surface,
    town: st.filter.town,
    townOptions,
    distOptions: routeOptionCounts.distOptions,
    charOptions: routeOptionCounts.charOptions,
    surfaceOptions: routeOptionCounts.surfaceOptions,
    placeCatOptions,
    savedOnly: st.filter.savedOnly,
    nearbyRoutes: st.nearbyRoutesVisible,
    hasPendingBounds: st.pendingBounds !== null,
    hasAppliedBounds: st.filter.appliedBounds !== null,
    syncToViewport: st.syncToViewport,
    isNearMe: st.sortByNearMe,
    hasUserLocation: st.userLocation !== null,
    activeZip: st.activeZip,
    radiusMi: st.filter.radiusMi,
    nearMeError,
    sort: st.sort,
    onPanelChange: handlePanelChange,
    onKindChange: (kind: 'route' | 'place' | 'road') => {
      st.setKind(kind);
      clearActiveSelection();
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onQueryChange: (q: string) => {
      st.setQuery(q);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, true);
      bump();
    },
    onCategoryToggle: (cat: string) => {
      const exists = st.filter.categories.some((c) => c.toLowerCase() === cat.toLowerCase());
      const next = exists
        ? st.filter.categories.filter((c) => c.toLowerCase() !== cat.toLowerCase())
        : [...st.filter.categories, cat];
      st.setCategories(next);
      trackFilterApply(cat);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onMileageChange: (min: number | null, max: number | null) => {
      st.setMileage(min, max);
      bump();
    },
    onDistBucketChange: (bucket: DistanceBucket | null) => {
      st.setDistBucket(bucket);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onCharacterToggle: (char: RideCharacter) => {
      const exists = st.filter.characters.includes(char);
      const next = exists
        ? st.filter.characters.filter((c) => c !== char)
        : [...st.filter.characters, char];
      st.setCharacters(next);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onSurfaceChange: (surface: SurfaceFilter | null) => {
      st.setSurface(surface);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onTownChange: (town: string | null) => {
      st.setTown(town);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onSavedToggle: (savedOnly: boolean) => {
      st.setSavedOnly(savedOnly);
      bump();
    },
    onNearbyRoutesToggle: (visible: boolean) => {
      st.nearbyRoutesVisible = visible;
      bump();
    },
    onApplyBounds: () => {
      st.applyPendingBounds();
      bump();
    },
    onClearBounds: () => {
      st.clearBounds();
      bump();
    },
    onToggleViewportSync: () => {
      st.syncToViewport = !st.syncToViewport;
      bump();
    },
    onClearFilters: () => {
      setNearMeError(null);
      st.clearFilters();
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onLocateMe: () => mapRef.current?.locateUser(),
    onZipSubmit: handleZipSubmit,
    onRadiusChange: (radius: RadiusMi) => {
      st.setRadius(radius);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onClearOrigin: () => {
      setNearMeError(null);
      st.setOrigin(null, null, null);
      mapRef.current?.clearUserLocation();
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    onToggleNearMe: () => {
      st.setSortByNearMe(!st.sortByNearMe);
      bump();
    },
    onSortChange: (sort: 'title' | 'distance_ascending' | 'distance_descending') => {
      st.setSort(sort);
      bump();
    },
  };

  const handleToggleDeadZones = useCallback(
    (next?: boolean) => {
      const target = typeof next === 'boolean' ? next : !st.deadZonesLayerVisible;
      st.deadZonesLayerVisible = target;
      mapRef.current?.setDeadZonesLayer(target);
      if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
      bump();
    },
    [bump, isHero, st],
  );

  const renderPanelContent = (prefix: 'desktop' | 'mobile') => {
    if (st.selectedKey) {
      return (
        <Details
          detail={detail}
          loading={detailLoading}
          error={detailError}
          saved={st.savedKeys.has(objectKeyStr(st.selectedKey))}
          hasReturnRoute={st.returnRouteKey !== null}
          deadZonesVisible={st.deadZonesLayerVisible}
          onToggleDeadZones={handleToggleDeadZones}
          conditionsAlerts={conditionsAlerts}
          onBack={handleBack}
          onBackToRoute={() => {
            st.restoreBackToRoute();
            syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
            if (st.selectedKey) loadDetail(st.selectedKey);
            bump();
          }}
          onSelectPlace={handleSelectPlaceFromRoute}
          onFocusAlert={(lat, lon, id) => {
            setActiveAlertId(id);
            setMobileSnap('collapsed');
            mapRef.current?.focusCondition(lat, lon, id);
          }}
          onRetry={() => st.selectedKey && loadDetail(st.selectedKey)}
          onToggleSave={handleToggleSave}
        />
      );
    }
    if (st.panel === 'conditions') {
      return (
        <ConditionsPanel
          idPrefix={prefix}
          alerts={conditionsAlerts}
          catalog={index}
          status={conditionsStatus}
          filter={st.conditionsFilter}
          visibleOnMap={st.conditionsOverlayVisible}
          activeAlertId={activeAlertId}
          userLocation={st.userLocation}
          routeMetaById={routeMetaById}
          onFilterChange={(f) => {
            st.conditionsFilter = f;
            mapRef.current?.setConditions(st.conditionsOverlayVisible, f, false, false);
            bump();
          }}
          onToggleMapLayer={(visible) => {
            st.conditionsOverlayVisible = visible;
            if (visible) {
              setConditionsStatus((prev) => (prev.kind === 'ready' ? prev : { kind: 'loading' }));
            }
            mapRef.current?.setConditions(visible, st.conditionsFilter, false, visible);
            bump();
          }}
          onRetry={() => {
            setConditionsStatus({ kind: 'loading' });
            mapRef.current?.setConditions(true, st.conditionsFilter, true, true);
          }}
          onFocusAlert={(lat, lon, id) => {
            setActiveAlertId(id);
            setMobileSnap('collapsed');
            mapRef.current?.focusCondition(lat, lon, id);
          }}
          onSelectRoute={(routeId) => handleSelect({ kind: 'route', id: routeId })}
          onRequestLocation={() => mapRef.current?.locateUserForAlerts()}
        />
      );
    }
    if (st.panel === 'fuel') {
      return (
        <FuelPanel
          idPrefix={prefix}
          stops={fuelStops}
          loading={fuelLoading}
          error={fuelError}
          onFocusFuel={(lat, lon) => mapRef.current?.focusFuel(lat, lon)}
        />
      );
    }
    if (st.panel === 'repair') {
      return (
        <RepairPanel
          idPrefix={prefix}
          shops={repairShops}
          loading={repairLoading}
          error={repairError}
          onFocusRepair={(lat, lon) => mapRef.current?.focusRepair(lat, lon)}
        />
      );
    }
    return (
      <Results
        idPrefix={prefix}
        kind={st.filter.kind}
        loading={indexLoading}
        error={indexError}
        items={pageSummaries}
        totalCount={resultKeys.length}
        page={st.page}
        totalPages={st.totalPages(resultKeys.length)}
        selectedKey={st.selectedKey}
        savedKeys={st.savedKeys}
        unavailableKeys={unavailableKeys}
        userLocation={st.userLocation}
        savedOnly={st.filter.savedOnly}
        layerVisible={
          st.filter.kind === 'place' ? st.placesOverlayVisible : st.routesOverlayVisible
        }
        viewportSynced={st.syncToViewport && st.viewportBounds !== null && !st.filter.appliedBounds}
        catalogPlacesCount={catalogPlacesCount}
        routeAlertCounts={routeAlertCounts}
        onRetry={loadIndex}
        onSelect={handleSelect}
        onHover={(key) => mapRef.current?.setHoveredKey?.(key)}
        onEnableLayer={() => {
          if (st.filter.kind === 'place') {
            st.placesOverlayVisible = true;
          } else {
            st.routesOverlayVisible = true;
            mapRef.current?.setRoutesVisible(true);
          }
          if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
          bump();
        }}
        onDisableViewportSync={() => {
          st.syncToViewport = false;
          bump();
        }}
        onToggleSave={handleToggleSave}
        onClearFilters={() => {
          st.clearFilters();
          bump();
        }}
        onClearBounds={() => {
          st.clearBounds();
          bump();
        }}
        onBrowseRoutes={() => {
          st.setKind('route');
          bump();
        }}
        onDisableSavedOnly={() => {
          st.setSavedOnly(false);
          st.setKind('route');
          bump();
        }}
        onPageChange={(nextPage) => {
          st.page = nextPage;
          bump();
        }}
      />
    );
  };

  const mobileSheetStatus = detail
    ? detail.title
    : st.panel === 'conditions'
      ? `${conditionsAlerts.length} road alerts`
      : st.filter.kind === 'place'
        ? `${resultKeys.length} places`
        : `${resultKeys.length} routes`;

  const activeLayerCount = [
    st.routesOverlayVisible,
    st.placesOverlayVisible,
    st.conditionsOverlayVisible,
    st.hillCountryVisible,
    st.fuelLayerVisible,
    st.deadZonesLayerVisible,
    st.repairLayerVisible,
  ].filter(Boolean).length;

  const fullMapHref = buildMapHref({
    viewport: mapRef.current?.getCenterZoom?.() ?? null,
    tab: urlTabFromState(st),
    layers: buildLayerFlags(st),
    query: st.filter.query,
    zip: st.activeZip,
    near: !st.activeZip && st.sortByNearMe ? st.userLocation : null,
    radiusMi: st.filter.radiusMi,
    distBucket: st.filter.distBucket,
    characters: st.filter.characters,
    surface: st.filter.surface,
    placeCategories: st.filter.kind === 'place' ? st.filter.categories : [],
    town: st.filter.town,
    selection: st.selectedKey,
  });

  const layersControlJsx = (
    <div class="map-layers-control">
      <div class="map-layers-trigger-row">
        <button
          type="button"
          class={layersOpen ? 'btn-map-layers is-open' : 'btn-map-layers'}
          aria-expanded={layersOpen ? 'true' : 'false'}
          aria-controls="map-layers-popover"
          onClick={() => setLayersOpen((v) => !v)}
        >
          Layers ({activeLayerCount})
        </button>
        {!isHero && (
          <button
            type="button"
            class={st.deadZonesLayerVisible ? 'btn-map-nocell is-active' : 'btn-map-nocell'}
            aria-pressed={st.deadZonesLayerVisible ? 'true' : 'false'}
            title="Show FCC cellular dead zones along catalog routes"
            onClick={() => handleToggleDeadZones()}
          >
            <span aria-hidden="true">📵</span> No Cell
          </button>
        )}
        {isHero && (
          <a class="btn-open-full-map" href={fullMapHref}>
            Open the full map <span aria-hidden="true">↗</span>
          </a>
        )}
        {!isHero && st.viewportBounds && (
          <button
            type="button"
            class="btn-map-reset"
            onClick={() => mapRef.current?.fitBounds(flatToNestedBounds(st.viewportBounds!))}
          >
            Reset view
          </button>
        )}
      </div>
      {layersOpen && (
        <div
          id="map-layers-popover"
          class="map-layers-popover"
          role="group"
          aria-label="Map layers"
        >
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.routesOverlayVisible}
              onChange={() => {
                st.routesOverlayVisible = !st.routesOverlayVisible;
                mapRef.current?.setRoutesVisible(st.routesOverlayVisible);
                if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
                bump();
              }}
            />
            <span>Rides</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.placesOverlayVisible}
              onChange={() => {
                st.placesOverlayVisible = !st.placesOverlayVisible;
                if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
                bump();
              }}
            />
            <span>Stops</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.conditionsOverlayVisible}
              onChange={() => {
                st.conditionsOverlayVisible = !st.conditionsOverlayVisible;
                mapRef.current?.setConditions(
                  st.conditionsOverlayVisible,
                  st.conditionsFilter,
                  false,
                  st.conditionsOverlayVisible,
                );
                if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
                bump();
              }}
            />
            <span>{alertCount > 0 ? `Road Alerts (${alertCount})` : 'Road Alerts'}</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.hillCountryVisible}
              onChange={() => {
                st.hillCountryVisible = !st.hillCountryVisible;
                mapRef.current?.setHillCountry(st.hillCountryVisible);
                bump();
              }}
            />
            <span>Hill Country</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.fuelLayerVisible}
              onChange={() => {
                st.fuelLayerVisible = !st.fuelLayerVisible;
                mapRef.current?.setFuelLayer(st.fuelLayerVisible);
                if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
                bump();
              }}
            />
            <span>Fuel{layerErrors.fuel ? ' (failed)' : ''}</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.deadZonesLayerVisible}
              onChange={() => handleToggleDeadZones()}
            />
            <span>No Cell (FCC){layerErrors.dead_zones ? ' (failed)' : ''}</span>
          </label>
          <label class="layer-check-row">
            <input
              type="checkbox"
              checked={st.repairLayerVisible}
              onChange={() => {
                st.repairLayerVisible = !st.repairLayerVisible;
                mapRef.current?.setRepairLayer(st.repairLayerVisible);
                if (!isHero) syncUrlFromState(st, mapRef.current?.getCenterZoom?.() ?? null, false);
                bump();
              }}
            />
            <span>Repair{layerErrors.repair ? ' (failed)' : ''}</span>
          </label>
        </div>
      )}
    </div>
  );

  if (isHero) {
    return (
      <div class="hero-map-app" id="hero-map-app">
        <div id="map-canvas" class="map-canvas" />
        {layersControlJsx}
        {st.deadZonesLayerVisible && (
          <div class="nocell-legend-pill" role="region" aria-label="Cellular dead zones legend">
            <span class="nocell-legend-item">
              <span class="nocell-swatch is-noservice" aria-hidden="true" />
              No 4G/5G zone
            </span>
            <span class="nocell-legend-item">
              <span class="nocell-swatch is-weak" aria-hidden="true" />
              Weak / 1 carrier
            </span>
            <button
              type="button"
              class="btn-nocell-fit"
              onClick={() => mapRef.current?.fitDeadZones?.()}
            >
              Show zones
            </button>
            <a
              class="nocell-legend-src"
              href="https://broadbandmap.fcc.gov/location-summary/mobile"
              target="_blank"
              rel="noopener noreferrer"
            >
              FCC BDC ↗
            </a>
          </div>
        )}
        {Object.entries(layerErrors).length > 0 && (
          <div class="layer-error-stack" role="alert" aria-live="assertive">
            {(Object.entries(layerErrors) as [LazyLayerId, string][]).map(([layer, msg]) => (
              <div key={layer} class="layer-error-banner">
                <span class="warning-text">
                  Could not load {LAYER_LABELS[layer]} layer ({msg}).
                </span>
                <button type="button" class="btn-retry-layer" onClick={() => handleRetryLayer(layer)}>
                  Retry
                </button>
              </div>
            ))}
          </div>
        )}
        {st.selectedKey && (
          <aside class="hero-map-drawer" aria-label="Selected item details">
            <Details
              detail={detail}
              loading={detailLoading}
              error={detailError}
              saved={st.savedKeys.has(objectKeyStr(st.selectedKey))}
              hasReturnRoute={st.returnRouteKey !== null}
              deadZonesVisible={st.deadZonesLayerVisible}
              onToggleDeadZones={handleToggleDeadZones}
              conditionsAlerts={conditionsAlerts}
              onBack={handleBack}
              onBackToRoute={() => {
                st.restoreBackToRoute();
                if (st.selectedKey) loadDetail(st.selectedKey);
                bump();
              }}
              onRetry={() => st.selectedKey && loadDetail(st.selectedKey)}
              onToggleSave={() => st.selectedKey && handleToggleSave(st.selectedKey)}
              onSelectPlace={handleSelectPlaceFromRoute}
              onFocusAlert={(lat, lon, id) => {
                setActiveAlertId(id);
                mapRef.current?.focusCondition(lat, lon, id);
              }}
            />
          </aside>
        )}
      </div>
    );
  }

  return (
    <div class="app-layout is-full" id="app">
      <header class="site-header map-site-header">
        <div class="site-header-inner map-site-header-inner">
          <a href="/" class="brand-link">
            <span class="brand-mark" aria-hidden="true">
              RA
            </span>
            <span>Ride Atlas</span>
          </a>
          <div class="header-search-slot map-header-search">
            <SearchBox
              id="map-header-search"
              variant="header"
              placeholder="Search rides, 1431, towns, alerts…"
              onZipSubmit={(zip) => handleZipSubmit(zip, st.filter.radiusMi ?? 50)}
              onSelectItem={handleSearchSelectItem}
            />
          </div>
          <nav class="site-nav map-site-nav" aria-label="Main navigation">
            <a href="/map/" class="nav-link is-active" aria-current="page">
              Map
            </a>
            <a href="/routes/" class="nav-link">
              Rides
            </a>
            <a href="/places/" class="nav-link">
              Stops
            </a>
            <a href="/alerts/" class="nav-link">
              Road Alerts
            </a>
            <a href="/blog/" class="nav-link">
              Blog
            </a>
            <a href="/links/" class="nav-link">
              Links
            </a>
          </nav>
          <div class="header-account-slot">
            <AccountHeaderControl />
          </div>
          <button
            type="button"
            class="btn-mobile-menu"
            aria-label={mobileNavOpen ? 'Close menu' : 'Open menu'}
            aria-expanded={mobileNavOpen ? 'true' : 'false'}
            aria-controls="map-mobile-nav-drawer"
            onClick={() => setMobileNavOpen((v) => !v)}
          >
            Menu
          </button>
        </div>
        {mobileNavOpen && (
          <nav
            id="map-mobile-nav-drawer"
            class="mobile-nav-drawer"
            aria-label="Mobile navigation"
          >
            <a href="/map/" class="mobile-nav-link is-active" aria-current="page">
              Map
            </a>
            <a href="/routes/" class="mobile-nav-link">
              Rides
            </a>
            <a href="/places/" class="mobile-nav-link">
              Stops
            </a>
            <a href="/alerts/" class="mobile-nav-link">
              Road Alerts
            </a>
            <a href="/blog/" class="mobile-nav-link">
              Blog
            </a>
            <a href="/links/" class="mobile-nav-link">
              Links
            </a>
          </nav>
        )}
      </header>
      <div class="app-body">
        <aside class="sidebar" aria-label="Catalog Navigation">
          <Controls idPrefix="desktop" {...sharedControlsProps} />
          {renderPanelContent('desktop')}
          <footer class="sidebar-footer">
            <div class="sidebar-footer-links">
              <a href="/about/">About</a>
              <a href="/how-to-use-gpx/">How to use GPX</a>
              <a href="/links/">Rider Links</a>
              <a href="/sources/">Data Sources</a>
              <a
                class="project-report-bug-link"
                href="https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues/new"
                target="_blank"
                rel="noopener noreferrer"
                onClick={(e) => {
                  if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
                  if (!getEngagementSnapshot().reportsEnabled) return;
                  e.preventDefault();
                  openReportDialog({
                    kind:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.key.kind
                        : 'general',
                    id:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.key.id
                        : undefined,
                    title:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.title
                        : undefined,
                    pagePath: window.location.pathname + window.location.search,
                  });
                }}
              >
                Report bug <span aria-hidden="true">↗</span>
              </a>
              <a
                class="project-github-link"
                href="https://github.com/vfedoroff/central-texas-motocycle-routes-map"
                target="_blank"
                rel="noopener noreferrer"
                aria-label="GitHub"
              >
                GitHub <span aria-hidden="true">↗</span>
              </a>
            </div>
            <button
              type="button"
              class="btn-privacy-settings"
              onClick={() => setPrivacyOpen(true)}
            >
              Privacy &amp; Analytics
            </button>
          </footer>
        </aside>

        <main class="map-container" id="map-root">
          <div id="map-canvas" class="map-canvas" />
          {layersControlJsx}
          {st.deadZonesLayerVisible && (
            <div class="nocell-legend-pill" role="region" aria-label="Cellular dead zones legend">
              <span class="nocell-legend-item">
                <span class="nocell-swatch is-noservice" aria-hidden="true" />
                No 4G/5G zone
              </span>
              <span class="nocell-legend-item">
                <span class="nocell-swatch is-weak" aria-hidden="true" />
                Weak / 1 carrier
              </span>
              <button
                type="button"
                class="btn-nocell-fit"
                onClick={() => mapRef.current?.fitDeadZones?.()}
              >
                Show zones
              </button>
              <a
                class="nocell-legend-src"
                href="https://broadbandmap.fcc.gov/location-summary/mobile"
                target="_blank"
                rel="noopener noreferrer"
              >
                FCC BDC ↗
              </a>
            </div>
          )}

          {Object.entries(layerErrors).length > 0 && (
            <div class="layer-error-stack" role="alert" aria-live="assertive">
              {(Object.entries(layerErrors) as [LazyLayerId, string][]).map(([layer, msg]) => (
                <div key={layer} class="layer-error-banner">
                  <span class="warning-text">
                    Could not load {LAYER_LABELS[layer]} layer ({msg}).
                  </span>
                  <div class="layer-error-actions">
                    <button
                      type="button"
                      class="btn-retry-layer"
                      onClick={() => handleRetryLayer(layer)}
                    >
                      Retry
                    </button>
                    <button
                      type="button"
                      class="btn-dismiss-layer-error"
                      aria-label={`Dismiss ${LAYER_LABELS[layer]} error`}
                      onClick={() =>
                        setLayerErrors((prev) => {
                          const next = { ...prev };
                          delete next[layer];
                          return next;
                        })
                      }
                    >
                      Dismiss
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}

          {geometryWarning && (
            <div class="geometry-warning-banner" role="alert">
              <span class="warning-text">Failed to load geometry</span>
              <button
                type="button"
                class="btn-retry-geometry"
                onClick={handleRetryGeometry}
              >
                Retry
              </button>
            </div>
          )}

          {roadsLimitExceeded && (
            <div class="roads-limit-notice" role="status">
              <span>Showing 200 roads; zoom in for more</span>
            </div>
          )}
        </main>

        <section
          class={`bottom-panel snap-${mobileSnap}`}
          aria-label="Mobile Catalog Panel"
        >
          <div class="panel-header">
            <div class="panel-handle" aria-hidden="true" />
            <div class="panel-snap-controls">
              <span class="mobile-sheet-status">{mobileSheetStatus}</span>
              <button
                type="button"
                class="snap-btn btn-toggle-view"
                aria-expanded={mobileSnap === 'collapsed' ? 'false' : 'true'}
                onClick={() => {
                  setMobileSnap((cur) => (cur === 'collapsed' ? 'half' : 'collapsed'));
                }}
              >
                {mobileSnap === 'collapsed' ? 'Browse list ↑' : 'Show map ↓'}
              </button>
            </div>
          </div>
          <div class="panel-content">
            <Controls
              idPrefix="mobile"
              compact
              onExpand={() => setMobileSnap('half')}
              {...sharedControlsProps}
            />
            {renderPanelContent('mobile')}
            <footer class="mobile-panel-footer">
              <a
                class="project-report-bug-link"
                href="https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues/new"
                target="_blank"
                rel="noopener noreferrer"
                onClick={(e) => {
                  if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
                  if (!getEngagementSnapshot().reportsEnabled) return;
                  e.preventDefault();
                  openReportDialog({
                    kind:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.key.kind
                        : 'general',
                    id:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.key.id
                        : undefined,
                    title:
                      detail?.key.kind === 'route' || detail?.key.kind === 'place'
                        ? detail.title
                        : undefined,
                    pagePath: window.location.pathname + window.location.search,
                  });
                }}
              >
                Report bug <span aria-hidden="true">↗</span>
              </a>
              <button
                type="button"
                class="btn-privacy-settings btn-mobile-privacy"
                onClick={() => setPrivacyOpen(true)}
              >
                Privacy &amp; Analytics
              </button>
              <a
                class="project-github-link"
                href="https://github.com/vfedoroff/central-texas-motocycle-routes-map"
                target="_blank"
                rel="noopener noreferrer"
              >
                GitHub <span aria-hidden="true">↗</span>
              </a>
            </footer>
          </div>
        </section>
      </div>

      <PrivacyModal
        open={privacyOpen}
        consent={consent}
        onClose={() => setPrivacyOpen(false)}
        onSetConsent={handleSetConsent}
      />
    </div>
  );
}
