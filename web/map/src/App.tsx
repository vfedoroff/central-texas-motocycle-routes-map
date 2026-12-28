import { useCallback, useEffect, useMemo, useRef, useState } from 'preact/hooks';
import {
  type ConsentStatus,
  type JsMapAdapter,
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
import { ConsentBanner, PrivacyModal } from './components/PrivacyModal';
import { type RepairDirectoryItem, RepairPanel, parseRepairGeoJson } from './components/RepairPanel';
import { Results } from './components/Results';
import { routeAlertSummaryMap } from './conditions';
import {
  LoaderState,
  MAX_ATTACHED_LAYERS,
  distanceToViewportCenterSq,
  sortAndCapCandidates,
} from './loader';
import { filterSummariesForOverview, routeNearPlaces } from './search';
import { CatalogState, type PanelSection } from './state';
import {
  type CatalogIndex,
  type ObjectDetail,
  type ObjectKey,
  type RoadCondition,
  objectKeyStr,
} from './types';

function parseUrlSelection(): ObjectKey | null {
  const params = new URLSearchParams(window.location.search);
  const kind = params.get('kind');
  const id = params.get('id');
  if ((kind === 'route' || kind === 'place' || kind === 'road') && id) {
    return { kind, id };
  }
  return null;
}

function parseUrlPanel(): PanelSection | null {
  const tab = new URLSearchParams(window.location.search).get('tab');
  if (tab === 'alerts' || tab === 'conditions') return 'conditions';
  if (tab === 'fuel') return 'fuel';
  if (tab === 'repair') return 'repair';
  return null;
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

function syncUrl(selection: ObjectKey | null, panel: PanelSection): void {
  const url = new URL(window.location.href);
  if (selection) {
    url.searchParams.set('kind', selection.kind);
    url.searchParams.set('id', selection.id);
    url.searchParams.delete('tab');
  } else {
    url.searchParams.delete('kind');
    url.searchParams.delete('id');
    if (panel === 'conditions') url.searchParams.set('tab', 'alerts');
    else if (panel === 'fuel') url.searchParams.set('tab', 'fuel');
    else if (panel === 'repair') url.searchParams.set('tab', 'repair');
    else url.searchParams.delete('tab');
  }
  window.history.pushState(null, '', url.toString());
}

export function App() {
  const stateRef = useRef(new CatalogState());
  const loaderRef = useRef(new LoaderState());
  const mapRef = useRef<JsMapAdapter | null>(null);
  const detailReqIdRef = useRef(0);
  const lastSelectedKeyRef = useRef<ObjectKey | null>(null);
  const [, setTick] = useState(0);
  const bump = useCallback(() => setTick((t) => t + 1), []);

  const [index, setIndex] = useState<CatalogIndex | null>(null);
  const [indexLoading, setIndexLoading] = useState(true);
  const [indexError, setIndexError] = useState<string | null>(null);
  const [detail, setDetail] = useState<ObjectDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [mobileSnap, setMobileSnap] = useState<'collapsed' | 'half' | 'expanded'>('half');
  const [consent, setConsent] = useState<ConsentStatus>('unset');
  const [privacyOpen, setPrivacyOpen] = useState(false);
  const [layersOpen, setLayersOpen] = useState(false);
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
        }
        if (data.geometry_url && mapRef.current) {
          fetch(data.geometry_url)
            .then((r) => (r.ok ? r.json() : null))
            .then((feat) => {
              if (reqId !== detailReqIdRef.current) return;
              if (feat && mapRef.current) {
                mapRef.current.setSelection(key, feat);
                if (data.bounds) mapRef.current.fitBounds(flatToNestedBounds(data.bounds));
                else mapRef.current.reframeSelection();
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
  }, []);

  const handleSelect = useCallback(
    (key: ObjectKey) => {
      lastSelectedKeyRef.current = key;
      stateRef.current.selectWithPriorContext(key);
      syncUrl(key, stateRef.current.panel);
      trackObjectOpen(key.kind, key.id);
      setMobileSnap('half');
      bump();
      loadDetail(key);
    },
    [bump, loadDetail],
  );

  const handleSelectPlaceFromRoute = useCallback(
    (placeKey: ObjectKey) => {
      const fromRoute = stateRef.current.selectedKey;
      if (fromRoute && fromRoute.kind === 'route') {
        stateRef.current.selectPlaceFromRoute(placeKey, fromRoute);
      } else {
        stateRef.current.selectWithPriorContext(placeKey);
      }
      syncUrl(placeKey, stateRef.current.panel);
      trackObjectOpen(placeKey.kind, placeKey.id);
      bump();
      loadDetail(placeKey);
    },
    [bump, loadDetail],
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

    const initialPanel = parseUrlPanel();
    if (initialPanel) {
      stateRef.current.panel = initialPanel;
      if (initialPanel === 'conditions') stateRef.current.conditionsOverlayVisible = true;
      if (initialPanel === 'fuel') stateRef.current.fuelLayerVisible = true;
      if (initialPanel === 'repair') stateRef.current.repairLayerVisible = true;
    }
    const initialSel = parseUrlSelection();
    if (initialSel) {
      lastSelectedKeyRef.current = initialSel;
      stateRef.current.selectKey(initialSel);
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
          if (!initial) stateRef.current.setPendingBounds(flat);
          bump();
        },
        onUserLocation: (lat, lon) => {
          stateRef.current.setUserLocation([lon, lat]);
          stateRef.current.setSortByNearMe(true);
          bump();
        },
        onPassiveUserLocation: (lat, lon) => {
          stateRef.current.setUserLocation([lon, lat]);
          bump();
        },
        onLocationError: () => {},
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
      });
      mapRef.current = adapter;
      if (stateRef.current.panel === 'conditions') {
        setConditionsStatus({ kind: 'loading' });
        adapter.setConditions(true, stateRef.current.conditionsFilter, false, true);
        adapter.probeGrantedLocation();
      } else if (stateRef.current.panel === 'fuel') {
        adapter.setFuelLayer(true);
        ensureFuelLoaded();
      } else if (stateRef.current.panel === 'repair') {
        adapter.setRepairLayer(true);
        ensureRepairLoaded();
      }
      return () => {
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
    const onPopState = () => {
      const sel = parseUrlSelection();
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
  }, [bump]);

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
          const res = await fetch(r.overview_url!);
          if (!res.ok) return null;
          const feat = (await res.json()) as {
            properties?: Record<string, unknown>;
            geometry?: { type?: string; coordinates?: [number, number][] };
          };
          const coords = feat.geometry?.coordinates;
          if (!Array.isArray(coords) || !routeNearPlaces(coords, placePoints)) return null;
          feat.properties = { ...(feat.properties ?? {}), color: r.color ?? '#2563eb' };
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
    if (!map) return;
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
  }, [index, st, pumpLoader]);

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

  const resultKeys = useMemo(
    () => (index ? st.currentResults(index) : []),
    [index, st.filterGeneration, st.savedKeys.size, st.sort, st.sortByNearMe],
  );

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

  const handlePanelChange = (next: PanelSection) => {
    st.panel = next;
    if (next === 'conditions') {
      st.conditionsOverlayVisible = true;
      setConditionsStatus({ kind: 'loading' });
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
    syncUrl(null, next);
    bump();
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
    syncUrl(null, st.panel);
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

  const startTownOptions = useMemo(() => {
    if (!index) return [];
    const towns = new Set<string>();
    for (const o of index.objects) {
      if (o.key.kind === 'route' && o.start_town?.trim()) {
        towns.add(o.start_town.trim());
      }
    }
    return Array.from(towns).sort((a, b) => a.localeCompare(b));
  }, [index]);

  const sharedControlsProps = {
    panel: st.panel,
    kind: st.filter.kind,
    query: st.filter.query,
    categories: st.filter.categories,
    minDistance: st.filter.minDistanceMi,
    maxDistance: st.filter.maxDistanceMi,
    startTown: st.filter.startTown,
    startTownOptions,
    savedOnly: st.filter.savedOnly,
    nearbyRoutes: st.nearbyRoutesVisible,
    hasPendingBounds: st.pendingBounds !== null,
    hasAppliedBounds: st.filter.appliedBounds !== null,
    isNearMe: st.sortByNearMe,
    hasUserLocation: st.userLocation !== null,
    sort: st.sort,
    onPanelChange: handlePanelChange,
    onKindChange: (kind: 'route' | 'place' | 'road') => {
      st.setKind(kind);
      bump();
    },
    onQueryChange: (q: string) => {
      st.setQuery(q);
      bump();
    },
    onCategoryToggle: (cat: string) => {
      const exists = st.filter.categories.some((c) => c.toLowerCase() === cat.toLowerCase());
      const next = exists
        ? st.filter.categories.filter((c) => c.toLowerCase() !== cat.toLowerCase())
        : [...st.filter.categories, cat];
      st.setCategories(next);
      trackFilterApply(cat);
      bump();
    },
    onMileageChange: (min: number | null, max: number | null) => {
      st.setMileage(min, max);
      bump();
    },
    onStartTownChange: (town: string | null) => {
      st.setStartTown(town);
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
    onClearFilters: () => {
      st.clearFilters();
      bump();
    },
    onLocateMe: () => mapRef.current?.locateUser(),
    onToggleNearMe: () => {
      st.setSortByNearMe(!st.sortByNearMe);
      bump();
    },
    onSortChange: (sort: 'title' | 'distance_ascending' | 'distance_descending') => {
      st.setSort(sort);
      bump();
    },
  };

  const renderPanelContent = (prefix: 'desktop' | 'mobile') => {
    if (st.selectedKey) {
      return (
        <Details
          detail={detail}
          loading={detailLoading}
          error={detailError}
          saved={st.savedKeys.has(objectKeyStr(st.selectedKey))}
          hasReturnRoute={st.returnRouteKey !== null}
          conditionsAlerts={conditionsAlerts}
          onBack={handleBack}
          onBackToRoute={() => {
            st.restoreBackToRoute();
            syncUrl(st.selectedKey, st.panel);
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
            if (visible) setConditionsStatus({ kind: 'loading' });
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
        catalogPlacesCount={catalogPlacesCount}
        routeAlertCounts={routeAlertCounts}
        onRetry={loadIndex}
        onSelect={handleSelect}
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

  return (
    <div class="app-layout" id="app">
      <header class="site-header map-site-header">
        <div class="site-header-inner map-site-header-inner">
          <a href="/" class="brand-link">
            <span class="brand-mark" aria-hidden="true">
              RA
            </span>
            <span>Ride Atlas</span>
          </a>
          <nav class="site-nav map-site-nav" aria-label="Main navigation">
            <a href="/" class="nav-link">
              Home
            </a>
            <a href="/routes/" class="nav-link">
              Routes
            </a>
            <a href="/places/" class="nav-link">
              Places
            </a>
            <a href="/alerts/" class="nav-link">
              Alerts
            </a>
            <a href="/blog/" class="nav-link">
              Blog
            </a>
            <a href="/about/" class="nav-link">
              About
            </a>
            <a href="/map/" class="nav-cta is-active" aria-current="page">
              Explore Map
            </a>
          </nav>
        </div>
      </header>
      <div class="app-body">
        <aside class="sidebar" aria-label="Catalog Navigation">
          <Controls idPrefix="desktop" {...sharedControlsProps} />
          {renderPanelContent('desktop')}
          <footer class="sidebar-footer">
            <div class="sidebar-footer-links">
              <a
                class="project-report-bug-link"
                href="https://github.com/vfedoroff/central-texas-motocycle-routes-map/issues/new"
                target="_blank"
                rel="noopener noreferrer"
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
              {st.viewportBounds && (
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
                      bump();
                    }}
                  />
                  <span>Routes</span>
                </label>
                <label class="layer-check-row">
                  <input
                    type="checkbox"
                    checked={st.placesOverlayVisible || st.filter.kind === 'place'}
                    disabled={st.filter.kind === 'place'}
                    onChange={() => {
                      st.placesOverlayVisible = !st.placesOverlayVisible;
                      bump();
                    }}
                  />
                  <span>Stops &amp; Places</span>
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
                      bump();
                    }}
                  />
                  <span>Fuel</span>
                </label>
                <label class="layer-check-row">
                  <input
                    type="checkbox"
                    checked={st.deadZonesLayerVisible}
                    onChange={() => {
                      st.deadZonesLayerVisible = !st.deadZonesLayerVisible;
                      mapRef.current?.setDeadZonesLayer(st.deadZonesLayerVisible);
                      bump();
                    }}
                  />
                  <span>No Cell (FCC)</span>
                </label>
                <label class="layer-check-row">
                  <input
                    type="checkbox"
                    checked={st.repairLayerVisible}
                    onChange={() => {
                      st.repairLayerVisible = !st.repairLayerVisible;
                      mapRef.current?.setRepairLayer(st.repairLayerVisible);
                      bump();
                    }}
                  />
                  <span>Repair</span>
                </label>
              </div>
            )}
          </div>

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

      <ConsentBanner consent={consent} onSetConsent={handleSetConsent} />

      <PrivacyModal
        open={privacyOpen}
        consent={consent}
        onClose={() => setPrivacyOpen(false)}
        onSetConsent={handleSetConsent}
      />
    </div>
  );
}
