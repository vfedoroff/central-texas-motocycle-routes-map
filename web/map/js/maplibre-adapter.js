(function () {
  'use strict';

  // Preload MapLibre GL JS ESM bundle from local /app/maplibre/
  let maplibrePromise = null;
  function loadMapLibre() {
    if (window.maplibregl) return Promise.resolve(window.maplibregl);
    if (!maplibrePromise) {
      maplibrePromise = import('/app/maplibre/maplibre-gl.mjs').then(function (ml) {
        if (typeof ml.setWorkerUrl === 'function') {
          ml.setWorkerUrl('/app/maplibre/maplibre-gl-worker.mjs');
        }
        window.maplibregl = ml;
        return ml;
      });
    }
    return maplibrePromise;
  }
  loadMapLibre().catch(function () {});

  const DEFAULT_OVERVIEW_BOUNDS = [
    [-100.2055, 29.6695],
    [-96.5996, 30.9865]
  ];

  let statesManifest = null;
  let statesManifestPromise = null;
  let dynamicOverlayLayerIds = [];

  function resolveLiveSourceUrl(manifest) {
    if (manifest && Array.isArray(manifest.states) && manifest.states.length > 0) {
      const st = manifest.states[0];
      if (st && Array.isArray(st.jurisdictions)) {
        const sj = st.jurisdictions.find(function (j) {
          return j && j.level === "state" && Array.isArray(j.links) && j.links.length > 0 && j.links[0].url;
        });
        if (sj) return sj.links[0].url;
      }
    }
    return "https://drivetexas.org";
  }

  function loadStatesManifest() {
    if (statesManifest) return Promise.resolve(statesManifest);
    if (!statesManifestPromise) {
      statesManifestPromise = fetch("/data/states.json")
        .then(function (r) { return r.ok ? r.json() : null; })
        .then(function (d) {
          if (d && Array.isArray(d.states)) {
            statesManifest = d;
            return d;
          }
          return null;
        })
        .catch(function () { return null; });
    }
    return statesManifestPromise;
  }
  loadStatesManifest().catch(function () {});

  function keyToString(key) {
    if (!key) return '';
    return key.kind + ':' + key.id;
  }

  function maplibreBoundsToGeoJson(bounds) {
    const sw = bounds.getSouthWest();
    const ne = bounds.getNorthEast();
    return [
      [sw.lng, sw.lat],
      [ne.lng, ne.lat]
    ];
  }

  function emptyFC() {
    return { type: 'FeatureCollection', features: [] };
  }

  function fetchJsonWithTimeout(url, timeoutMs, extraOpts) {
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    const timer = controller ? setTimeout(function () { controller.abort(); }, timeoutMs) : null;
    const fetchOpts = (extraOpts && typeof extraOpts === 'object') ? Object.assign({}, extraOpts) : {};
    if (controller) fetchOpts.signal = controller.signal;
    return fetch(url, Object.keys(fetchOpts).length ? fetchOpts : undefined)
      .then(function (resp) {
        if (!resp.ok) throw new Error('Service returned HTTP ' + resp.status);
        return resp.json();
      })
      .finally(function () {
        if (timer) clearTimeout(timer);
      });
  }

  const OPENFREEMAP_STYLE_URL = 'https://tiles.openfreemap.org/styles/positron';
  const OPENFREEMAP_ATTRIBUTION = '<a href="https://openfreemap.org" target="_blank" rel="noopener">OpenFreeMap</a> &copy; <a href="https://www.openmaptiles.org/" target="_blank" rel="noopener">OpenMapTiles</a> &copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors';
  let openFreeMapStylePromise = null;
  function getOpenFreeMapStyle() {
    if (!openFreeMapStylePromise) {
      openFreeMapStylePromise = fetchJsonWithTimeout(OPENFREEMAP_STYLE_URL, 6000);
    }
    return openFreeMapStylePromise;
  }

  const DEFAULT_BASEMAP = 'Atlas';
  const BASEMAPS = [
    {
      id: 'Atlas',
      label: 'Atlas (Clean)',
      vector: true
    },
    {
      id: 'Streets',
      label: 'Streets',
      tiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/World_Street_Map/MapServer/tile/{z}/{y}/{x}'],
      attribution: 'Esri | &copy; OpenStreetMap contributors',
      maxzoom: 19,
      paint: { 'raster-saturation': -0.55, 'raster-contrast': -0.08, 'raster-brightness-min': 0.05 }
    },
    {
      id: 'Topographic',
      label: 'Topographic',
      tiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/World_Topo_Map/MapServer/tile/{z}/{y}/{x}'],
      attribution: 'Esri, USGS | &copy; OpenStreetMap contributors',
      maxzoom: 19,
      paint: { 'raster-saturation': -0.45, 'raster-contrast': -0.05 }
    },
    {
      id: 'Dark',
      label: 'Dark',
      tiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Base/MapServer/tile/{z}/{y}/{x}'],
      referenceTiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/Canvas/World_Dark_Gray_Reference/MapServer/tile/{z}/{y}/{x}'],
      attribution: 'Esri, HERE, Garmin | &copy; OpenStreetMap contributors',
      maxzoom: 16
    },
    {
      id: 'Satellite',
      label: 'Satellite',
      tiles: ['https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}'],
      attribution: 'Esri, Maxar, Earthstar Geographics',
      maxzoom: 18,
      paint: { 'raster-saturation': -0.15, 'raster-brightness-max': 0.92 }
    },
    {
      id: 'OpenStreetMap',
      label: 'OpenStreetMap',
      tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'],
      attribution: '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
      maxzoom: 19,
      paint: { 'raster-saturation': -0.55, 'raster-contrast': -0.08, 'raster-brightness-min': 0.05 }
    }
  ];

  const OVERVIEW_WIDTH_NORMAL = [
    'interpolate', ['linear'], ['zoom'],
    6, ['case', ['boolean', ['feature-state', 'hover'], false], 5.2, 2.6],
    11, ['case', ['boolean', ['feature-state', 'hover'], false], 7.0, 4.0]
  ];
  const OVERVIEW_CASING_WIDTH_NORMAL = [
    'interpolate', ['linear'], ['zoom'],
    6, ['case', ['boolean', ['feature-state', 'hover'], false], 8.2, 4.8],
    11, ['case', ['boolean', ['feature-state', 'hover'], false], 10.5, 6.8]
  ];

  function buildOverviewWidthAlert(ids) {
    return [
      'interpolate', ['linear'], ['zoom'],
      6, ['case', ['boolean', ['feature-state', 'hover'], false], 5.5, ['in', ['get', '_keyId'], ['literal', ids]], 4.5, 2.5],
      11, ['case', ['boolean', ['feature-state', 'hover'], false], 7.5, ['in', ['get', '_keyId'], ['literal', ids]], 6.0, 3.8]
    ];
  }

  function buildOverviewCasingWidthAlert(ids) {
    return [
      'interpolate', ['linear'], ['zoom'],
      6, ['case', ['boolean', ['feature-state', 'hover'], false], 8.5, ['in', ['get', '_keyId'], ['literal', ids]], 7.2, 4.6],
      11, ['case', ['boolean', ['feature-state', 'hover'], false], 11.0, ['in', ['get', '_keyId'], ['literal', ids]], 9.2, 6.4]
    ];
  }

  function tuneOfmLayer(layer, visible) {
    const out = JSON.parse(JSON.stringify(layer));
    const origId = out.id;
    out.id = 'ofm-' + origId;
    if (out.source) {
      out.source = 'ofm-' + out.source;
    }
    out.layout = Object.assign({}, out.layout || {}, {
      visibility: visible ? 'visible' : 'none'
    });
    const paint = Object.assign({}, out.paint || {});
    if (origId === 'background') {
      paint['background-color'] = '#f3f4f1';
    } else if (origId === 'park') {
      paint['fill-color'] = '#e6eae4';
    } else if (origId === 'landcover_wood') {
      paint['fill-color'] = '#dfe5dd';
    } else if (origId === 'landuse_residential') {
      paint['fill-color'] = '#ebece8';
    } else if (origId === 'water') {
      paint['fill-color'] = '#d2dfe6';
    } else if (origId === 'waterway') {
      paint['line-color'] = '#c4d5df';
    } else if (origId === 'building') {
      paint['fill-color'] = '#e5e7eb';
    } else if (
      origId === 'highway_motorway_casing' ||
      origId === 'highway_major_casing' ||
      origId === 'highway_motorway_bridge_casing'
    ) {
      paint['line-color'] = '#cbd2d9';
    } else if (
      origId === 'highway_motorway_inner' ||
      origId === 'highway_major_inner' ||
      origId === 'highway_motorway_bridge_inner'
    ) {
      paint['line-color'] = '#ffffff';
    } else if (origId === 'highway_major_subtle') {
      paint['line-color'] = '#d0d5dd';
    } else if (origId === 'highway_minor') {
      paint['line-color'] = '#d8dde3';
    }
    if (out.type === 'symbol' && paint['text-color']) {
      paint['text-halo-color'] = '#ffffff';
      paint['text-halo-width'] = 1.6;
      if (
        origId === 'label_town' ||
        origId === 'label_village' ||
        origId === 'label_city' ||
        origId === 'label_city_capital'
      ) {
        paint['text-color'] = '#1e293b';
      }
    }
    out.paint = paint;
    return out;
  }

  function buildInitialStyle() {
    const sources = {};
    const layers = [
      {
        id: 'atlas-bg',
        type: 'background',
        paint: { 'background-color': '#f3f4f1' }
      }
    ];
    BASEMAPS.forEach(function (bm) {
      if (bm.vector) return;
      sources['bm-' + bm.id] = {
        type: 'raster',
        tiles: bm.tiles,
        tileSize: 256,
        maxzoom: bm.maxzoom,
        attribution: bm.attribution
      };
      const layerDef = {
        id: 'basemap-' + bm.id,
        type: 'raster',
        source: 'bm-' + bm.id,
        layout: {
          visibility: bm.id === DEFAULT_BASEMAP ? 'visible' : 'none'
        }
      };
      if (bm.paint) {
        layerDef.paint = Object.assign({}, bm.paint);
      }
      layers.push(layerDef);
      if (bm.referenceTiles) {
        sources['bm-' + bm.id + '-ref'] = {
          type: 'raster',
          tiles: bm.referenceTiles,
          tileSize: 256,
          maxzoom: bm.maxzoom
        };
        layers.push({
          id: 'basemap-' + bm.id + '-ref',
          type: 'raster',
          source: 'bm-' + bm.id + '-ref',
          layout: {
            visibility: bm.id === DEFAULT_BASEMAP ? 'visible' : 'none'
          }
        });
      }
    });
    return {
      version: 8,
      sources: sources,
      layers: layers
    };
  }

  window.createMap = function (containerOrId, config) {
    const container = typeof containerOrId === 'string'
      ? document.getElementById(containerOrId)
      : containerOrId;
    if (!container) {
      throw new Error('Map container element not found: ' + containerOrId);
    }
    config = config || {};
    const isHeroMap = Boolean(
      container.id === 'hero-map-root' ||
      (container.closest && container.closest('#hero-map-root, .hero-map-root'))
    );

    let destroyed = false;
    let map = null;
    let mapReady = false;
    let initializing = false;
    let activeBasemap = DEFAULT_BASEMAP;
    let ofmUnderlayLayerIds = [];
    let ofmLabelLayerIds = [];
    let ofmLoaded = false;
    let ofmFailed = false;
    let hillCountryVisible = false;
    let radarVisible = false;
    let radarTileUrl = null;
    let radarTimer = null;

    // State caches (so calls before map load or before module ready never get lost)
    const overviewMap = new Map(); // kStr -> { key, feature, color }
    let overviewSyncScheduled = false;
    let placesList = [];
    let selectionState = null; // { key, feature }
    let userLocationState = null; // { lat, lon, accuracy }
    let locationProbeInFlight = false;
    let pendingFitBounds = null;
    let lastOverviewBounds = config.initialBounds || DEFAULT_OVERVIEW_BOUNDS;
    let userPannedOverview = false;
    let lastSelectionBounds = null;
    let userPannedSelection = false;
    let isProgrammaticMove = false;
    let hoveredOverviewId = null;

    // HTML markers
    let placeMarkers = [];
    let conditionEntries = [];
    let activeConditionPopup = null;
    let activeConditionEntry = null;
    let pendingFocusCondition = null;
    let startMarker = null;
    let userLocationMarker = null;
    let activePopup = null;
    let hoverPopup = null;
    let keyEl = null;
    let keyTextEl = null;
    let pendingLegendText = 'Routes · Click a line or card to inspect';

    // Road conditions state
    let conditionsFeatures = null;
    let conditionsAlerts = null;
    let conditionsEtag = null;
    let conditionsFetchedAt = 0;
    let conditionsUpdatedLabel = null;
    let conditionsLastError = null;
    let conditionsVisible = false;
    let conditionsWanted = false;
    let conditionsFilter = 'all';
    let conditionsFetchInFlight = false;
    let conditionsTimer = null;
    let conditionsDataVersion = 0;
    let lastSyncedConditionsKey = null;
    let routeMetaById = Object.create(null);
    let routeIndexList = [];
    let routeIndexVersion = 0;
    let activeAlertRouteIds = [];
    let lastPublishedConditionsSig = null;

    const ROUTE_ALERT_BOUNDS_PAD_DEG = 0.03;

    const CONDITIONS_URL = 'https://services.arcgis.com/KTcxiTD9dsQw4r7Z/arcgis/rest/services/HCRS_CC/FeatureServer/1/query';
    const CONDITIONS_CACHE_KEY = 'ride_atlas_conditions_cache_v1';
    const CONDITIONS_COOLDOWN_KEY = 'ride_atlas_conditions_api_cooldown_v1';
    const CONDITIONS_CACHE_TTL_MS = 15 * 60 * 1000;
    const CONDITIONS_STALE_MAX_MS = 24 * 60 * 60 * 1000;
    const CONDITIONS_RETRY_MIN_INTERVAL_MS = 10 * 1000;
    const CONDITION_NAMES = { C: 'Construction', Z: 'Road closed', D: 'Damage', F: 'Flooding', A: 'Accident', O: 'Other' };
    const CONDITION_COLORS = { C: '#e67e22', Z: '#c0392b', D: '#b7950b', F: '#2471a3' };

    function stripHtml(raw) {
      if (!raw) return '';
      const text = String(raw);
      try {
        const doc = new DOMParser().parseFromString(text, 'text/html');
        return (doc.body && doc.body.textContent ? doc.body.textContent : '')
          .replace(/\s+/g, ' ')
          .trim();
      } catch (_e) {
        return text.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim();
      }
    }

    function prettifyRoute(raw) {
      if (!raw) return 'Texas highway';
      return String(raw).trim().replace(/^([A-Z]{1,4})0+(\d+)/, '$1 $2');
    }

    function getApiBaseUrl() {
      if (window.__CATALOG_CONFIG__ && typeof window.__CATALOG_CONFIG__.api_base_url === 'string') {
        const trimmed = window.__CATALOG_CONFIG__.api_base_url.trim();
        if (trimmed) return trimmed.replace(/\/+$/, '');
      }
      const elem = document.getElementById('catalog-config');
      if (elem && elem.textContent) {
        try {
          const parsed = JSON.parse(elem.textContent);
          if (parsed && typeof parsed.api_base_url === 'string') {
            const trimmed = parsed.api_base_url.trim();
            if (trimmed) return trimmed.replace(/\/+$/, '');
          }
        } catch (_e) { /* ignore malformed inline config */ }
      }
      return null;
    }

    function getAdvisoriesVersion() {
      if (window.__CATALOG_CONFIG__) {
        const raw = window.__CATALOG_CONFIG__.advisories_version;
        return typeof raw === 'string' && raw.trim() ? raw.trim() : null;
      }
      const elem = document.getElementById('catalog-config');
      if (elem && elem.textContent) {
        try {
          const parsed = JSON.parse(elem.textContent);
          if (parsed && typeof parsed.advisories_version === 'string' && parsed.advisories_version.trim()) {
            return parsed.advisories_version.trim();
          }
        } catch (_e) { /* ignore malformed inline config */ }
      }
      return null;
    }

    function todayCentralYyyyMmDd() {
      try {
        return new Intl.DateTimeFormat('en-CA', {
          timeZone: 'America/Chicago',
          year: 'numeric',
          month: '2-digit',
          day: '2-digit'
        }).format(new Date());
      } catch (_e) {
        return new Date().toISOString().slice(0, 10);
      }
    }

    function isAdvisoryActive(alert) {
      if (!alert || typeof alert.valid_until !== 'string' || !alert.valid_until) {
        return true;
      }
      return alert.valid_until >= todayCentralYyyyMmDd();
    }

    function alertPriority(a) {
      if (!a) return 4;
      if (a.type === 'Z') return 0;
      if (a.seal) return 1;
      if (a.type === 'D') return 2;
      if (a.type === 'F') return 3;
      return 4;
    }

    function normalizeManualAdvisory(adv) {
      if (!adv || typeof adv.road !== 'string' || typeof adv.type !== 'string') return null;
      const hasCoords = typeof adv.lat === 'number' && Number.isFinite(adv.lat) && typeof adv.lon === 'number' && Number.isFinite(adv.lon);
      const fallbackId = adv.road + '|' + adv.type + '|' + (adv.from || '') + '|' + (adv.to || '');
      const alert = {
        id: (typeof adv.id === 'string' && adv.id.trim()) ? adv.id.trim() : fallbackId,
        road: adv.road,
        type: adv.type,
        seal: !!adv.seal,
        from: adv.from || '',
        to: adv.to || '',
        desc: adv.desc || '',
        detour: !!adv.detour,
        lat: hasCoords ? adv.lat : null,
        lon: hasCoords ? adv.lon : null,
        route_ids: Array.isArray(adv.route_ids) ? adv.route_ids : [],
        source: 'curated',
        verified_on: adv.verified_on || null,
        valid_until: adv.valid_until || null,
        source_label: adv.source_label || null,
        source_url: adv.source_url || null
      };
      const feature = hasCoords ? {
        type: 'Feature',
        geometry: { type: 'Point', coordinates: [adv.lon, adv.lat] },
        properties: alert
      } : null;
      return { alert: alert, feature: feature };
    }

    function fetchManualConditions() {
      return fetchJsonWithTimeout('/data/manual-conditions.json', 5000, { cache: 'no-cache' })
        .then(function (data) {
          return data && Array.isArray(data.advisories) ? data.advisories : [];
        })
        .catch(function () {
          return [];
        });
    }

    function normalizeCondition(feature) {
      const p = (feature && feature.properties) || {};
      const mid = conditionMidpoint(feature && feature.geometry);
      if (typeof p.road === 'string' && typeof p.type === 'string') {
        const from = p.from || '';
        const to = p.to || '';
        const fallbackId = p.road + '|' + p.type + '|' + from + '|' + to;
        return {
          id: (typeof p.id === 'string' && p.id.trim()) ? p.id.trim() : fallbackId,
          road: p.road,
          type: p.type,
          seal: !!p.seal,
          from: from,
          to: to,
          desc: p.desc || '',
          detour: !!p.detour,
          lat: mid ? mid[1] : null,
          lon: mid ? mid[0] : null,
          route_ids: Array.isArray(p.route_ids) ? p.route_ids : [],
          source: p.source || null,
          verified_on: p.verified_on || null,
          valid_until: p.valid_until || null,
          source_label: p.source_label || null,
          source_url: p.source_url || null
        };
      }
      const code = p.CNSTRNT_TYPE_CD || 'C';
      const desc = stripHtml(p.COND_DSCR);
      const road = prettifyRoute(p.RTE_NM);
      const from = stripHtml(p.COND_LMT_FROM_DSCR);
      const to = stripHtml(p.COND_LMT_TO_DSCR);
      return {
        id: road + '|' + code + '|' + from + '|' + to,
        road: road,
        type: code,
        seal: /seal|chip|loose aggregate/i.test(desc),
        from: from,
        to: to,
        desc: desc,
        detour: p.CNSTRNT_DETOUR_FLAG === 'Y',
        lat: mid ? mid[1] : null,
        lon: mid ? mid[0] : null,
        route_ids: [],
        source: 'txdot',
        verified_on: null,
        valid_until: null,
        source_label: 'TxDOT DriveTexas',
        source_url: resolveLiveSourceUrl(statesManifest)
      };
    }

    function roadNameVariants(road) {
      if (!road) return [];
      const trimmed = String(road).trim().toLowerCase();
      if (!trimmed || trimmed === 'texas highway') return [];
      const tokens = trimmed.split(/[\s-]+/).filter(Boolean);
      if (!tokens.length) return [];
      const variants = [];
      function pushUnique(candidate) {
        if (candidate.length >= 2 && /[a-z0-9]/.test(candidate) && variants.indexOf(candidate) === -1) {
          variants.push(candidate);
        }
      }
      pushUnique(trimmed);
      pushUnique(tokens.join(' '));
      pushUnique(tokens.join('-'));
      pushUnique(tokens.join(''));
      if (tokens.length === 1) {
        const m = /^([a-z]+)(\d.*)$/.exec(tokens[0]);
        if (m) {
          pushUnique(m[1] + ' ' + m[2]);
          pushUnique(m[1] + '-' + m[2]);
        }
      }
      return variants;
    }

    function isAsciiAlphaNum(ch) {
      if (!ch) return false;
      const code = ch.charCodeAt(0);
      return (code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
    }

    function roadNameMatchesText(road, text) {
      const variants = roadNameVariants(road);
      if (!variants.length || !text) return false;
      const haystack = String(text).toLowerCase();
      for (let i = 0; i < variants.length; i++) {
        const needle = variants[i];
        let pos = haystack.indexOf(needle);
        while (pos !== -1) {
          const prevCh = pos > 0 ? haystack.charAt(pos - 1) : '';
          const nextCh = (pos + needle.length) < haystack.length ? haystack.charAt(pos + needle.length) : '';
          if (!isAsciiAlphaNum(prevCh) && !isAsciiAlphaNum(nextCh)) {
            return true;
          }
          pos = haystack.indexOf(needle, pos + 1);
        }
      }
      return false;
    }

    function alertWithinBounds(alert, bounds) {
      if (!Array.isArray(bounds) || bounds.length < 4) return true;
      if (typeof alert.lat !== 'number' || typeof alert.lon !== 'number') return true;
      return alert.lon >= bounds[0] - ROUTE_ALERT_BOUNDS_PAD_DEG
        && alert.lon <= bounds[2] + ROUTE_ALERT_BOUNDS_PAD_DEG
        && alert.lat >= bounds[1] - ROUTE_ALERT_BOUNDS_PAD_DEG
        && alert.lat <= bounds[3] + ROUTE_ALERT_BOUNDS_PAD_DEG;
    }

    function resolveAlertRouteIds(alert) {
      if (!alert) return [];
      if (Array.isArray(alert.route_ids) && alert.route_ids.length > 0) {
        const out = [];
        for (let i = 0; i < alert.route_ids.length; i++) {
          const id = alert.route_ids[i];
          if (!id || out.indexOf(id) !== -1) continue;
          if (routeIndexList.length === 0 || routeMetaById[id]) {
            out.push(id);
          }
        }
        return out;
      }
      if (alert.source === 'curated') return [];
      const matched = [];
      for (let i = 0; i < routeIndexList.length; i++) {
        const r = routeIndexList[i];
        if (alertWithinBounds(alert, r.bounds) && roadNameMatchesText(alert.road, r.search_text)) {
          matched.push(r.id);
        }
      }
      return matched;
    }

    function geometryBounds(geom) {
      if (!geom || !geom.coordinates) return null;
      let lines = null;
      if (geom.type === 'LineString') {
        lines = [geom.coordinates];
      } else if (geom.type === 'MultiLineString') {
        lines = geom.coordinates;
      } else {
        return null;
      }
      let minLon = Infinity;
      let minLat = Infinity;
      let maxLon = -Infinity;
      let maxLat = -Infinity;
      let count = 0;
      for (let li = 0; li < lines.length; li++) {
        const line = lines[li];
        if (!Array.isArray(line)) continue;
        for (let i = 0; i < line.length; i++) {
          const pt = line[i];
          if (!Array.isArray(pt) || pt.length < 2) continue;
          const lon = pt[0];
          const lat = pt[1];
          if (typeof lon !== 'number' || typeof lat !== 'number') continue;
          if (lon < minLon) minLon = lon;
          if (lat < minLat) minLat = lat;
          if (lon > maxLon) maxLon = lon;
          if (lat > maxLat) maxLat = lat;
          count += 1;
        }
      }
      if (!count) return null;
      return [[minLon, minLat], [maxLon, maxLat]];
    }

    function conditionMidpoint(geom) {
      if (!geom) return null;
      if (geom.type === 'Point' && Array.isArray(geom.coordinates) && geom.coordinates.length >= 2) {
        return [geom.coordinates[0], geom.coordinates[1]];
      }
      const line = geom.type === 'LineString'
        ? geom.coordinates
        : (geom.type === 'MultiLineString' && geom.coordinates[0]) || null;
      if (!line || !line.length) return null;
      const pt = line[Math.floor(line.length / 2)];
      return pt && pt.length >= 2 ? [pt[0], pt[1]] : null;
    }

    function conditionPopupEl(alert) {
      const box = document.createElement('div');
      box.className = 'condition-popup';
      const title = document.createElement('strong');
      title.textContent = (alert.seal ? 'Chip seal / Seal coat' : (CONDITION_NAMES[alert.type] || 'Road work')) + ' · ' + alert.road;
      box.appendChild(title);
      if (alert.from || alert.to) {
        const limits = document.createElement('div');
        limits.textContent = alert.to ? (alert.from + ' → ' + alert.to) : alert.from;
        box.appendChild(limits);
      }
      if (alert.desc) {
        const desc = document.createElement('div');
        desc.textContent = alert.desc;
        box.appendChild(desc);
      }
      if (alert.detour) {
        const det = document.createElement('div');
        det.textContent = 'Detour in place';
        box.appendChild(det);
      }
      const matchedIds = resolveAlertRouteIds(alert);
      if (matchedIds.length > 0) {
        const routesWrap = document.createElement('div');
        routesWrap.className = 'condition-popup-routes';
        const routesLbl = document.createElement('div');
        routesLbl.className = 'condition-popup-routes-label';
        routesLbl.textContent = 'Affected routes';
        routesWrap.appendChild(routesLbl);
        matchedIds.forEach(function (routeId) {
          const meta = routeMetaById[routeId];
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.className = 'condition-popup-route-btn';
          const dot = document.createElement('span');
          dot.className = 'condition-route-dot';
          dot.style.backgroundColor = (meta && meta.color) ? meta.color : '#2563eb';
          dot.setAttribute('aria-hidden', 'true');
          btn.appendChild(dot);
          const txt = document.createElement('span');
          txt.textContent = (meta && meta.title) ? meta.title : routeId;
          btn.appendChild(txt);
          btn.addEventListener('click', function (ev) {
            ev.stopPropagation();
            closeConditionPopup();
            if (typeof config.onSelect === 'function') {
              config.onSelect({ kind: 'route', id: routeId });
            }
          });
          routesWrap.appendChild(btn);
        });
        box.appendChild(routesWrap);
      }
      const src = document.createElement('div');
      src.className = 'condition-popup-source';
      const isCurated = alert.source === 'curated';
      const label = (alert.source_label && String(alert.source_label).trim())
        || (isCurated ? 'Curated source' : 'TxDOT DriveTexas');
      const safeUrl = (typeof alert.source_url === 'string' && alert.source_url.startsWith('https://'))
        ? alert.source_url
        : (!isCurated ? resolveLiveSourceUrl(statesManifest) : null);

      src.appendChild(document.createTextNode('Source: '));
      if (safeUrl) {
        const link = document.createElement('a');
        link.href = safeUrl;
        link.target = '_blank';
        link.rel = 'noopener noreferrer';
        link.textContent = label;
        src.appendChild(link);
      } else {
        src.appendChild(document.createTextNode(label));
      }
      if (alert.verified_on) {
        src.appendChild(document.createTextNode(' · Verified ' + alert.verified_on));
      }
      if (alert.valid_until) {
        src.appendChild(document.createTextNode(' · valid thru ' + alert.valid_until));
      }
      box.appendChild(src);
      return box;
    }

    function publishConditions(alerts, errorMsg, updatedOverride, forceEmit) {
      if (typeof config.onConditionsUpdate !== 'function') return;
      const now = new Date();
      const updated = updatedOverride || (now.toLocaleTimeString('en-US', {
        hour: 'numeric',
        minute: '2-digit',
        timeZone: 'America/Chicago'
      }) + ' CT');
      const total = alerts ? alerts.length : 0;
      const sig = conditionsDataVersion + '|' + (errorMsg || '') + '|' + updated + '|' + total;
      if (!forceEmit && !errorMsg && sig === lastPublishedConditionsSig) return;
      lastPublishedConditionsSig = sig;
      queueMicrotask(function () {
        if (destroyed) return;
        config.onConditionsUpdate({
          alerts: alerts || [],
          updated: updated,
          total: total,
          error: errorMsg || null
        });
      });
    }

    function readConditionsCache(apiBaseUrl) {
      try {
        if (typeof localStorage === 'undefined') return null;
        const raw = localStorage.getItem(CONDITIONS_CACHE_KEY);
        if (!raw) return null;
        const parsed = JSON.parse(raw);
        if (!parsed || parsed.version !== 1 || !Array.isArray(parsed.alerts) || !Array.isArray(parsed.features)) {
          return null;
        }
        const expectedApi = apiBaseUrl || '__txdot__';
        if ((parsed.apiBaseUrl || '__txdot__') !== expectedApi) {
          return null;
        }
        const expectedAdvVer = getAdvisoriesVersion();
        if (expectedAdvVer !== null && parsed.advisoriesVersion !== expectedAdvVer) {
          return null;
        }
        const fetchedAt = Number(parsed.fetchedAt || 0);
        if (!fetchedAt || (Date.now() - fetchedAt) > CONDITIONS_STALE_MAX_MS) {
          return null;
        }
        return parsed;
      } catch (_e) {
        return null;
      }
    }

    function writeConditionsCache(apiBaseUrl, fetchedAt, etag, updatedLabel, alerts, features) {
      try {
        if (typeof localStorage === 'undefined') return;
        localStorage.setItem(CONDITIONS_CACHE_KEY, JSON.stringify({
          version: 1,
          apiBaseUrl: apiBaseUrl || '__txdot__',
          advisoriesVersion: getAdvisoriesVersion(),
          fetchedAt: fetchedAt,
          etag: etag || null,
          updatedLabel: updatedLabel || null,
          alerts: alerts || [],
          features: features || []
        }));
      } catch (_e) { /* ignore quota or private mode errors */ }
    }

    function getApiCooldownUntil() {
      try {
        if (typeof localStorage === 'undefined') return 0;
        const val = Number(localStorage.getItem(CONDITIONS_COOLDOWN_KEY) || '0');
        return Number.isFinite(val) ? val : 0;
      } catch (_e) {
        return 0;
      }
    }

    function setApiCooldown(retryAfterSecs) {
      try {
        if (typeof localStorage === 'undefined') return;
        const clamped = Math.max(30, Math.min(3600, Number(retryAfterSecs) || 60));
        localStorage.setItem(CONDITIONS_COOLDOWN_KEY, String(Date.now() + clamped * 1000));
      } catch (_e) { /* ignore storage errors */ }
    }

    function parseRetryAfterSecs(headerValue, fallbackSecs) {
      const parsed = Number(headerValue);
      return Number.isFinite(parsed) && parsed > 0 ? parsed : fallbackSecs;
    }

    function hydrateConditionsFromCache() {
      const cached = readConditionsCache(getApiBaseUrl());
      if (!cached) return;
      conditionsFeatures = cached.features.filter(function (f) {
        return f && f.geometry && isAdvisoryActive((f && f.properties) || {});
      });
      conditionsAlerts = cached.alerts.filter(isAdvisoryActive);
      conditionsDataVersion += 1;
      conditionsEtag = cached.etag || null;
      conditionsFetchedAt = Number(cached.fetchedAt || 0);
      conditionsUpdatedLabel = cached.updatedLabel || null;
      if ((Date.now() - conditionsFetchedAt) < CONDITIONS_CACHE_TTL_MS) {
        publishConditions(conditionsAlerts, null, conditionsUpdatedLabel);
      }
    }
    hydrateConditionsFromCache();

    function notifyConditionSelect(alertId) {
      if (typeof config.onConditionSelect === 'function') {
        const val = alertId || null;
        queueMicrotask(function () {
          if (!destroyed) config.onConditionSelect(val);
        });
      }
    }

    function applyOverviewHighlight() {
      if (!map || !mapReady || destroyed) return;
      const hasAlertHighlight = !selectionState && activeAlertRouteIds.length > 0;
      const lineOpacity = hasAlertHighlight
        ? ['case', ['in', ['get', '_keyId'], ['literal', activeAlertRouteIds]], 0.95, 0.2]
        : (selectionState ? 0.18 : 0.88);
      const dirtOpacity = hasAlertHighlight
        ? ['case', ['in', ['get', '_keyId'], ['literal', activeAlertRouteIds]], 0.95, 0.2]
        : (selectionState ? 0.18 : 0.9);
      const casingOpacity = hasAlertHighlight
        ? ['case', ['in', ['get', '_keyId'], ['literal', activeAlertRouteIds]], 0.95, 0.25]
        : (selectionState ? 0.22 : 0.88);
      const lineWidth = hasAlertHighlight
        ? buildOverviewWidthAlert(activeAlertRouteIds)
        : OVERVIEW_WIDTH_NORMAL;
      const casingWidth = hasAlertHighlight
        ? buildOverviewCasingWidthAlert(activeAlertRouteIds)
        : OVERVIEW_CASING_WIDTH_NORMAL;

      if (map.getLayer('overview-casing')) {
        map.setPaintProperty('overview-casing', 'line-opacity', casingOpacity);
        map.setPaintProperty('overview-casing', 'line-width', casingWidth);
      }
      if (map.getLayer('overview-lines')) {
        map.setPaintProperty('overview-lines', 'line-opacity', lineOpacity);
        map.setPaintProperty('overview-lines', 'line-width', lineWidth);
      }
      if (map.getLayer('overview-lines-dirt')) {
        map.setPaintProperty('overview-lines-dirt', 'line-opacity', dirtOpacity);
        map.setPaintProperty('overview-lines-dirt', 'line-width', lineWidth);
      }
    }

    function setActiveConditionHalo(condIdx) {
      if (!map || !mapReady || destroyed || !map.getLayer('conditions-active-halo')) return;
      map.setFilter('conditions-active-halo', ['==', ['get', '_condIdx'], Number.isInteger(condIdx) ? condIdx : -1]);
    }

    function closeConditionPopup(keepSelection) {
      if (activeConditionPopup) {
        const popup = activeConditionPopup;
        activeConditionPopup = null;
        try {
          popup.remove();
        } catch (_e) { /* ignore detached popup */ }
      }
      if (activeConditionEntry && activeConditionEntry.el) {
        activeConditionEntry.el.classList.remove('is-active');
        activeConditionEntry.el.setAttribute('aria-expanded', 'false');
      }
      activeConditionEntry = null;
      setActiveConditionHalo(-1);
      if (activeAlertRouteIds.length > 0) {
        activeAlertRouteIds = [];
        applyOverviewHighlight();
      }
      if (!keepSelection) {
        notifyConditionSelect(null);
      }
    }

    function openConditionPopup(entry, lngLatOverride) {
      if (!map || !window.maplibregl || !entry || !entry.alert) return;
      const targetLngLat = lngLatOverride || entry.lngLat;
      if (!targetLngLat) return;
      closeConditionPopup(true);
      if (hoverPopup) {
        hoverPopup.remove();
      }
      const popup = new window.maplibregl.Popup({
        offset: lngLatOverride ? 10 : 14,
        maxWidth: '280px',
        closeOnClick: true
      })
        .setLngLat(targetLngLat)
        .setDOMContent(conditionPopupEl(entry.alert))
        .addTo(map);
      popup.on('close', function () {
        if (activeConditionPopup === popup) {
          activeConditionPopup = null;
          if (activeConditionEntry && activeConditionEntry.el) {
            activeConditionEntry.el.classList.remove('is-active');
            activeConditionEntry.el.setAttribute('aria-expanded', 'false');
          }
          activeConditionEntry = null;
          setActiveConditionHalo(-1);
          if (activeAlertRouteIds.length > 0) {
            activeAlertRouteIds = [];
            applyOverviewHighlight();
          }
          notifyConditionSelect(null);
        }
      });
      activeConditionPopup = popup;
      activeConditionEntry = entry;
      if (entry.el) {
        entry.el.classList.add('is-active');
        entry.el.setAttribute('aria-expanded', 'true');
      }
      setActiveConditionHalo(entry.idx);
      activeAlertRouteIds = resolveAlertRouteIds(entry.alert);
      applyOverviewHighlight();
      notifyConditionSelect(entry.alert.id || null);
    }

    function findConditionEntry(lat, lon, id) {
      if (typeof id === 'string' && id.trim()) {
        const needle = id.trim();
        for (let i = 0; i < conditionEntries.length; i++) {
          const entry = conditionEntries[i];
          if (entry.alert && entry.alert.id === needle) {
            return entry;
          }
        }
      }
      let best = null;
      let bestDist2 = Infinity;
      for (let i = 0; i < conditionEntries.length; i++) {
        const entry = conditionEntries[i];
        if (entry.lat === null || entry.lon === null) continue;
        const dLat = entry.lat - lat;
        const dLon = entry.lon - lon;
        if (Math.abs(dLat) < 0.0005 && Math.abs(dLon) < 0.0005) {
          return entry;
        }
        const dist2 = dLat * dLat + dLon * dLon;
        if (dist2 < bestDist2) {
          bestDist2 = dist2;
          best = entry;
        }
      }
      return best && bestDist2 <= (0.02 * 0.02) ? best : null;
    }

    function frameConditionEntry(entry, fallbackLat, fallbackLon) {
      if (!map || !mapReady || destroyed) return;
      userPannedOverview = true;
      if (selectionState) userPannedSelection = true;
      isProgrammaticMove = true;
      try {
        const b = entry && entry.bounds;
        if (b && ((b[1][0] - b[0][0]) > 0.004 || (b[1][1] - b[0][1]) > 0.004)) {
          map.fitBounds(
            [[b[0][0], b[0][1]], [b[1][0], b[1][1]]],
            { padding: computeFitPadding(), animate: false, maxZoom: 14 }
          );
        } else {
          const target = (entry && entry.lngLat) ? entry.lngLat : [fallbackLon, fallbackLat];
          if (target && typeof target[0] === 'number' && typeof target[1] === 'number') {
            map.jumpTo({ center: target, zoom: Math.max(map.getZoom(), 13) });
          }
        }
      } finally {
        queueMicrotask(function () { isProgrammaticMove = false; });
      }
    }

    function clearConditionMarkers(keepSelection) {
      closeConditionPopup(keepSelection);
      conditionEntries.forEach(function (entry) {
        if (entry.marker) entry.marker.remove();
      });
      conditionEntries = [];
      if (map && mapReady && map.getSource('conditions-icons-src')) {
        map.getSource('conditions-icons-src').setData(emptyFC());
      }
    }

    function syncConditionsToMap(forceResync) {
      if (!map || !mapReady || destroyed) return;
      const selectedRouteId = (selectionState && selectionState.key && selectionState.key.kind === 'route')
        ? selectionState.key.id
        : null;
      const routeOnlyMode = !conditionsVisible && !!selectedRouteId;
      const shouldRender = conditionsVisible || routeOnlyMode;
      const syncKey = (shouldRender ? '1' : '0')
        + '|' + (routeOnlyMode ? ('R:' + selectedRouteId) : conditionsFilter)
        + '|' + conditionsDataVersion
        + '|' + routeIndexVersion;
      if (!forceResync && syncKey === lastSyncedConditionsKey) {
        return;
      }
      lastSyncedConditionsKey = syncKey;

      let reopenTarget = null;
      if (shouldRender && activeConditionEntry && activeConditionEntry.alert && !pendingFocusCondition) {
        reopenTarget = {
          id: activeConditionEntry.alert.id || null,
          lat: activeConditionEntry.lat,
          lon: activeConditionEntry.lon
        };
      }

      clearConditionMarkers(!!reopenTarget || !!pendingFocusCondition);
      const bandSrc = map.getSource('conditions-src');
      if (!bandSrc) return;
      if (!shouldRender || !conditionsFeatures) {
        bandSrc.setData(emptyFC());
        if (reopenTarget) notifyConditionSelect(null);
        return;
      }
      const filtered = [];
      const iconFeatures = [];
      conditionsFeatures.forEach(function (feature) {
        if (!feature || !feature.geometry) return;
        try {
          const alert = normalizeCondition(feature);
          if (!isAdvisoryActive(alert)) return;
          if (routeOnlyMode) {
            if (resolveAlertRouteIds(alert).indexOf(selectedRouteId) === -1) return;
          } else {
            if (conditionsFilter === 'closed' && alert.type !== 'Z') return;
            if (conditionsFilter === 'seal' && !alert.seal) return;
            if (conditionsFilter === 'routes' && resolveAlertRouteIds(alert).length === 0) return;
          }
          const color = CONDITION_COLORS[alert.type] || '#e67e22';
          const mid = conditionMidpoint(feature.geometry);
          const bounds = geometryBounds(feature.geometry);
          const entryIdx = conditionEntries.length;
          if (feature.geometry.type !== 'Point') {
            filtered.push({
              type: 'Feature',
              geometry: feature.geometry,
              properties: {
                color: color,
                road: alert.road,
                type: alert.type,
                seal: alert.seal,
                _condIdx: entryIdx
              }
            });
          }
          let marker = null;
          let el = null;
          if (mid && isHeroMap) {
            iconFeatures.push({
              type: 'Feature',
              geometry: { type: 'Point', coordinates: mid },
              properties: { _condIdx: entryIdx }
            });
          } else if (mid && window.maplibregl) {
            const kindLabel = alert.seal ? 'Chip seal' : (CONDITION_NAMES[alert.type] || 'Road alert');
            el = document.createElement('button');
            el.type = 'button';
            el.className = 'condition-warn-icon';
            el.setAttribute('aria-label', kindLabel + ' on ' + alert.road + ' — show alert details');
            el.setAttribute('aria-expanded', 'false');
            el.title = kindLabel + ' · ' + alert.road;
            el.innerHTML = '<span class="condition-warn-triangle" aria-hidden="true"><span>!</span></span>';
            marker = new window.maplibregl.Marker({ element: el, anchor: 'center' })
              .setLngLat(mid)
              .addTo(map);
          }
          const entry = {
            idx: entryIdx,
            alert: alert,
            lngLat: mid,
            lat: mid ? mid[1] : null,
            lon: mid ? mid[0] : null,
            bounds: bounds,
            marker: marker,
            el: el
          };
          conditionEntries.push(entry);
          if (el) {
            el.addEventListener('click', function (ev) {
              ev.stopPropagation();
              if (activeConditionEntry === entry && activeConditionPopup && activeConditionPopup.isOpen()) {
                closeConditionPopup();
              } else {
                openConditionPopup(entry);
              }
            });
          }
        } catch (_e) { /* skip malformed feature */ }
      });
      bandSrc.setData({ type: 'FeatureCollection', features: filtered });
      if (isHeroMap && map.getSource('conditions-icons-src')) {
        map.getSource('conditions-icons-src').setData({
          type: 'FeatureCollection',
          features: iconFeatures
        });
      }
      if (pendingFocusCondition && shouldRender) {
        const match = findConditionEntry(
          pendingFocusCondition.lat,
          pendingFocusCondition.lon,
          pendingFocusCondition.id
        );
        if (match) {
          const shouldFrame = pendingFocusCondition.shouldFrame !== false;
          pendingFocusCondition = null;
          if (shouldFrame) {
            frameConditionEntry(match, match.lat, match.lon);
          }
          openConditionPopup(match);
        }
      } else if (reopenTarget) {
        const match = findConditionEntry(reopenTarget.lat, reopenTarget.lon, reopenTarget.id);
        if (match) {
          openConditionPopup(match);
        } else {
          notifyConditionSelect(null);
        }
      }
    }

    function fetchConditionsFromTxdot() {
      const apiBaseUrl = getApiBaseUrl();
      const params = new URLSearchParams({
        where: "CNSTRNT_TYPE_CD IN ('C','Z','F','D')",
        geometry: '-100.3,29.2,-96.4,31.7',
        geometryType: 'esriGeometryEnvelope',
        inSR: '4326',
        spatialRel: 'esriSpatialRelIntersects',
        outFields: 'CNSTRNT_TYPE_CD,RTE_NM,COND_LMT_FROM_DSCR,COND_LMT_TO_DSCR,COND_DSCR,CNSTRNT_DETOUR_FLAG',
        outSR: '4326',
        f: 'geojson',
        resultRecordCount: '2000'
      });
      Promise.all([
        fetchJsonWithTimeout(CONDITIONS_URL + '?' + params.toString(), 10000),
        fetchManualConditions()
      ])
        .then(function (results) {
          const data = results[0];
          const manualRaw = results[1] || [];
          conditionsFetchInFlight = false;
          if (destroyed) return;
          if (data && data.error) {
            throw new Error(data.error.message || 'TxDOT service error');
          }
          if (!data || !Array.isArray(data.features)) {
            throw new Error('Invalid TxDOT response');
          }
          const validFeatures = data.features.filter(function (f) { return f && f.geometry; });
          const alerts = validFeatures.map(normalizeCondition);

          manualRaw.forEach(function (item) {
            const norm = normalizeManualAdvisory(item);
            if (!norm || !isAdvisoryActive(norm.alert)) return;
            alerts.push(norm.alert);
            if (norm.feature) validFeatures.push(norm.feature);
          });

          alerts.sort(function (a, b) {
            const pa = alertPriority(a);
            const pb = alertPriority(b);
            if (pa !== pb) return pa - pb;
            return String(a.road || '').localeCompare(String(b.road || ''));
          });

          const nowMs = Date.now();
          const nowLabel = new Date(nowMs).toLocaleTimeString('en-US', {
            hour: 'numeric',
            minute: '2-digit',
            timeZone: 'America/Chicago'
          }) + ' CT';
          conditionsFeatures = validFeatures;
          conditionsAlerts = alerts;
          conditionsDataVersion += 1;
          conditionsFetchedAt = nowMs;
          conditionsUpdatedLabel = nowLabel;
          conditionsLastError = null;
          writeConditionsCache(apiBaseUrl, nowMs, conditionsEtag, nowLabel, alerts, validFeatures);
          publishConditions(alerts, null, nowLabel);
          syncConditionsToMap();
        })
        .catch(function (err) {
          conditionsFetchInFlight = false;
          if (destroyed) return;
          const msg = (err && err.name === 'AbortError')
            ? 'Request timed out'
            : String(err && err.message ? err.message : err);
          conditionsLastError = msg;
          if (conditionsAlerts && conditionsFeatures) {
            publishConditions(conditionsAlerts, null, conditionsUpdatedLabel);
            syncConditionsToMap();
          } else {
            publishConditions(null, msg);
          }
        });
    }

    function fetchConditions(force) {
      if (conditionsFetchInFlight || destroyed) return;
      const nowMs = Date.now();
      const cacheAgeMs = nowMs - conditionsFetchedAt;
      if (!force && conditionsFeatures !== null && cacheAgeMs < CONDITIONS_CACHE_TTL_MS) {
        if (conditionsAlerts) {
          publishConditions(conditionsAlerts, null, conditionsUpdatedLabel);
        }
        syncConditionsToMap();
        return;
      }
      if (force && conditionsLastError === null && conditionsFeatures !== null && cacheAgeMs < CONDITIONS_RETRY_MIN_INTERVAL_MS) {
        if (conditionsAlerts) {
          publishConditions(conditionsAlerts, null, conditionsUpdatedLabel, true);
        }
        return;
      }

      lastPublishedConditionsSig = null;
      conditionsFetchInFlight = true;
      const apiBaseUrl = getApiBaseUrl();
      if (apiBaseUrl) {
        if (nowMs < getApiCooldownUntil()) {
          if (conditionsAlerts && conditionsFeatures) {
            conditionsFetchInFlight = false;
            publishConditions(conditionsAlerts, null, conditionsUpdatedLabel);
            syncConditionsToMap();
          } else {
            fetchConditionsFromTxdot();
          }
          return;
        }

        const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
        const timer = controller ? setTimeout(function () { controller.abort(); }, 8000) : null;
        const fetchOpts = {};
        if (controller) fetchOpts.signal = controller.signal;
        if (conditionsEtag) {
          fetchOpts.headers = { 'If-None-Match': conditionsEtag };
        }

        fetch(apiBaseUrl + '/conditions', fetchOpts)
          .then(function (resp) {
            if (resp.status === 304) {
              return { notModified: true, etag: resp.headers.get('etag') || conditionsEtag };
            }
            if (resp.status === 429 || resp.status === 503) {
              const fallbackSecs = resp.status === 503 ? 300 : 60;
              const retryAfter = parseRetryAfterSecs(resp.headers.get('retry-after'), fallbackSecs);
              const err = new Error('API returned HTTP ' + resp.status);
              err.retryAfterSecs = retryAfter;
              err.shouldCooldown = true;
              throw err;
            }
            if (!resp.ok) {
              throw new Error('API returned HTTP ' + resp.status);
            }
            const nextEtag = resp.headers.get('etag');
            return resp.json().then(function (data) {
              return { notModified: false, etag: nextEtag, data: data };
            });
          })
          .finally(function () {
            if (timer) clearTimeout(timer);
          })
          .then(function (result) {
            if (destroyed) return;
            conditionsFetchInFlight = false;
            conditionsLastError = null;
            const refreshedAt = Date.now();
            if (result.notModified) {
              conditionsFetchedAt = refreshedAt;
              if (result.etag) conditionsEtag = result.etag;
              writeConditionsCache(
                apiBaseUrl,
                refreshedAt,
                conditionsEtag,
                conditionsUpdatedLabel,
                conditionsAlerts || [],
                conditionsFeatures || []
              );
              publishConditions(conditionsAlerts || [], null, conditionsUpdatedLabel);
              syncConditionsToMap();
              return;
            }
            const data = result.data;
            if (!data || !Array.isArray(data.alerts)) {
              throw new Error('Invalid backend conditions payload');
            }
            const validFeatures = Array.isArray(data.features)
              ? data.features.filter(function (f) {
                  return f && f.geometry && isAdvisoryActive((f && f.properties) || {});
                })
              : [];
            const activeAlerts = data.alerts.filter(isAdvisoryActive);
            conditionsFeatures = validFeatures;
            conditionsAlerts = activeAlerts;
            conditionsDataVersion += 1;
            conditionsEtag = result.etag || null;
            conditionsFetchedAt = refreshedAt;
            conditionsUpdatedLabel = data.updated_label || null;
            writeConditionsCache(
              apiBaseUrl,
              refreshedAt,
              conditionsEtag,
              conditionsUpdatedLabel,
              activeAlerts,
              validFeatures
            );
            publishConditions(activeAlerts, null, conditionsUpdatedLabel);
            syncConditionsToMap();
          })
          .catch(function (err) {
            if (destroyed) return;
            if (err && err.shouldCooldown) {
              setApiCooldown(err.retryAfterSecs);
            }
            if (conditionsAlerts && conditionsFeatures && !force) {
              conditionsFetchInFlight = false;
              publishConditions(conditionsAlerts, null, conditionsUpdatedLabel);
              syncConditionsToMap();
              return;
            }
            fetchConditionsFromTxdot();
          });
        return;
      }
      fetchConditionsFromTxdot();
    }

    function setConditions(visible, filter, force, shouldFetch) {
      conditionsVisible = !!visible;
      if (typeof filter === 'string' && filter) conditionsFilter = filter;
      conditionsWanted = conditionsVisible || !!shouldFetch || !!force;

      const hasSelectedRoute = !!(selectionState && selectionState.key && selectionState.key.kind === 'route');
      if (!conditionsVisible && !hasSelectedRoute) {
        pendingFocusCondition = null;
        closeConditionPopup();
      }
      if (!conditionsWanted) {
        if (conditionsTimer) {
          clearInterval(conditionsTimer);
          conditionsTimer = null;
        }
        syncConditionsToMap();
        return;
      }

      const staleOrMissing = conditionsFeatures === null || (Date.now() - conditionsFetchedAt) >= CONDITIONS_CACHE_TTL_MS;
      if (staleOrMissing || force) {
        fetchConditions(!!force);
      } else {
        if (conditionsAlerts) {
          publishConditions(conditionsAlerts, null, conditionsUpdatedLabel, true);
        }
        syncConditionsToMap();
      }

      if (!conditionsTimer) {
        conditionsTimer = setInterval(function () {
          if (destroyed || !conditionsWanted) return;
          if (typeof document !== 'undefined' && document.visibilityState !== 'visible') return;
          if ((Date.now() - conditionsFetchedAt) >= CONDITIONS_CACHE_TTL_MS) {
            fetchConditions(false);
          }
        }, CONDITIONS_CACHE_TTL_MS);
      }
    }

    function scheduleOverviewSync() {
      if (overviewSyncScheduled) return;
      overviewSyncScheduled = true;
      queueMicrotask(function () {
        overviewSyncScheduled = false;
        syncOverviewToMap();
      });
    }

    function syncOverviewToMap() {
      if (!map || !mapReady || destroyed) return;
      const src = map.getSource('overview-src');
      if (!src) return;
      const features = [];
      let idx = 1;
      overviewMap.forEach(function (entry) {
        const props = entry.feature.properties || {};
        const isDirt = Boolean(props.is_dirt || props.primary_tag === 'dirt');
        const feat = Object.assign({}, entry.feature, {
          id: idx++,
          properties: Object.assign({}, props, {
            _keyKind: entry.key.kind,
            _keyId: entry.key.id,
            color: entry.color,
            is_dirt: isDirt
          })
        });
        features.push(feat);
      });
      src.setData({ type: 'FeatureCollection', features: features });
      applyOverviewHighlight();
    }

    function syncPlacesToMap() {
      if (!map || !mapReady || destroyed) return;
      const src = map.getSource('places-src');
      if (!src) return;
      const features = [];
      placesList.forEach(function (pt) {
        if (!pt || !pt.coordinates || pt.coordinates.length < 2) return;
        features.push({
          type: 'Feature',
          geometry: { type: 'Point', coordinates: [pt.coordinates[0], pt.coordinates[1]] },
          properties: {
            title: pt.title || '',
            primary_tag: pt.primary_tag || 'stops',
            primary_tag_label: pt.primary_tag_label || '',
            summary: pt.summary || '',
            _keyKind: pt.key ? pt.key.kind : 'place',
            _keyId: pt.key ? pt.key.id : ''
          }
        });
      });
      src.setData({ type: 'FeatureCollection', features: features });
    }

    function syncSelectionToMap() {
      if (!map || destroyed) return;
      const lineSrc = mapReady ? map.getSource('selection-line-src') : null;
      const ptSrc = mapReady ? map.getSource('selection-point-src') : null;
      if (!selectionState || !selectionState.feature) {
        if (startMarker) {
          startMarker.remove();
          startMarker = null;
        }
        if (lineSrc) lineSrc.setData(emptyFC());
        if (ptSrc) ptSrc.setData(emptyFC());
        applyOverviewHighlight();
        return;
      }

      const feat = selectionState.feature;
      if (feat.geometry && feat.geometry.type === 'Point') {
        if (startMarker) {
          startMarker.remove();
          startMarker = null;
        }
        if (lineSrc) lineSrc.setData(emptyFC());
        if (ptSrc) ptSrc.setData(feat);
      } else {
        if (ptSrc) ptSrc.setData(emptyFC());
        const props = feat.properties || {};
        const color = props.color ? props.color : '#2563eb';
        const isDirt = Boolean(props.is_dirt || props.primary_tag === 'dirt');
        const lineFeat = Object.assign({}, feat, {
          properties: Object.assign({}, props, { color: color, is_dirt: isDirt })
        });
        if (lineSrc) lineSrc.setData(lineFeat);

        if (!startMarker) {
          let firstCoord = null;
          if (feat.geometry) {
            if (feat.geometry.type === 'LineString' && Array.isArray(feat.geometry.coordinates) && feat.geometry.coordinates.length > 0) {
              firstCoord = feat.geometry.coordinates[0];
            } else if (feat.geometry.type === 'MultiLineString' && Array.isArray(feat.geometry.coordinates) && feat.geometry.coordinates[0] && feat.geometry.coordinates[0].length > 0) {
              firstCoord = feat.geometry.coordinates[0][0];
            }
          }
          if (firstCoord && firstCoord.length >= 2 && window.maplibregl) {
            const el = document.createElement('div');
            el.className = 'route-start-marker-container';
            el.innerHTML = '<span class="route-start-marker" aria-label="Route start">Start</span>';
            startMarker = new window.maplibregl.Marker({ element: el, anchor: 'center' })
              .setLngLat([firstCoord[0], firstCoord[1]])
              .addTo(map);
          }
        }
      }
      applyOverviewHighlight();
    }

    function syncUserLocationToMap() {
      if (!map || !mapReady || destroyed) return;
      if (userLocationMarker) {
        userLocationMarker.remove();
        userLocationMarker = null;
      }
      const accSrc = map.getSource('user-accuracy-src');
      if (!userLocationState) {
        if (accSrc) accSrc.setData(emptyFC());
        return;
      }
      const lat = userLocationState.lat;
      const lon = userLocationState.lon;
      if (accSrc) {
        accSrc.setData({
          type: 'Feature',
          geometry: { type: 'Point', coordinates: [lon, lat] },
          properties: {}
        });
      }
      if (window.maplibregl) {
        const el = document.createElement('div');
        el.className = 'user-location-icon-container';
        el.style.pointerEvents = 'none';
        el.innerHTML = '<div class="user-pulse-marker"><div class="user-pulse-ring"></div><div class="user-pulse-dot"></div></div>';
        userLocationMarker = new window.maplibregl.Marker({ element: el, anchor: 'center' })
          .setLngLat([lon, lat])
          .addTo(map);
      }
    }

    function syncRadarToMap() {
      if (!map || !mapReady || destroyed) return;
      if (!radarVisible || !radarTileUrl) {
        if (map.getLayer('radar-layer')) {
          map.setLayoutProperty('radar-layer', 'visibility', 'none');
        }
        return;
      }
      const src = map.getSource('radar-src');
      if (src && typeof src.setTiles === 'function') {
        src.setTiles([radarTileUrl]);
      } else if (!src) {
        map.addSource('radar-src', {
          type: 'raster',
          tiles: [radarTileUrl],
          tileSize: 256,
          attribution: 'Radar: <a href="https://www.rainviewer.com" target="_blank" rel="noopener">RainViewer</a>'
        });
        map.addLayer({
          id: 'radar-layer',
          type: 'raster',
          source: 'radar-src',
          paint: { 'raster-opacity': 0.55 }
        }, map.getLayer('routes-anchor') ? 'routes-anchor' : undefined);
      }
      if (map.getLayer('radar-layer')) {
        map.setLayoutProperty('radar-layer', 'visibility', 'visible');
      }
    }

    function refreshRadarFrame() {
      fetchJsonWithTimeout('https://api.rainviewer.com/public/weather-maps.json', 10000)
        .then(function (data) {
          if (destroyed || !data || !data.radar || !Array.isArray(data.radar.past) || !data.radar.past.length) return;
          const frame = data.radar.past[data.radar.past.length - 1];
          if (!frame || !frame.path) return;
          const host = data.host || 'https://tilecache.rainviewer.com';
          radarTileUrl = host + frame.path + '/256/{z}/{x}/{y}/2/1_1.png';
          syncRadarToMap();
        })
        .catch(function () { /* keep previous frame or stay empty offline */ });
    }

    function computeFitPadding() {
      const padTop = 24;
      const padLeft = 24;
      const padRight = 24;
      let padBottom = 24;

      if (window.innerWidth < 768) {
        const bottomPanel = document.querySelector('.bottom-panel');
        let panelHeight = 0;
        if (bottomPanel) {
          if (bottomPanel.classList.contains('snap-expanded')) {
            panelHeight = window.innerHeight * 0.58;
          } else {
            const rect = bottomPanel.getBoundingClientRect();
            panelHeight = rect.height;
            if (panelHeight <= 0) {
              panelHeight = bottomPanel.classList.contains('snap-collapsed')
                ? 64
                : window.innerHeight * 0.48;
            }
          }
        } else {
          panelHeight = window.innerHeight * 0.58;
        }
        const maxAllowedPadding = window.innerHeight < 450
          ? Math.max(24, Math.floor(window.innerHeight * 0.45))
          : Math.max(24, window.innerHeight - 100);
        padBottom = Math.min(Math.round(panelHeight) + 16, maxAllowedPadding);
      }

      return { top: padTop, left: padLeft, right: padRight, bottom: padBottom };
    }

    function fitOverview() {
      if (!map || destroyed || !lastOverviewBounds || userPannedOverview) return;
      const b = lastOverviewBounds;
      if (!b || b.length < 2) return;
      const padding = computeFitPadding();
      isProgrammaticMove = true;
      try {
        const cam = map.cameraForBounds(
          [[b[0][0], b[0][1]], [b[1][0], b[1][1]]],
          { padding: padding, maxZoom: 12 }
        );
        if (cam) {
          if (window.innerWidth >= 768 && cam.zoom < 8) {
            cam.zoom = 8;
          }
          map.jumpTo(cam);
        }
      } finally {
        queueMicrotask(function () { isProgrammaticMove = false; });
      }
    }

    function publishBounds(initial) {
      if (!map || destroyed || initializing) return;
      if (typeof config.onBoundsChanged === 'function') {
        const boundsGeoJson = maplibreBoundsToGeoJson(map.getBounds());
        queueMicrotask(function () {
          if (!destroyed) config.onBoundsChanged(boundsGeoJson, initial);
        });
      }
    }

    function noteUserMapInteraction() {
      if (!isProgrammaticMove) {
        if (selectionState) {
          userPannedSelection = true;
        } else {
          userPannedOverview = true;
        }
      }
    }

    function handleMoveEnd() {
      const programmatic = isProgrammaticMove;
      isProgrammaticMove = false;
      if (!programmatic) {
        if (selectionState) {
          userPannedSelection = true;
        } else {
          userPannedOverview = true;
        }
      }
      publishBounds(programmatic);
    }

    function updateRouteCasingForBasemap(name) {
      if (!map || !mapReady || destroyed) return;
      const isDark = name === 'Dark';
      if (map.getLayer('overview-casing')) {
        map.setPaintProperty('overview-casing', 'line-color', isDark ? '#0f172a' : '#ffffff');
      }
      if (map.getLayer('selection-casing')) {
        map.setPaintProperty('selection-casing', 'line-color', isDark ? '#f8fafc' : '#ffffff');
      }
    }

    function loadOpenFreeMapVector() {
      if (ofmLoaded || ofmFailed) return;
      getOpenFreeMapStyle()
        .then(function (styleJson) {
          if (destroyed || !map || !mapReady || !styleJson || !styleJson.sources || !Array.isArray(styleJson.layers)) {
            return;
          }
          if (styleJson.glyphs && typeof map.setGlyphs === 'function') {
            map.setGlyphs(styleJson.glyphs);
          }
          if (styleJson.sprite && typeof map.setSprite === 'function') {
            map.setSprite(styleJson.sprite);
          }
          Object.keys(styleJson.sources).forEach(function (srcKey) {
            const targetId = 'ofm-' + srcKey;
            if (!map.getSource(targetId)) {
              const srcDef = Object.assign({}, styleJson.sources[srcKey]);
              if (srcKey === 'openmaptiles') {
                srcDef.attribution = OPENFREEMAP_ATTRIBUTION;
              }
              map.addSource(targetId, srcDef);
            }
          });
          const visible = activeBasemap === 'Atlas';
          const beforeUnderlay = map.getLayer('basemap-Streets') ? 'basemap-Streets' : undefined;
          const beforeLabel = map.getLayer('places-clusters') ? 'places-clusters' : undefined;
          const nextUnderlays = [];
          const nextLabels = [];
          styleJson.layers.forEach(function (rawLayer) {
            const tuned = tuneOfmLayer(rawLayer, visible);
            if (map.getLayer(tuned.id)) return;
            if (tuned.type === 'symbol') {
              map.addLayer(tuned, beforeLabel);
              nextLabels.push(tuned.id);
            } else {
              map.addLayer(tuned, beforeUnderlay);
              nextUnderlays.push(tuned.id);
            }
          });
          ofmUnderlayLayerIds = nextUnderlays;
          ofmLabelLayerIds = nextLabels;
          ofmLoaded = true;
          setBasemap(activeBasemap);
        })
        .catch(function (err) {
          ofmFailed = true;
          if (!destroyed && map && mapReady && activeBasemap === 'Atlas') {
            setBasemap('Atlas');
          }
          if (typeof console !== 'undefined' && console.warn) {
            console.warn('OpenFreeMap style unavailable, falling back to Streets basemap:', err);
          }
        });
    }

    function setBasemap(name) {
      activeBasemap = name;
      if (name === 'Dark') {
        document.documentElement.dataset.theme = 'dark';
      } else {
        delete document.documentElement.dataset.theme;
      }
      if (!map || !mapReady) return;
      if (map.getLayer('atlas-bg')) {
        map.setPaintProperty('atlas-bg', 'background-color', name === 'Dark' ? '#181c22' : '#f3f4f1');
      }
      const ofmVis = (name === 'Atlas' && ofmLoaded) ? 'visible' : 'none';
      ofmUnderlayLayerIds.forEach(function (lid) {
        if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', ofmVis);
      });
      ofmLabelLayerIds.forEach(function (lid) {
        if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', ofmVis);
      });
      BASEMAPS.forEach(function (bm) {
        if (bm.vector) return;
        const showFallback = name === 'Atlas' && ofmFailed && bm.id === 'Streets';
        const vis = (bm.id === name || showFallback) ? 'visible' : 'none';
        const lid = 'basemap-' + bm.id;
        if (map.getLayer(lid)) {
          map.setLayoutProperty(lid, 'visibility', vis);
        }
        if (bm.referenceTiles) {
          const refLid = 'basemap-' + bm.id + '-ref';
          if (map.getLayer(refLid)) {
            map.setLayoutProperty(refLid, 'visibility', vis);
          }
        }
      });
      updateRouteCasingForBasemap(name);
    }

    let routesLayerVisible = true;
    let fuelLayerVisible = false;
    let fuelGeoJsonCache = null;
    let fuelFetching = false;
    let zipsLayerVisible = false;
    let zipsGeoJsonCache = null;
    let zipsFetching = false;
    let zipsHandlersBound = false;
    let activeZipState = null;
    let deadZonesLayerVisible = false;
    let deadZonesGeoJsonCache = null;
    let deadZonesFetching = false;
    let pendingFitDeadZones = false;
    let repairLayerVisible = false;
    let repairGeoJsonCache = null;
    let repairFetching = false;

    function ensureFuelLayers() {
      if (!map || !mapReady) return;
      if (!map.getSource('fuel-stops-source')) {
        map.addSource('fuel-stops-source', {
          type: 'geojson',
          data: fuelGeoJsonCache || { type: 'FeatureCollection', features: [] }
        });
      }
      if (!map.getLayer('fuel-stops-circles')) {
        map.addLayer({
          id: 'fuel-stops-circles',
          type: 'circle',
          source: 'fuel-stops-source',
          layout: { visibility: fuelLayerVisible ? 'visible' : 'none' },
          paint: {
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 6, 5.5, 10, 8, 13, 10],
            'circle-color': '#f59e0b',
            'circle-stroke-color': '#0f172a',
            'circle-stroke-width': 2
          }
        });
        map.on('mouseenter', 'fuel-stops-circles', function (e) {
          map.getCanvas().style.cursor = 'pointer';
          if (hoverPopup && e.features && e.features.length > 0) {
            const f = e.features[0];
            const props = f.properties || {};
            const wrap = document.createElement('div');
            wrap.className = 'place-hover-card';
            const titleEl = document.createElement('div');
            titleEl.className = 'place-hover-title';
            titleEl.textContent = '⛽ ' + (props.name || 'Fuel Station');
            wrap.appendChild(titleEl);
            if (props.description) {
              const sumEl = document.createElement('div');
              sumEl.className = 'place-hover-summary';
              sumEl.textContent = props.description;
              wrap.appendChild(sumEl);
            }
            const coords = f.geometry && f.geometry.coordinates ? f.geometry.coordinates : e.lngLat;
            hoverPopup.setLngLat(coords).setDOMContent(wrap).addTo(map);
          }
        });
        map.on('mouseleave', 'fuel-stops-circles', function () {
          map.getCanvas().style.cursor = '';
          if (hoverPopup) hoverPopup.remove();
        });
      }
    }

    function syncFuelLayerToMap() {
      if (!map || !mapReady) return;
      ensureFuelLayers();
      if (fuelLayerVisible && !fuelGeoJsonCache && !fuelFetching) {
        fuelFetching = true;
        fetch('/data/fuel-stops.geojson')
          .then(function (r) {
            if (!r.ok) throw new Error('HTTP ' + r.status);
            return r.json();
          })
          .then(function (data) {
            fuelFetching = false;
            if (!data || destroyed) return;
            fuelGeoJsonCache = data;
            if (map && mapReady && map.getSource('fuel-stops-source')) {
              map.getSource('fuel-stops-source').setData(data);
            }
            if (typeof config.onLayerLoaded === 'function') {
              config.onLayerLoaded('fuel');
            }
          })
          .catch(function (err) {
            fuelFetching = false;
            if (!destroyed && typeof config.onLayerError === 'function') {
              config.onLayerError('fuel', (err && err.message) ? String(err.message) : 'Network error');
            }
          });
      }
      if (map.getLayer('fuel-stops-circles')) {
        map.setLayoutProperty('fuel-stops-circles', 'visibility', fuelLayerVisible ? 'visible' : 'none');
        if (fuelLayerVisible) {
          try { map.moveLayer('fuel-stops-circles'); } catch (_) {}
        }
      }
    }

    function buildRadiusCircleGeoJSON(lon, lat, radiusMi) {
      const steps = 64;
      const dLat = radiusMi / 69.0;
      const cosLat = Math.max(0.2, Math.cos((lat * Math.PI) / 180));
      const dLon = radiusMi / (69.0 * cosLat);
      const ring = [];
      for (let i = 0; i <= steps; i++) {
        const theta = (i / steps) * Math.PI * 2;
        ring.push([lon + Math.cos(theta) * dLon, lat + Math.sin(theta) * dLat]);
      }
      return {
        type: 'FeatureCollection',
        features: [{
          type: 'Feature',
          properties: {},
          geometry: { type: 'Polygon', coordinates: [ring] }
        }]
      };
    }

    function ensureZipLayers() {
      if (!map || !mapReady) return;
      const beforeRoute = map.getLayer('overview-casing')
        ? 'overview-casing'
        : (map.getLayer('overview-lines') ? 'overview-lines' : undefined);
      if (!map.getSource('zips-radius-source')) {
        map.addSource('zips-radius-source', {
          type: 'geojson',
          data: { type: 'FeatureCollection', features: [] }
        });
      }
      if (!map.getLayer('zips-radius-fill')) {
        map.addLayer({
          id: 'zips-radius-fill',
          type: 'fill',
          source: 'zips-radius-source',
          layout: { visibility: 'none' },
          paint: {
            'fill-color': '#2563eb',
            'fill-opacity': 0.06
          }
        }, beforeRoute);
      }
      if (!map.getLayer('zips-radius-line')) {
        map.addLayer({
          id: 'zips-radius-line',
          type: 'line',
          source: 'zips-radius-source',
          layout: { visibility: 'none' },
          paint: {
            'line-color': '#2563eb',
            'line-dasharray': [4, 4],
            'line-width': 2,
            'line-opacity': 0.7
          }
        }, beforeRoute);
      }
      if (!map.getSource('zips-source')) {
        map.addSource('zips-source', {
          type: 'geojson',
          data: { type: 'FeatureCollection', features: [] }
        });
      }
      if (!map.getLayer('zips-dots')) {
        map.addLayer({
          id: 'zips-dots',
          type: 'circle',
          source: 'zips-source',
          layout: { visibility: zipsLayerVisible ? 'visible' : 'none' },
          paint: {
            'circle-color': '#4f46e5',
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 6, 2.5, 10, 4, 13, 5],
            'circle-stroke-color': '#ffffff',
            'circle-stroke-width': 1.5,
            'circle-opacity': 0.85
          }
        });
      }
      if (!map.getLayer('zips-labels')) {
        map.addLayer({
          id: 'zips-labels',
          type: 'symbol',
          source: 'zips-source',
          layout: {
            visibility: zipsLayerVisible ? 'visible' : 'none',
            'text-field': ['get', 'zip'],
            'text-font': ['Noto Sans Bold'],
            'text-size': ['interpolate', ['linear'], ['zoom'], 7, 10, 10, 12, 13, 13],
            'text-offset': [0, 1.05],
            'text-anchor': 'top',
            'text-allow-overlap': false,
            'text-padding': 6
          },
          paint: {
            'text-color': '#312e81',
            'text-halo-color': '#ffffff',
            'text-halo-width': 2
          }
        });
      }
      if (!zipsHandlersBound) {
        zipsHandlersBound = true;
        ['zips-dots', 'zips-labels'].forEach(function (lid) {
          map.on('mouseenter', lid, function (e) {
            if (!e.features || !e.features.length) return;
            const p = e.features[0].properties || {};
            map.getCanvas().style.cursor = 'pointer';
            if (!hoverPopup) {
              hoverPopup = new window.maplibregl.Popup({ closeButton: false, closeOnClick: false, offset: 10 });
            }
            const span = document.createElement('span');
            span.className = 'route-name-label';
            span.textContent = 'ZIP ' + (p.zip || '') + ' · Click to filter';
            hoverPopup.setLngLat(e.lngLat).setDOMContent(span).addTo(map);
          });
          map.on('mouseleave', lid, function () {
            map.getCanvas().style.cursor = '';
            if (hoverPopup) hoverPopup.remove();
          });
          map.on('click', lid, function (e) {
            if (!e.features || !e.features.length) return;
            const p = e.features[0].properties || {};
            if (p.zip && typeof config.onZipSelect === 'function') {
              config.onZipSelect(String(p.zip));
            }
          });
        });
      }
    }

    function applyActiveZipHighlight() {
      if (!map || !mapReady) return;
      const activeZip = activeZipState && activeZipState.zip ? String(activeZipState.zip) : '';
      if (map.getLayer('zips-dots')) {
        map.setPaintProperty('zips-dots', 'circle-color',
          activeZip ? ['case', ['==', ['get', 'zip'], activeZip], '#2563eb', '#4f46e5'] : '#4f46e5'
        );
        map.setPaintProperty('zips-dots', 'circle-radius',
          activeZip
            ? ['interpolate', ['linear'], ['zoom'],
                6, ['case', ['==', ['get', 'zip'], activeZip], 6.5, 2.5],
                10, ['case', ['==', ['get', 'zip'], activeZip], 7.5, 4],
                13, ['case', ['==', ['get', 'zip'], activeZip], 8.5, 5]
              ]
            : ['interpolate', ['linear'], ['zoom'], 6, 2.5, 10, 4, 13, 5]
        );
      }
      if (map.getLayer('zips-labels')) {
        map.setPaintProperty('zips-labels', 'text-color',
          activeZip ? ['case', ['==', ['get', 'zip'], activeZip], '#1d4ed8', '#312e81'] : '#312e81'
        );
      }
    }

    function syncZipsLayerToMap() {
      if (!map || !mapReady) return;
      ensureZipLayers();
      if (zipsLayerVisible && !zipsGeoJsonCache && !zipsFetching) {
        zipsFetching = true;
        fetch('/data/zips.json')
          .then(function (r) {
            if (!r.ok) throw new Error('HTTP ' + r.status);
            return r.json();
          })
          .then(function (data) {
            zipsFetching = false;
            if (!data || destroyed) return;
            const features = [];
            Object.keys(data).forEach(function (zip) {
              const coord = data[zip];
              if (Array.isArray(coord) && coord.length >= 2) {
                features.push({
                  type: 'Feature',
                  geometry: { type: 'Point', coordinates: [coord[0], coord[1]] },
                  properties: { zip: zip }
                });
              }
            });
            zipsGeoJsonCache = { type: 'FeatureCollection', features: features };
            if (map && mapReady && map.getSource('zips-source')) {
              map.getSource('zips-source').setData(zipsGeoJsonCache);
            }
            if (typeof config.onLayerLoaded === 'function') {
              config.onLayerLoaded('zips');
            }
          })
          .catch(function (err) {
            zipsFetching = false;
            if (!destroyed && typeof config.onLayerError === 'function') {
              config.onLayerError('zips', (err && err.message) ? String(err.message) : 'Network error');
            }
          });
      }
      const vis = zipsLayerVisible ? 'visible' : 'none';
      ['zips-dots', 'zips-labels'].forEach(function (lid) {
        if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', vis);
      });
      applyActiveZipHighlight();
    }

    function syncZipRadiusToMap() {
      if (!map || !mapReady) return;
      ensureZipLayers();
      const src = map.getSource('zips-radius-source');
      const hasRadius = Boolean(activeZipState && activeZipState.radiusMi > 0);
      if (src) {
        src.setData(hasRadius
          ? buildRadiusCircleGeoJSON(activeZipState.lon, activeZipState.lat, activeZipState.radiusMi)
          : { type: 'FeatureCollection', features: [] }
        );
      }
      const vis = hasRadius ? 'visible' : 'none';
      ['zips-radius-fill', 'zips-radius-line'].forEach(function (lid) {
        if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', vis);
      });
      applyActiveZipHighlight();
    }

    function forEachCoord(geom, cb) {
      if (!geom || !Array.isArray(geom.coordinates)) return;
      if (geom.type === 'Point') {
        cb(geom.coordinates);
      } else if (geom.type === 'LineString' || geom.type === 'MultiPoint') {
        geom.coordinates.forEach(cb);
      } else if (geom.type === 'Polygon' || geom.type === 'MultiLineString') {
        geom.coordinates.forEach(function (ring) {
          if (Array.isArray(ring)) ring.forEach(cb);
        });
      } else if (geom.type === 'MultiPolygon') {
        geom.coordinates.forEach(function (poly) {
          if (Array.isArray(poly)) {
            poly.forEach(function (ring) {
              if (Array.isArray(ring)) ring.forEach(cb);
            });
          }
        });
      }
    }

    function featureCenter(geom) {
      if (!geom) return null;
      if (geom.type === 'LineString' && Array.isArray(geom.coordinates) && geom.coordinates.length > 0) {
        return geom.coordinates[Math.floor(geom.coordinates.length / 2)];
      }
      let minLon = Infinity, minLat = Infinity, maxLon = -Infinity, maxLat = -Infinity;
      forEachCoord(geom, function (c) {
        if (Array.isArray(c) && c.length >= 2 && typeof c[0] === 'number' && typeof c[1] === 'number') {
          if (c[0] < minLon) minLon = c[0];
          if (c[1] < minLat) minLat = c[1];
          if (c[0] > maxLon) maxLon = c[0];
          if (c[1] > maxLat) maxLat = c[1];
        }
      });
      if (!Number.isFinite(minLon) || !Number.isFinite(minLat)) return null;
      return [(minLon + maxLon) * 0.5, (minLat + maxLat) * 0.5];
    }

    function buildDeadZoneCentroids(fc) {
      const features = [];
      if (!fc || !Array.isArray(fc.features)) {
        return { type: 'FeatureCollection', features: features };
      }
      fc.features.forEach(function (f) {
        if (!f || !f.geometry) return;
        const p = f.properties || {};
        if (p.severity !== 'no_service') return;
        const mid = featureCenter(f.geometry);
        if (!mid || mid.length < 2) return;
        features.push({
          type: 'Feature',
          geometry: { type: 'Point', coordinates: [mid[0], mid[1]] },
          properties: p
        });
      });
      return { type: 'FeatureCollection', features: features };
    }

    function computeDeadZonesBounds(fc) {
      if (!fc || !Array.isArray(fc.features) || fc.features.length === 0) return null;
      const preferred = fc.features.filter(function (f) {
        return f && f.properties && f.properties.severity === 'no_service';
      });
      const list = preferred.length > 0 ? preferred : fc.features;
      let minLon = Infinity, minLat = Infinity, maxLon = -Infinity, maxLat = -Infinity;
      list.forEach(function (f) {
        forEachCoord(f && f.geometry, function (c) {
          if (Array.isArray(c) && c.length >= 2 && typeof c[0] === 'number' && typeof c[1] === 'number') {
            if (c[0] < minLon) minLon = c[0];
            if (c[1] < minLat) minLat = c[1];
            if (c[0] > maxLon) maxLon = c[0];
            if (c[1] > maxLat) maxLat = c[1];
          }
        });
      });
      if (!Number.isFinite(minLon) || !Number.isFinite(minLat)) return null;
      const padLon = Math.max(0.08, (maxLon - minLon) * 0.08);
      const padLat = Math.max(0.08, (maxLat - minLat) * 0.08);
      return [[minLon - padLon, minLat - padLat], [maxLon + padLon, maxLat + padLat]];
    }

    function bindDeadZoneHover(layerId) {
      map.on('mouseenter', layerId, function (e) {
        map.getCanvas().style.cursor = 'pointer';
        if (hoverPopup && e.features && e.features.length > 0) {
          const p = e.features[0].properties || {};
          const wrap = document.createElement('div');
          wrap.className = 'place-hover-card';
          const titleEl = document.createElement('div');
          titleEl.className = 'place-hover-title';
          titleEl.textContent = p.severity === 'no_service'
            ? '📵 No 4G/5G Coverage Zone'
            : '📶 Weak / Single-Carrier Zone';
          wrap.appendChild(titleEl);
          const sumEl = document.createElement('div');
          sumEl.className = 'place-hover-summary';
          const parts = [];
          if (p.area_sq_mi) parts.push('~' + p.area_sq_mi + ' sq mi');
          parts.push('FCC BDC (H3 Res 7)');
          if (p.fetched_on) parts.push('collected ' + p.fetched_on);
          sumEl.textContent = parts.join(' · ');
          wrap.appendChild(sumEl);
          hoverPopup.setLngLat(e.lngLat).setDOMContent(wrap).addTo(map);
        }
      });
      map.on('mousemove', layerId, function (e) {
        if (hoverPopup && hoverPopup.isOpen()) {
          hoverPopup.setLngLat(e.lngLat);
        }
      });
      map.on('mouseleave', layerId, function () {
        map.getCanvas().style.cursor = '';
        if (hoverPopup) hoverPopup.remove();
      });
    }

    function ensureDeadZonesLayers() {
      if (!map || !mapReady) return;
      if (!map.getSource('cell-dead-zones-source')) {
        map.addSource('cell-dead-zones-source', {
          type: 'geojson',
          data: deadZonesGeoJsonCache || { type: 'FeatureCollection', features: [] }
        });
      }
      if (!map.getSource('cell-dead-zones-centroids-source')) {
        map.addSource('cell-dead-zones-centroids-source', {
          type: 'geojson',
          data: buildDeadZoneCentroids(deadZonesGeoJsonCache)
        });
      }
      if (!map.getLayer('cell-dead-zones-fill')) {
        map.addLayer({
          id: 'cell-dead-zones-fill',
          type: 'fill',
          source: 'cell-dead-zones-source',
          filter: ['in', ['geometry-type'], ['literal', ['Polygon', 'MultiPolygon']]],
          layout: {
            visibility: deadZonesLayerVisible ? 'visible' : 'none'
          },
          paint: {
            'fill-color': [
              'match',
              ['get', 'severity'],
              'no_service', '#e11d48',
              '#9333ea'
            ],
            'fill-opacity': [
              'match',
              ['get', 'severity'],
              'no_service', 0.28,
              0.16
            ]
          }
        });
        bindDeadZoneHover('cell-dead-zones-fill');
      }
      if (!map.getLayer('cell-dead-zones-outline')) {
        map.addLayer({
          id: 'cell-dead-zones-outline',
          type: 'line',
          source: 'cell-dead-zones-source',
          filter: ['in', ['geometry-type'], ['literal', ['Polygon', 'MultiPolygon']]],
          layout: {
            visibility: deadZonesLayerVisible ? 'visible' : 'none',
            'line-cap': 'round',
            'line-join': 'round'
          },
          paint: {
            'line-color': [
              'match',
              ['get', 'severity'],
              'no_service', '#be123c',
              '#7e22ce'
            ],
            'line-width': ['interpolate', ['linear'], ['zoom'], 6, 0.8, 11, 1.8],
            'line-opacity': [
              'match',
              ['get', 'severity'],
              'no_service', 0.78,
              0.45
            ]
          }
        });
      }
      if (!map.getLayer('cell-dead-zones-pins')) {
        map.addLayer({
          id: 'cell-dead-zones-pins',
          type: 'circle',
          source: 'cell-dead-zones-centroids-source',
          maxzoom: 10,
          layout: {
            visibility: deadZonesLayerVisible ? 'visible' : 'none'
          },
          paint: {
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 5, 4, 9, 6],
            'circle-color': '#e11d48',
            'circle-stroke-width': 2,
            'circle-stroke-color': '#ffffff',
            'circle-opacity': 0.92
          }
        });
        bindDeadZoneHover('cell-dead-zones-pins');
      }
    }

    function syncDeadZonesLayerToMap() {
      if (!map || !mapReady) return;
      ensureDeadZonesLayers();
      if (deadZonesLayerVisible && !deadZonesGeoJsonCache && !deadZonesFetching) {
        deadZonesFetching = true;
        fetch('/data/cell-dead-zones.geojson')
          .then(function (r) {
            if (!r.ok) throw new Error('HTTP ' + r.status);
            return r.json();
          })
          .then(function (data) {
            deadZonesFetching = false;
            if (!data || destroyed) return;
            deadZonesGeoJsonCache = data;
            if (map && mapReady && map.getSource('cell-dead-zones-source')) {
              map.getSource('cell-dead-zones-source').setData(data);
            }
            if (map && mapReady && map.getSource('cell-dead-zones-centroids-source')) {
              map.getSource('cell-dead-zones-centroids-source').setData(buildDeadZoneCentroids(data));
            }
            if (pendingFitDeadZones) {
              pendingFitDeadZones = false;
              const dzBounds = computeDeadZonesBounds(data);
              if (dzBounds && adapter && typeof adapter.fitBounds === 'function') {
                adapter.fitBounds(dzBounds);
              }
            }
            if (typeof config.onLayerLoaded === 'function') {
              config.onLayerLoaded('dead_zones');
            }
          })
          .catch(function (err) {
            deadZonesFetching = false;
            pendingFitDeadZones = false;
            if (!destroyed && typeof config.onLayerError === 'function') {
              config.onLayerError('dead_zones', (err && err.message) ? String(err.message) : 'Network error');
            }
          });
      }
      const vis = deadZonesLayerVisible ? 'visible' : 'none';
      ['cell-dead-zones-fill', 'cell-dead-zones-outline', 'cell-dead-zones-pins'].forEach(function (lid) {
        if (map.getLayer(lid)) {
          map.setLayoutProperty(lid, 'visibility', vis);
        }
      });
      if (deadZonesLayerVisible) {
        // Place areal FCC coverage zones beneath route strokes so roads stay legible.
        const beforeRoute = map.getLayer('overview-casing')
          ? 'overview-casing'
          : (map.getLayer('overview-lines') ? 'overview-lines' : undefined);
        if (map.getLayer('cell-dead-zones-fill')) {
          try { map.moveLayer('cell-dead-zones-fill', beforeRoute); } catch (_) {}
        }
        if (map.getLayer('cell-dead-zones-outline')) {
          try { map.moveLayer('cell-dead-zones-outline', beforeRoute); } catch (_) {}
        }
        if (map.getLayer('cell-dead-zones-pins')) {
          try { map.moveLayer('cell-dead-zones-pins'); } catch (_) {}
        }
      }
      if (fuelLayerVisible && map.getLayer('fuel-stops-circles')) {
        try { map.moveLayer('fuel-stops-circles'); } catch (_) {}
      }
      if (repairLayerVisible && map.getLayer('repair-shops-circles')) {
        try { map.moveLayer('repair-shops-circles'); } catch (_) {}
      }
    }

    function ensureRepairLayers() {
      if (!map || !mapReady) return;
      if (!map.getSource('repair-shops-source')) {
        map.addSource('repair-shops-source', {
          type: 'geojson',
          data: repairGeoJsonCache || { type: 'FeatureCollection', features: [] }
        });
      }
      if (!map.getLayer('repair-shops-circles')) {
        map.addLayer({
          id: 'repair-shops-circles',
          type: 'circle',
          source: 'repair-shops-source',
          layout: { visibility: repairLayerVisible ? 'visible' : 'none' },
          paint: {
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 6, 5.5, 10, 8, 13, 10.5],
            'circle-color': [
              'match',
              ['get', 'tire_service'],
              'confirmed', '#0d9488',
              'confirmed — loose wheels only', '#0284c7',
              '#4f46e5'
            ],
            'circle-stroke-color': '#ffffff',
            'circle-stroke-width': 2
          }
        });
        map.on('mouseenter', 'repair-shops-circles', function (e) {
          map.getCanvas().style.cursor = 'pointer';
          if (hoverPopup && e.features && e.features.length > 0) {
            const f = e.features[0];
            const props = f.properties || {};
            const wrap = document.createElement('div');
            wrap.className = 'place-hover-card';
            const titleEl = document.createElement('div');
            titleEl.className = 'place-hover-title';
            titleEl.textContent = '🔧 ' + (props.name || 'Repair Shop') + (props.town ? ' — ' + props.town : '');
            wrap.appendChild(titleEl);
            const subEl = document.createElement('div');
            subEl.className = 'place-hover-summary';
            if (props.tire_service === 'confirmed') {
              subEl.textContent = 'Tire service confirmed · ' + (props.type || 'Motorcycle repair');
            } else if (props.tire_service && props.tire_service.indexOf('confirmed') === 0) {
              subEl.textContent = 'Tire service: ' + props.tire_service;
            } else {
              subEl.textContent = props.type || 'Motorcycle repair (call for tires)';
            }
            wrap.appendChild(subEl);
            const coords = f.geometry && f.geometry.coordinates ? f.geometry.coordinates : e.lngLat;
            hoverPopup.setLngLat(coords).setDOMContent(wrap).addTo(map);
          }
        });
        map.on('mouseleave', 'repair-shops-circles', function () {
          map.getCanvas().style.cursor = '';
          if (hoverPopup) hoverPopup.remove();
        });
      }
    }

    function syncRepairLayerToMap() {
      if (!map || !mapReady) return;
      ensureRepairLayers();
      if (repairLayerVisible && !repairGeoJsonCache && !repairFetching) {
        repairFetching = true;
        fetch('/data/repair-shops.geojson')
          .then(function (r) {
            if (!r.ok) throw new Error('HTTP ' + r.status);
            return r.json();
          })
          .then(function (data) {
            repairFetching = false;
            if (!data || destroyed) return;
            repairGeoJsonCache = data;
            if (map && mapReady && map.getSource('repair-shops-source')) {
              map.getSource('repair-shops-source').setData(data);
            }
            if (typeof config.onLayerLoaded === 'function') {
              config.onLayerLoaded('repair');
            }
          })
          .catch(function (err) {
            repairFetching = false;
            if (!destroyed && typeof config.onLayerError === 'function') {
              config.onLayerError('repair', (err && err.message) ? String(err.message) : 'Network error');
            }
          });
      }
      if (map.getLayer('repair-shops-circles')) {
        map.setLayoutProperty('repair-shops-circles', 'visibility', repairLayerVisible ? 'visible' : 'none');
        if (repairLayerVisible) {
          try { map.moveLayer('repair-shops-circles'); } catch (_) {}
        }
      }
    }

    function setRoutesVisible(vis) {
      routesLayerVisible = !!vis;
      if (map && mapReady) {
        const v = routesLayerVisible ? 'visible' : 'none';
        [
          'overview-casing',
          'overview-lines',
          'overview-lines-dirt',
          'selection-casing',
          'selection-line',
          'selection-line-dirt'
        ].forEach(function (lid) {
          if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', v);
        });
      }
    }

    function setHillCountryVisible(vis) {
      hillCountryVisible = !!vis;
      if (map && mapReady) {
        const v = hillCountryVisible ? 'visible' : 'none';
        ['hill-country-fill', 'hill-country-halo', 'hill-country-line'].concat(dynamicOverlayLayerIds).forEach(function (lid) {
          if (map.getLayer(lid)) map.setLayoutProperty(lid, 'visibility', v);
        });
      }
      syncHillCountryButton();
    }

    let hillCountryBtn = null;
    function syncHillCountryButton() {
      if (!hillCountryBtn) return;
      hillCountryBtn.setAttribute('aria-pressed', hillCountryVisible ? 'true' : 'false');
      hillCountryBtn.classList.toggle('is-active', hillCountryVisible);
    }

    function initMapInstance() {
      if (destroyed || !window.maplibregl) return;

      const maplibregl = window.maplibregl;
      map = new maplibregl.Map({
        container: container,
        style: buildInitialStyle(),
        center: [-98.35, 30.45],
        zoom: 8,
        maxPitch: 60,
        attributionControl: false
      });

      // Compatibility helpers for automated inspection & controls
      map.setView = function (latlng, zoom) {
        if (!selectionState) userPannedOverview = true;
        else userPannedSelection = true;
        map.jumpTo({ center: [latlng[1], latlng[0]], zoom: zoom });
      };
      const origPanBy = map.panBy.bind(map);
      map.panBy = function (offset, opts) {
        return origPanBy(offset, Object.assign({ animate: false }, opts || {}));
      };
      map.latLngToContainerPoint = function (latlng) {
        return map.project([latlng[1], latlng[0]]);
      };
      map.eachLayer = function (cb) {
        if (typeof cb !== 'function') return;
        overviewMap.forEach(function (entry) {
          cb({
            feature: entry.feature,
            options: {
              color: entry.color,
              weight: 2.5,
              opacity: selectionState ? 0.18 : 0.88
            }
          });
        });
        if (selectionState && selectionState.feature) {
          cb({
            feature: selectionState.feature,
            options: {
              color: (selectionState.feature.properties && selectionState.feature.properties.color) || '#2563eb',
              weight: 6,
              opacity: 1.0
            }
          });
        }
      };

      // Controls
      var isNarrowMap = typeof window !== 'undefined' && window.innerWidth < 900;
      map.addControl(new maplibregl.AttributionControl({ compact: isNarrowMap }), 'top-right');
      if (isNarrowMap) {
        var collapseAttribOnce = function () {
          var attribEl = map.getContainer().querySelector('.maplibregl-ctrl-attrib.maplibregl-compact-show');
          if (attribEl) {
            attribEl.classList.remove('maplibregl-compact-show');
            attribEl.removeAttribute('open');
            map.off('sourcedata', collapseAttribOnce);
            map.off('styledata', collapseAttribOnce);
            map.off('idle', collapseAttribOnce);
          }
        };
        collapseAttribOnce();
        map.on('sourcedata', collapseAttribOnce);
        map.on('styledata', collapseAttribOnce);
        map.on('idle', collapseAttribOnce);
      }
      map.addControl(new maplibregl.NavigationControl({ showCompass: true, visualizePitch: true }), 'top-left');

      // Custom Layer Control (top-right)
      const layersControl = {
        onAdd: function () {
          const wrap = document.createElement('div');
          wrap.className = 'maplibregl-ctrl maplibregl-ctrl-group maplibre-layers-ctrl';
          const toggleBtn = document.createElement('button');
          toggleBtn.type = 'button';
          toggleBtn.className = 'maplibre-layers-toggle';
          toggleBtn.title = 'Map layers';
          toggleBtn.setAttribute('aria-label', 'Map layers');
          toggleBtn.setAttribute('aria-expanded', 'false');
          toggleBtn.innerHTML = '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/></svg>';

          const panel = document.createElement('div');
          panel.className = 'maplibre-layers-panel';
          panel.hidden = true;

          const baseHeading = document.createElement('div');
          baseHeading.className = 'maplibre-layers-heading';
          baseHeading.textContent = 'Basemap';
          panel.appendChild(baseHeading);

          BASEMAPS.forEach(function (bm) {
            const lbl = document.createElement('label');
            lbl.className = 'maplibre-layers-item';
            const radio = document.createElement('input');
            radio.type = 'radio';
            radio.name = 'maplibre-basemap';
            radio.checked = bm.id === activeBasemap;
            radio.addEventListener('change', function () {
              if (radio.checked) setBasemap(bm.id);
            });
            const span = document.createElement('span');
            span.textContent = bm.label || bm.id;
            lbl.appendChild(radio);
            lbl.appendChild(span);
            panel.appendChild(lbl);
          });

          const sep = document.createElement('div');
          sep.className = 'maplibre-layers-sep';
          panel.appendChild(sep);

          const ovHeading = document.createElement('div');
          ovHeading.className = 'maplibre-layers-heading';
          ovHeading.textContent = 'Overlays';
          panel.appendChild(ovHeading);

          // Routes overlay
          const rtLbl = document.createElement('label');
          rtLbl.className = 'maplibre-layers-item';
          const rtChk = document.createElement('input');
          rtChk.type = 'checkbox';
          rtChk.checked = routesLayerVisible;
          rtChk.addEventListener('change', function () {
            setRoutesVisible(rtChk.checked);
          });
          const rtSpan = document.createElement('span');
          rtSpan.textContent = 'Routes';
          rtLbl.appendChild(rtChk);
          rtLbl.appendChild(rtSpan);
          panel.appendChild(rtLbl);

          // Hill Country overlay
          const hcLbl = document.createElement('label');
          hcLbl.className = 'maplibre-layers-item';
          const hcChk = document.createElement('input');
          hcChk.type = 'checkbox';
          hcChk.checked = hillCountryVisible;
          hcChk.addEventListener('change', function () {
            setHillCountryVisible(hcChk.checked);
          });
          const hcSpan = document.createElement('span');
          hcSpan.textContent = 'Hill Country Boundary';
          hcLbl.appendChild(hcChk);
          hcLbl.appendChild(hcSpan);
          panel.appendChild(hcLbl);

          // Precipitation radar overlay
          const radLbl = document.createElement('label');
          radLbl.className = 'maplibre-layers-item';
          const radChk = document.createElement('input');
          radChk.type = 'checkbox';
          radChk.checked = radarVisible;
          radChk.addEventListener('change', function () {
            radarVisible = radChk.checked;
            if (radarVisible) {
              if (!radarTileUrl) refreshRadarFrame();
              if (!radarTimer) {
                radarTimer = setInterval(refreshRadarFrame, 10 * 60 * 1000);
              }
            } else if (radarTimer) {
              clearInterval(radarTimer);
              radarTimer = null;
            }
            syncRadarToMap();
          });
          const radSpan = document.createElement('span');
          radSpan.textContent = 'Precipitation radar';
          radLbl.appendChild(radChk);
          radLbl.appendChild(radSpan);
          panel.appendChild(radLbl);

          // Fuel stops overlay (OSM)
          const fuelRow = document.createElement('div');
          fuelRow.className = 'maplibre-layers-item-row';
          const fuelLbl = document.createElement('label');
          fuelLbl.className = 'maplibre-layers-item';
          const fuelChk = document.createElement('input');
          fuelChk.type = 'checkbox';
          fuelChk.checked = fuelLayerVisible;
          fuelChk.addEventListener('change', function () {
            fuelLayerVisible = fuelChk.checked;
            syncFuelLayerToMap();
          });
          const fuelSpan = document.createElement('span');
          fuelSpan.textContent = '⛽ Fuel Stops';
          fuelLbl.appendChild(fuelChk);
          fuelLbl.appendChild(fuelSpan);
          const fuelSrc = document.createElement('a');
          fuelSrc.className = 'maplibre-layer-src-link';
          fuelSrc.href = 'https://www.openstreetmap.org/copyright';
          fuelSrc.target = '_blank';
          fuelSrc.rel = 'noopener noreferrer';
          fuelSrc.textContent = 'OSM ↗';
          fuelSrc.title = 'OpenStreetMap official license & data';
          fuelRow.appendChild(fuelLbl);
          fuelRow.appendChild(fuelSrc);
          panel.appendChild(fuelRow);

          // FCC Cell Dead Zones overlay
          const dzRow = document.createElement('div');
          dzRow.className = 'maplibre-layers-item-row';
          const dzLbl = document.createElement('label');
          dzLbl.className = 'maplibre-layers-item';
          const dzChk = document.createElement('input');
          dzChk.type = 'checkbox';
          dzChk.checked = deadZonesLayerVisible;
          dzChk.addEventListener('change', function () {
            deadZonesLayerVisible = dzChk.checked;
            syncDeadZonesLayerToMap();
          });
          const dzSpan = document.createElement('span');
          dzSpan.textContent = '📵 Cell Dead Zones';
          dzLbl.appendChild(dzChk);
          dzLbl.appendChild(dzSpan);
          const dzSrc = document.createElement('a');
          dzSrc.className = 'maplibre-layer-src-link';
          dzSrc.href = 'https://broadbandmap.fcc.gov/location-summary/mobile';
          dzSrc.target = '_blank';
          dzSrc.rel = 'noopener noreferrer';
          dzSrc.textContent = 'FCC ↗';
          dzSrc.title = 'Official FCC National Broadband Map (Mobile)';
          dzRow.appendChild(dzLbl);
          dzRow.appendChild(dzSrc);
          panel.appendChild(dzRow);

          // Motorcycle Repair & Service overlay
          const repairRow = document.createElement('div');
          repairRow.className = 'maplibre-layers-item-row';
          const repairLbl = document.createElement('label');
          repairLbl.className = 'maplibre-layers-item';
          const repairChk = document.createElement('input');
          repairChk.type = 'checkbox';
          repairChk.checked = repairLayerVisible;
          repairChk.addEventListener('change', function () {
            repairLayerVisible = repairChk.checked;
            syncRepairLayerToMap();
          });
          const repairSpan = document.createElement('span');
          repairSpan.textContent = '🔧 Repair & Service';
          repairLbl.appendChild(repairChk);
          repairLbl.appendChild(repairSpan);
          repairRow.appendChild(repairLbl);
          panel.appendChild(repairRow);

          const srcFooter = document.createElement('div');
          srcFooter.className = 'maplibre-layers-footer';
          const allSrcLink = document.createElement('a');
          allSrcLink.href = '/sources/';
          allSrcLink.textContent = 'All data sources & attribution →';
          srcFooter.appendChild(allSrcLink);
          panel.appendChild(srcFooter);

          toggleBtn.addEventListener('click', function (e) {
            e.stopPropagation();
            const open = !panel.hidden;
            panel.hidden = open;
            toggleBtn.setAttribute('aria-expanded', open ? 'false' : 'true');
            hcChk.checked = hillCountryVisible;
            rtChk.checked = routesLayerVisible;
            fuelChk.checked = fuelLayerVisible;
            dzChk.checked = deadZonesLayerVisible;
            repairChk.checked = repairLayerVisible;
          });

          wrap.appendChild(toggleBtn);
          wrap.appendChild(panel);
          return wrap;
        },
        onRemove: function () {}
      };
      map.addControl(layersControl, 'top-right');

      // Locate button (top-left)
      const locateControl = {
        onAdd: function () {
          const wrap = document.createElement('div');
          wrap.className = 'maplibregl-ctrl maplibregl-ctrl-group';
          const btn = document.createElement('button');
          btn.type = 'button';
          btn.className = 'maplibre-control-locate';
          btn.title = 'Locate me on map';
          btn.setAttribute('aria-label', 'Locate me on map');
          btn.innerHTML = '<span class="locate-icon" aria-hidden="true">📍</span>';
          btn.addEventListener('click', function (e) {
            e.preventDefault();
            adapter.locateUser();
          });
          wrap.appendChild(btn);
          return wrap;
        },
        onRemove: function () {}
      };
      map.addControl(locateControl, 'top-left');

      // Map Key pill (bottom-left)
      const keyControl = {
        onAdd: function () {
          const key = document.createElement('div');
          key.className = 'maplibregl-ctrl map-key';
          const textRow = document.createElement('span');
          textRow.className = 'map-key-text';
          textRow.textContent = pendingLegendText;
          const legendRow = document.createElement('span');
          legendRow.className = 'map-key-legend';
          legendRow.setAttribute('aria-hidden', 'true');
          legendRow.innerHTML =
            '<span class="map-key-item"><span class="map-key-swatch-paved"></span>Paved</span>' +
            '<span class="map-key-item"><span class="map-key-swatch-dirt"></span>Dirt</span>' +
            '<span class="map-key-item"><span class="map-key-swatch-place"></span>Places</span>';
          key.appendChild(textRow);
          key.appendChild(legendRow);
          keyEl = key;
          keyTextEl = textRow;
          return key;
        },
        onRemove: function () {
          keyEl = null;
          keyTextEl = null;
        }
      };
      map.addControl(keyControl, 'bottom-left');

      // Tile loading status (top-left)
      const tileStatus = document.createElement('div');
      tileStatus.className = 'maplibregl-ctrl map-tile-status';
      tileStatus.setAttribute('role', 'status');
      tileStatus.textContent = 'Loading map…';
      tileStatus.hidden = true;
      map.addControl({ onAdd: function () { return tileStatus; }, onRemove: function () {} }, 'top-left');

      map.on('dataloading', function () {
        if (!mapReady) {
          tileStatus.hidden = false;
          tileStatus.textContent = 'Loading map…';
        }
      });

      map.on('sourcedata', function (e) {
        const expectedSource = activeBasemap === 'Atlas' ? 'ofm-openmaptiles' : 'bm-' + activeBasemap;
        if (e && e.sourceId === expectedSource && e.isSourceLoaded) {
          tileStatus.hidden = true;
        }
      });

      map.on('idle', function () {
        tileStatus.hidden = true;
      });

      map.on('load', function () {
        if (destroyed) return;
        tileStatus.hidden = true;

        // Stable anchor layer so radar-layer never depends on a state-specific overlay ID
        map.addSource('routes-anchor-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'routes-anchor',
          type: 'line',
          source: 'routes-anchor-src',
          paint: { 'line-opacity': 0 }
        });

        // Regional overlay boundary (populated dynamically from /data/states.json)
        map.addSource('hill-country-src', {
          type: 'geojson',
          data: emptyFC()
        });
        map.addLayer({
          id: 'hill-country-fill',
          type: 'fill',
          source: 'hill-country-src',
          paint: { 'fill-color': '#b45309', 'fill-opacity': 0.045 }
        });
        map.addLayer({
          id: 'hill-country-halo',
          type: 'line',
          source: 'hill-country-src',
          paint: { 'line-color': 'rgba(255,255,255,0.72)', 'line-width': 5, 'line-opacity': 0.85 }
        });
        map.addLayer({
          id: 'hill-country-line',
          type: 'line',
          source: 'hill-country-src',
          paint: { 'line-color': '#7c4a1e', 'line-width': 2.25, 'line-opacity': 0.88, 'line-dasharray': [4, 3] }
        });

        loadStatesManifest().then(function (manifest) {
          if (destroyed || !map || !manifest || !Array.isArray(manifest.states)) return;
          manifest.states.forEach(function (st) {
            if (!st || !Array.isArray(st.overlays)) return;
            st.overlays.forEach(function (ov) {
              if (!ov || !ov.url || !ov.id) return;
              fetch(ov.url)
                .then(function (r) { return r.ok ? r.json() : null; })
                .then(function (fc) {
                  if (destroyed || !map || !fc) return;
                  if (ov.id === 'hill-country') {
                    const src = map.getSource('hill-country-src');
                    if (src && typeof src.setData === 'function') src.setData(fc);
                    return;
                  }
                  const srcId = ov.id + '-src';
                  if (!map.getSource(srcId)) {
                    map.addSource(srcId, { type: 'geojson', data: fc });
                    const fillId = ov.id + '-fill';
                    const lineId = ov.id + '-line';
                    const vis = ov.default_visible === false ? 'none' : 'visible';
                    const before = map.getLayer('conditions-band') ? 'conditions-band' : undefined;
                    map.addLayer({ id: fillId, type: 'fill', source: srcId, layout: { visibility: vis }, paint: { 'fill-color': '#b45309', 'fill-opacity': 0.045 } }, before);
                    map.addLayer({ id: lineId, type: 'line', source: srcId, layout: { visibility: vis }, paint: { 'line-color': '#7c4a1e', 'line-width': 2.25, 'line-opacity': 0.88, 'line-dasharray': [4, 3] } }, before);
                    dynamicOverlayLayerIds.push(fillId, lineId);
                  }
                })
                .catch(function () {});
            });
          });
        });

        // Road Conditions (below routes!)
        map.addSource('conditions-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'conditions-band',
          type: 'line',
          source: 'conditions-src',
          paint: {
            'line-color': ['get', 'color'],
            'line-width': 11,
            'line-opacity': 0.22
          }
        });
        map.addLayer({
          id: 'conditions-active-halo',
          type: 'line',
          source: 'conditions-src',
          filter: ['==', ['get', '_condIdx'], -1],
          paint: {
            'line-color': ['get', 'color'],
            'line-width': 16,
            'line-opacity': 0.5
          },
          layout: { 'line-cap': 'round', 'line-join': 'round' }
        });
        map.addLayer({
          id: 'conditions-dots',
          type: 'line',
          source: 'conditions-src',
          paint: {
            'line-color': '#641e16',
            'line-width': 2.5,
            'line-opacity': 0.9,
            'line-dasharray': [0.5, 2.5]
          },
          layout: { 'line-cap': 'round' }
        });
        if (isHeroMap) {
          if (!map.hasImage('condition-warn-icon')) {
            const c = document.createElement('canvas');
            c.width = 40;
            c.height = 40;
            const ctx = c.getContext('2d');
            if (ctx) {
              ctx.beginPath();
              ctx.moveTo(20, 4);
              ctx.lineTo(37, 35);
              ctx.lineTo(3, 35);
              ctx.closePath();
              ctx.fillStyle = '#f39c12';
              ctx.fill();
              ctx.lineWidth = 2;
              ctx.strokeStyle = '#78350f';
              ctx.stroke();
              ctx.fillStyle = '#1a1a1a';
              ctx.font = '900 20px sans-serif';
              ctx.textAlign = 'center';
              ctx.textBaseline = 'middle';
              ctx.fillText('!', 20, 25);
              map.addImage('condition-warn-icon', ctx.getImageData(0, 0, 40, 40), { pixelRatio: 2 });
            }
          }
          map.addSource('conditions-icons-src', { type: 'geojson', data: emptyFC() });
          map.addLayer({
            id: 'conditions-icons',
            type: 'symbol',
            source: 'conditions-icons-src',
            layout: {
              'icon-image': 'condition-warn-icon',
              'icon-allow-overlap': false,
              'icon-padding': 6
            }
          });
          map.on('click', 'conditions-icons', function (e) {
            if (!e.features || !e.features.length) return;
            const idx = e.features[0].properties && Number(e.features[0].properties._condIdx);
            const entry = Number.isFinite(idx) ? conditionEntries[idx] : null;
            if (!entry) return;
            if (activeConditionEntry === entry && activeConditionPopup && activeConditionPopup.isOpen()) {
              closeConditionPopup();
            } else {
              openConditionPopup(entry);
            }
          });
          map.on('mouseenter', 'conditions-icons', function () { map.getCanvas().style.cursor = 'pointer'; });
          map.on('mouseleave', 'conditions-icons', function () { map.getCanvas().style.cursor = ''; });
        }

        // Overview Routes (cased solid paved + cased dashed dirt)
        map.addSource('overview-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'overview-casing',
          type: 'line',
          source: 'overview-src',
          layout: { 'line-join': 'round', 'line-cap': 'round' },
          paint: {
            'line-color': '#ffffff',
            'line-width': OVERVIEW_CASING_WIDTH_NORMAL,
            'line-opacity': 0.88
          }
        });
        map.addLayer({
          id: 'overview-lines',
          type: 'line',
          source: 'overview-src',
          filter: ['!=', ['get', 'is_dirt'], true],
          layout: { 'line-join': 'round', 'line-cap': 'round' },
          paint: {
            'line-color': ['coalesce', ['get', 'color'], '#2563eb'],
            'line-width': OVERVIEW_WIDTH_NORMAL,
            'line-opacity': 0.88
          }
        });
        map.addLayer({
          id: 'overview-lines-dirt',
          type: 'line',
          source: 'overview-src',
          filter: ['==', ['get', 'is_dirt'], true],
          layout: { 'line-join': 'round', 'line-cap': 'butt' },
          paint: {
            'line-color': ['coalesce', ['get', 'color'], '#9A3412'],
            'line-width': OVERVIEW_WIDTH_NORMAL,
            'line-opacity': 0.9,
            'line-dasharray': [2.2, 1.8]
          }
        });

        // Selected Route / Place (cased solid paved + cased dashed dirt)
        map.addSource('selection-line-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'selection-casing',
          type: 'line',
          source: 'selection-line-src',
          layout: { 'line-join': 'round', 'line-cap': 'round' },
          paint: {
            'line-color': '#ffffff',
            'line-width': ['interpolate', ['linear'], ['zoom'], 6, 9, 11, 12],
            'line-opacity': 0.95
          }
        });
        map.addLayer({
          id: 'selection-line',
          type: 'line',
          source: 'selection-line-src',
          filter: ['!=', ['get', 'is_dirt'], true],
          layout: { 'line-join': 'round', 'line-cap': 'round' },
          paint: {
            'line-color': ['coalesce', ['get', 'color'], '#2563eb'],
            'line-width': ['interpolate', ['linear'], ['zoom'], 6, 5.2, 11, 7.2],
            'line-opacity': 1.0
          }
        });
        map.addLayer({
          id: 'selection-line-dirt',
          type: 'line',
          source: 'selection-line-src',
          filter: ['==', ['get', 'is_dirt'], true],
          layout: { 'line-join': 'round', 'line-cap': 'butt' },
          paint: {
            'line-color': ['coalesce', ['get', 'color'], '#9A3412'],
            'line-width': ['interpolate', ['linear'], ['zoom'], 6, 5.2, 11, 7.2],
            'line-opacity': 1.0,
            'line-dasharray': [2.4, 1.6]
          }
        });

        map.addSource('selection-point-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'selection-point',
          type: 'circle',
          source: 'selection-point-src',
          paint: {
            'circle-radius': 12,
            'circle-color': '#fbbf24',
            'circle-stroke-color': '#f59e0b',
            'circle-stroke-width': 3,
            'circle-opacity': 0.9
          }
        });

        // User location accuracy ring
        map.addSource('user-accuracy-src', { type: 'geojson', data: emptyFC() });
        map.addLayer({
          id: 'user-accuracy-circle',
          type: 'circle',
          source: 'user-accuracy-src',
          paint: {
            'circle-radius': 24,
            'circle-color': '#3b82f6',
            'circle-opacity': 0.15,
            'circle-stroke-color': '#2563eb',
            'circle-stroke-width': 1
          }
        });

        // Places with native WebGL clustering
        map.addSource('places-src', {
          type: 'geojson',
          data: emptyFC(),
          cluster: true,
          clusterMaxZoom: 13,
          clusterRadius: 40
        });
        map.addLayer({
          id: 'places-clusters',
          type: 'circle',
          source: 'places-src',
          filter: ['has', 'point_count'],
          paint: {
            'circle-color': '#0f766e',
            'circle-radius': 16,
            'circle-opacity': 0.94,
            'circle-stroke-width': 2.5,
            'circle-stroke-color': '#ffffff'
          }
        });
        map.addLayer({
          id: 'places-cluster-count',
          type: 'symbol',
          source: 'places-src',
          filter: ['has', 'point_count'],
          layout: {
            'text-field': ['get', 'point_count_abbreviated'],
            'text-font': ['Noto Sans Bold'],
            'text-size': 12
          },
          paint: { 'text-color': '#ffffff' }
        });
        map.addLayer({
          id: 'places-unclustered-ring',
          type: 'circle',
          source: 'places-src',
          filter: ['!', ['has', 'point_count']],
          paint: {
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 6, 8.5, 10, 10, 13, 12],
            'circle-color': 'rgba(15, 23, 42, 0.35)',
            'circle-blur': 0.2
          }
        });
        map.addLayer({
          id: 'places-unclustered',
          type: 'circle',
          source: 'places-src',
          filter: ['!', ['has', 'point_count']],
          paint: {
            'circle-color': [
              'match', ['get', 'primary_tag'],
              'views', '#16a34a',
              'food', '#ea580c',
              'stops', '#d97706',
              'landmarks', '#7c3aed',
              '#2563eb'
            ],
            'circle-radius': ['interpolate', ['linear'], ['zoom'], 6, 6, 10, 7.5, 13, 9],
            'circle-stroke-width': 2.5,
            'circle-stroke-color': '#ffffff'
          }
        });

        // Interactions on overview routes (paved and dirt)
        function handleOverviewMouseMove(e) {
          map.getCanvas().style.cursor = 'pointer';
          if (e.features && e.features.length > 0) {
            const f = e.features[0];
            if (hoveredOverviewId !== null && hoveredOverviewId !== f.id) {
              map.setFeatureState({ source: 'overview-src', id: hoveredOverviewId }, { hover: false });
            }
            hoveredOverviewId = f.id;
            map.setFeatureState({ source: 'overview-src', id: hoveredOverviewId }, { hover: true });
            if (f.properties && f.properties.title) {
              if (!hoverPopup) {
                hoverPopup = new maplibregl.Popup({ closeButton: false, closeOnClick: false, offset: 10 });
              }
              const span = document.createElement('span');
              span.className = 'route-name-label';
              span.textContent = f.properties.title;
              hoverPopup.setLngLat(e.lngLat).setDOMContent(span).addTo(map);
            }
          }
        }
        function handleOverviewMouseLeave() {
          map.getCanvas().style.cursor = '';
          if (hoveredOverviewId !== null) {
            map.setFeatureState({ source: 'overview-src', id: hoveredOverviewId }, { hover: false });
            hoveredOverviewId = null;
          }
          if (hoverPopup) {
            hoverPopup.remove();
          }
        }
        map.on('mousemove', 'overview-lines', handleOverviewMouseMove);
        map.on('mouseleave', 'overview-lines', handleOverviewMouseLeave);
        map.on('mousemove', 'overview-lines-dirt', handleOverviewMouseMove);
        map.on('mouseleave', 'overview-lines-dirt', handleOverviewMouseLeave);

        map.on('mousemove', 'places-unclustered', function (e) {
          map.getCanvas().style.cursor = 'pointer';
          if (e.features && e.features.length > 0) {
            const f = e.features[0];
            const props = f.properties || {};
            if (props.title) {
              if (!hoverPopup) {
                hoverPopup = new maplibregl.Popup({ closeButton: false, closeOnClick: false, offset: 10 });
              }
              const wrap = document.createElement('div');
              wrap.className = 'place-hover-popup';
              const header = document.createElement('div');
              header.className = 'place-hover-header';
              const titleEl = document.createElement('span');
              titleEl.className = 'place-hover-title';
              titleEl.textContent = props.title;
              header.appendChild(titleEl);
              if (props.primary_tag_label) {
                const catEl = document.createElement('span');
                catEl.className = 'place-hover-category';
                catEl.textContent = props.primary_tag_label;
                header.appendChild(catEl);
              }
              wrap.appendChild(header);
              if (props.summary) {
                const sumEl = document.createElement('p');
                sumEl.className = 'place-hover-summary';
                sumEl.textContent = props.summary;
                wrap.appendChild(sumEl);
              }
              const coords = f.geometry && f.geometry.coordinates ? f.geometry.coordinates : e.lngLat;
              hoverPopup.setLngLat(coords).setDOMContent(wrap).addTo(map);
            }
          }
        });
        map.on('mouseleave', 'places-unclustered', function () {
          map.getCanvas().style.cursor = '';
          if (hoverPopup) {
            hoverPopup.remove();
          }
        });
        map.on('mouseenter', 'places-clusters', function () { map.getCanvas().style.cursor = 'pointer'; });
        map.on('mouseleave', 'places-clusters', function () { map.getCanvas().style.cursor = ''; });
        map.on('mouseenter', 'conditions-band', function () { map.getCanvas().style.cursor = 'pointer'; });
        map.on('mouseleave', 'conditions-band', function () { map.getCanvas().style.cursor = ''; });
        map.on('mouseenter', 'conditions-dots', function () { map.getCanvas().style.cursor = 'pointer'; });
        map.on('mouseleave', 'conditions-dots', function () { map.getCanvas().style.cursor = ''; });

        mapReady = true;
        setBasemap(activeBasemap);
        loadOpenFreeMapVector();
        setRoutesVisible(routesLayerVisible);
        setHillCountryVisible(hillCountryVisible);
        syncFuelLayerToMap();
        syncZipsLayerToMap();
        syncZipRadiusToMap();
        syncDeadZonesLayerToMap();
        syncRepairLayerToMap();
        syncRadarToMap();
        syncOverviewToMap();
        syncPlacesToMap();
        syncSelectionToMap();
        syncUserLocationToMap();
        syncConditionsToMap(true);

        if (pendingFitBounds) {
          adapter.fitBounds(pendingFitBounds);
          pendingFitBounds = null;
        }
      });

      map.on('click', function (e) {
        if (destroyed) return;
        const bbox = [[e.point.x - 10, e.point.y - 10], [e.point.x + 10, e.point.y + 10]];

        if (mapReady) {
          if (repairLayerVisible && map.getLayer('repair-shops-circles')) {
            const repairBbox = [[e.point.x - 18, e.point.y - 18], [e.point.x + 18, e.point.y + 18]];
            const repairFeats = map.queryRenderedFeatures(repairBbox, { layers: ['repair-shops-circles'] });
            if (repairFeats && repairFeats.length > 0) {
              let rf = repairFeats[0];
              if (repairFeats.length > 1) {
                let bestD = Infinity;
                for (let ri = 0; ri < repairFeats.length; ri++) {
                  const g = repairFeats[ri].geometry;
                  if (g && g.coordinates) {
                    const pt = map.project(g.coordinates);
                    const d = Math.hypot(pt.x - e.point.x, pt.y - e.point.y);
                    if (d < bestD) { bestD = d; rf = repairFeats[ri]; }
                  }
                }
              }
              const p = rf.properties || {};
              const wrap = document.createElement('div');
              wrap.className = 'map-overlay-popup';
              const h = document.createElement('strong');
              h.textContent = '🔧 ' + (p.name || 'Repair Shop');
              wrap.appendChild(h);
              if (p.type) {
                const tEl = document.createElement('div');
                tEl.className = 'map-overlay-popup-sub';
                tEl.textContent = p.type;
                wrap.appendChild(tEl);
              }
              const tireEl = document.createElement('div');
              tireEl.className = 'map-overlay-popup-sub';
              if (p.tire_service === 'confirmed') {
                tireEl.textContent = '✅ Tire service: confirmed';
              } else if (p.tire_service && p.tire_service.indexOf('confirmed') === 0) {
                tireEl.textContent = '⚠️ Tire service: ' + p.tire_service;
              } else {
                tireEl.textContent = 'ℹ️ Tire service: call ahead to confirm';
              }
              wrap.appendChild(tireEl);
              if (p.address) {
                const addr = document.createElement('div');
                addr.className = 'map-overlay-popup-sub';
                addr.textContent = p.address;
                wrap.appendChild(addr);
              }
              if (p.hours) {
                const hrs = document.createElement('div');
                hrs.className = 'map-overlay-popup-sub';
                hrs.textContent = '🕒 ' + p.hours;
                wrap.appendChild(hrs);
              }
              if (p.note) {
                const n = document.createElement('div');
                n.className = 'map-overlay-popup-sub';
                n.textContent = p.note;
                wrap.appendChild(n);
              }
              const links = document.createElement('div');
              links.className = 'map-overlay-popup-links';
              if (p.phone) {
                const telA = document.createElement('a');
                const digits = String(p.phone).replace(/[^+\d]/g, '');
                telA.href = 'tel:' + digits;
                telA.textContent = '📞 ' + p.phone;
                links.appendChild(telA);
              }
              if (p.website) {
                const webA = document.createElement('a');
                webA.href = p.website;
                webA.target = '_blank';
                webA.rel = 'noopener noreferrer';
                webA.textContent = 'Website ↗';
                links.appendChild(webA);
              }
              if (p.maps_url) {
                const mapA = document.createElement('a');
                mapA.href = p.maps_url;
                mapA.target = '_blank';
                mapA.rel = 'noopener noreferrer';
                mapA.textContent = 'Google Maps ↗';
                links.appendChild(mapA);
              }
              wrap.appendChild(links);
              const coords = rf.geometry && rf.geometry.coordinates ? rf.geometry.coordinates : e.lngLat;
              new window.maplibregl.Popup({ maxWidth: '280px' }).setLngLat(coords).setDOMContent(wrap).addTo(map);
              return;
            }
          }

          if (fuelLayerVisible && map.getLayer('fuel-stops-circles')) {
            const fuelBbox = [[e.point.x - 18, e.point.y - 18], [e.point.x + 18, e.point.y + 18]];
            const fuelFeats = map.queryRenderedFeatures(fuelBbox, { layers: ['fuel-stops-circles'] });
            if (fuelFeats && fuelFeats.length > 0) {
              let ff = fuelFeats[0];
              if (fuelFeats.length > 1) {
                let bestD = Infinity;
                for (let fi = 0; fi < fuelFeats.length; fi++) {
                  const g = fuelFeats[fi].geometry;
                  if (g && g.coordinates) {
                    const pt = map.project(g.coordinates);
                    const d = Math.hypot(pt.x - e.point.x, pt.y - e.point.y);
                    if (d < bestD) { bestD = d; ff = fuelFeats[fi]; }
                  }
                }
              }
              const p = ff.properties || {};
              const wrap = document.createElement('div');
              wrap.className = 'map-overlay-popup';
              const h = document.createElement('strong');
              h.textContent = '⛽ ' + (p.name || 'Fuel Station');
              wrap.appendChild(h);
              if (p.address) {
                const addr = document.createElement('div');
                addr.className = 'map-overlay-popup-sub';
                addr.textContent = p.address;
                wrap.appendChild(addr);
              }
              if (p.description) {
                const d = document.createElement('div');
                d.className = 'map-overlay-popup-sub';
                d.textContent = p.description;
                wrap.appendChild(d);
              }
              if (p.note) {
                const n = document.createElement('div');
                n.className = 'map-overlay-popup-sub';
                n.textContent = p.note;
                wrap.appendChild(n);
              }
              if (p.routes_summary) {
                const rt = document.createElement('div');
                rt.className = 'map-overlay-popup-sub';
                rt.textContent = 'Along: ' + p.routes_summary;
                wrap.appendChild(rt);
              }
              const links = document.createElement('div');
              links.className = 'map-overlay-popup-links';
              if (p.place_url) {
                const plA = document.createElement('a');
                plA.href = p.place_url;
                plA.textContent = 'Place details →';
                links.appendChild(plA);
              }
              if (p.maps_url) {
                const a = document.createElement('a');
                a.href = p.maps_url;
                a.target = '_blank';
                a.rel = 'noopener noreferrer';
                a.textContent = 'Hours & reviews (Google Maps) ↗';
                links.appendChild(a);
              }
              const osmA = document.createElement('a');
              osmA.href = p.osm_url || 'https://www.openstreetmap.org/copyright';
              osmA.target = '_blank';
              osmA.rel = 'noopener noreferrer';
              osmA.textContent = p.osm_url ? 'View on OpenStreetMap ↗' : 'Source: OpenStreetMap ↗';
              links.appendChild(osmA);
              wrap.appendChild(links);
              const coords = ff.geometry && ff.geometry.coordinates ? ff.geometry.coordinates : e.lngLat;
              new window.maplibregl.Popup({ maxWidth: '260px' }).setLngLat(coords).setDOMContent(wrap).addTo(map);
              return;
            }
          }

          if (deadZonesLayerVisible) {
            const dzLayers = ['cell-dead-zones-pins', 'cell-dead-zones-fill'].filter(function (lid) {
              return Boolean(map.getLayer(lid));
            });
            const dzBbox = [[e.point.x - 16, e.point.y - 16], [e.point.x + 16, e.point.y + 16]];
            const dzFeats = dzLayers.length > 0 ? map.queryRenderedFeatures(dzBbox, { layers: dzLayers }) : [];
            if (dzFeats && dzFeats.length > 0) {
              const df = dzFeats[0];
              const p = df.properties || {};
              const wrap = document.createElement('div');
              wrap.className = 'map-overlay-popup';
              const h = document.createElement('strong');
              h.textContent = p.severity === 'no_service'
                ? '📵 No 4G/5G Coverage Zone'
                : '📶 Weak / Single-Carrier Zone';
              wrap.appendChild(h);
              const sub = document.createElement('div');
              sub.className = 'map-overlay-popup-sub';
              const parts = [];
              if (p.area_sq_mi) parts.push('~' + p.area_sq_mi + ' sq mi');
              parts.push('FCC BDC (H3 Res 7)');
              if (p.fetched_on) parts.push('collected ' + p.fetched_on);
              if (p.source_edited_on) parts.push('FCC updated ' + p.source_edited_on);
              sub.textContent = parts.join(' · ');
              wrap.appendChild(sub);
              const links = document.createElement('div');
              links.className = 'map-overlay-popup-links';
              const fccA = document.createElement('a');
              fccA.href = p.source_url || 'https://broadbandmap.fcc.gov/location-summary/mobile';
              fccA.target = '_blank';
              fccA.rel = 'noopener noreferrer';
              fccA.textContent = 'Official FCC Broadband Map ↗';
              links.appendChild(fccA);
              const srcA = document.createElement('a');
              srcA.href = '/sources/';
              srcA.textContent = 'Data sources';
              links.appendChild(srcA);
              wrap.appendChild(links);
              new window.maplibregl.Popup({ maxWidth: '270px' }).setLngLat(e.lngLat).setDOMContent(wrap).addTo(map);
              return;
            }
          }

          const placeFeats = map.queryRenderedFeatures(e.point, { layers: ['places-unclustered', 'places-clusters'] });
          if (placeFeats && placeFeats.length > 0) {
            const pf = placeFeats[0];
            if (pf.properties && pf.properties.cluster_id !== undefined) {
              map.getSource('places-src').getClusterExpansionZoom(pf.properties.cluster_id).then(function (zoom) {
                map.easeTo({ center: pf.geometry.coordinates, zoom: zoom });
              }).catch(function () {});
              return;
            }
            if (pf.properties && pf.properties._keyId && typeof config.onSelect === 'function') {
              const selKey = { kind: pf.properties._keyKind || 'place', id: pf.properties._keyId };
              queueMicrotask(function () { if (!destroyed) config.onSelect(selKey); });
              return;
            }
          }

          const hasRenderedConditions = conditionsVisible || (selectionState && selectionState.key && selectionState.key.kind === 'route');
          if (hasRenderedConditions && map.getLayer('conditions-band') && map.getLayer('conditions-dots')) {
            const condBbox = [[e.point.x - 8, e.point.y - 8], [e.point.x + 8, e.point.y + 8]];
            const condFeats = map.queryRenderedFeatures(condBbox, { layers: ['conditions-band', 'conditions-dots'] });
            if (condFeats && condFeats.length > 0) {
              const idx = Number(condFeats[0].properties && condFeats[0].properties._condIdx);
              const entry = Number.isInteger(idx) ? conditionEntries[idx] : null;
              if (entry) {
                openConditionPopup(entry, [e.lngLat.lng, e.lngLat.lat]);
                return;
              }
            }
          }

          const routeLayers = ['overview-lines', 'overview-lines-dirt'].filter(function (lid) {
            return map.getLayer(lid);
          });
          const routeFeats = routeLayers.length > 0 ? map.queryRenderedFeatures(bbox, { layers: routeLayers }) : [];
          if (routeFeats && routeFeats.length > 0) {
            const rf = routeFeats[0];
            if (rf.properties && rf.properties._keyId && typeof config.onSelect === 'function') {
              const selKey = { kind: rf.properties._keyKind || 'route', id: rf.properties._keyId };
              queueMicrotask(function () { if (!destroyed) config.onSelect(selKey); });
              return;
            }
          }
        }

        // Screen-space fallback (12px tolerance) if WebGL worker is mid-tile or tiles are still loading
        let bestKey = null;
        let bestDist2 = 12 * 12;
        overviewMap.forEach(function (entry) {
          const g = entry.feature && entry.feature.geometry;
          if (!g) return;
          const lines = g.type === 'LineString' ? [g.coordinates]
            : (g.type === 'MultiLineString' ? g.coordinates : []);
          for (let li = 0; li < lines.length; li++) {
            const coords = lines[li];
            for (let i = 1; i < coords.length; i++) {
              const p0 = map.project([coords[i - 1][0], coords[i - 1][1]]);
              const p1 = map.project([coords[i][0], coords[i][1]]);
              const dx = p1.x - p0.x;
              const dy = p1.y - p0.y;
              const len2 = dx * dx + dy * dy;
              const t = len2 > 0
                ? Math.max(0, Math.min(1, ((e.point.x - p0.x) * dx + (e.point.y - p0.y) * dy) / len2))
                : 0;
              const px = p0.x + t * dx - e.point.x;
              const py = p0.y + t * dy - e.point.y;
              const d2 = px * px + py * py;
              if (d2 <= bestDist2) {
                bestDist2 = d2;
                bestKey = entry.key;
              }
            }
          }
        });
        if (bestKey && typeof config.onSelect === 'function') {
          const selKey = bestKey;
          queueMicrotask(function () { if (!destroyed) config.onSelect(selKey); });
        }
      });

      map.on('moveend', handleMoveEnd);
      map.on('movestart', noteUserMapInteraction);
      map.on('dragstart', noteUserMapInteraction);
      map.on('zoomstart', noteUserMapInteraction);
      map.on('resize', function () { publishBounds(true); });

      adapter.map = map;
      if (pendingFitBounds) {
        adapter.fitBounds(pendingFitBounds);
        pendingFitBounds = null;
      } else if (!userPannedOverview && !selectionState) {
        initializing = true;
        isProgrammaticMove = true;
        const b = lastOverviewBounds;
        if (b && b.length >= 2) {
          const cam = map.cameraForBounds(
            [[b[0][0], b[0][1]], [b[1][0], b[1][1]]],
            { padding: computeFitPadding(), maxZoom: 12 }
          );
          if (cam) {
            if (window.innerWidth >= 768 && cam.zoom < 8) cam.zoom = 8;
            map.jumpTo(cam);
          }
        }
        initializing = false;
        queueMicrotask(function () {
          isProgrammaticMove = false;
          publishBounds(true);
        });
      } else {
        queueMicrotask(function () { publishBounds(true); });
      }
    }

    const adapter = {
      map: null,
      hillCountryLayer: { id: 'hill-country' },

      setOverview: function (key, feature) {
        if (destroyed || !key || !feature) return;
        const kStr = keyToString(key);
        const color = (feature.properties && feature.properties.color) ? feature.properties.color : '#2563eb';
        overviewMap.set(kStr, { key: key, feature: feature, color: color });
        scheduleOverviewSync();
      },

      removeOverview: function (key) {
        if (destroyed || !key) return;
        const kStr = keyToString(key);
        if (overviewMap.delete(kStr)) {
          scheduleOverviewSync();
        }
      },

      setPlaces: function (points) {
        if (destroyed) return;
        placesList = Array.isArray(points) ? points : [];
        syncPlacesToMap();
      },

      setConditions: function (visible, filter, force, shouldFetch) {
        if (destroyed) return;
        setConditions(visible, filter, force, shouldFetch);
      },

      setRoutesVisible: function (visible) {
        if (destroyed) return;
        setRoutesVisible(visible);
      },

      setHillCountry: function (visible) {
        if (destroyed) return;
        setHillCountryVisible(visible);
      },

      setFuelLayer: function (visible) {
        if (destroyed) return;
        fuelLayerVisible = !!visible;
        syncFuelLayerToMap();
      },

      setZipsLayer: function (visible) {
        if (destroyed) return;
        zipsLayerVisible = !!visible;
        syncZipsLayerToMap();
      },

      setZipRadius: function (lat, lon, radiusMi, activeZip) {
        if (destroyed) return;
        activeZipState = (lat != null && lon != null && radiusMi != null)
          ? { lat: lat, lon: lon, radiusMi: radiusMi, zip: activeZip || '' }
          : null;
        syncZipRadiusToMap();
      },

      focusFuel: function (lat, lon) {
        if (destroyed || !map) return;
        if (!fuelLayerVisible) {
          fuelLayerVisible = true;
          syncFuelLayerToMap();
        }
        map.flyTo({ center: [lon, lat], zoom: Math.max(map.getZoom(), 13), duration: 450 });
      },

      setDeadZonesLayer: function (visible) {
        if (destroyed) return;
        deadZonesLayerVisible = !!visible;
        syncDeadZonesLayerToMap();
      },

      fitDeadZones: function () {
        if (destroyed) return;
        deadZonesLayerVisible = true;
        if (deadZonesGeoJsonCache) {
          syncDeadZonesLayerToMap();
          const dzBounds = computeDeadZonesBounds(deadZonesGeoJsonCache);
          if (dzBounds) this.fitBounds(dzBounds);
        } else {
          pendingFitDeadZones = true;
          syncDeadZonesLayerToMap();
        }
      },

      setRepairLayer: function (visible) {
        if (destroyed) return;
        repairLayerVisible = !!visible;
        syncRepairLayerToMap();
      },

      retryLayer: function (layer) {
        if (destroyed) return;
        if (layer === 'fuel') {
          fuelGeoJsonCache = null;
          fuelFetching = false;
          fuelLayerVisible = true;
          syncFuelLayerToMap();
        } else if (layer === 'zips') {
          zipsGeoJsonCache = null;
          zipsFetching = false;
          zipsLayerVisible = true;
          syncZipsLayerToMap();
        } else if (layer === 'dead_zones') {
          deadZonesGeoJsonCache = null;
          deadZonesFetching = false;
          deadZonesLayerVisible = true;
          syncDeadZonesLayerToMap();
        } else if (layer === 'repair') {
          repairGeoJsonCache = null;
          repairFetching = false;
          repairLayerVisible = true;
          syncRepairLayerToMap();
        }
      },

      getCenterZoom: function () {
        if (destroyed || !map) return null;
        const c = map.getCenter();
        return { lat: c.lat, lng: c.lng, zoom: map.getZoom() };
      },

      setCenterZoom: function (lat, lng, zoom) {
        if (destroyed || !Number.isFinite(lat) || !Number.isFinite(lng) || !Number.isFinite(zoom)) return;
        userPannedOverview = true;
        if (!map || !mapReady) {
          pendingFitBounds = null;
          const tryApply = function () {
            if (destroyed || !map) return;
            isProgrammaticMove = true;
            try {
              map.jumpTo({ center: [lng, lat], zoom: zoom });
            } finally {
              queueMicrotask(function () { isProgrammaticMove = false; });
            }
          };
          if (map) map.once('load', tryApply);
          return;
        }
        isProgrammaticMove = true;
        try {
          map.jumpTo({ center: [lng, lat], zoom: zoom });
        } finally {
          queueMicrotask(function () { isProgrammaticMove = false; });
        }
      },

      setHoveredKey: function (key) {
        if (destroyed || !map || !mapReady) return;
        const targetId = key ? keyToString(key) : null;
        try {
          if (map.getSource('overview-src') && overviewMap.size > 0) {
            overviewMap.forEach(function (val, k) {
              const fid = (val && val.id) || k;
              map.setFeatureState({ source: 'overview-src', id: fid }, { hover: k === targetId });
            });
          }
        } catch (_) {}
      },

      focusRepair: function (lat, lon) {
        if (destroyed || !map) return;
        if (!repairLayerVisible) {
          repairLayerVisible = true;
          syncRepairLayerToMap();
        }
        map.flyTo({ center: [lon, lat], zoom: Math.max(map.getZoom(), 13), duration: 450 });
      },

      setRouteIndex: function (routes) {
        if (destroyed) return;
        routeMetaById = Object.create(null);
        routeIndexList = [];
        if (Array.isArray(routes)) {
          for (let i = 0; i < routes.length; i++) {
            const r = routes[i];
            if (!r || !r.id) continue;
            const entry = {
              id: String(r.id),
              title: String(r.title || r.id),
              color: r.color || '#2563eb',
              bounds: Array.isArray(r.bounds) ? r.bounds : null,
              search_text: String(r.search_text || '')
            };
            routeMetaById[entry.id] = entry;
            routeIndexList.push(entry);
          }
        }
        routeIndexVersion += 1;
        if (map && mapReady) {
          syncConditionsToMap();
          applyOverviewHighlight();
        }
      },

      focusCondition: function (lat, lon, id) {
        if (destroyed) return;
        userPannedOverview = true;
        if (selectionState) userPannedSelection = true;
        if (!map || !mapReady) {
          pendingFocusCondition = { lat: lat, lon: lon, id: id || null, shouldFrame: true };
          return;
        }
        const entry = findConditionEntry(lat, lon, id);
        frameConditionEntry(entry, lat, lon);
        if (entry) {
          pendingFocusCondition = null;
          openConditionPopup(entry);
        } else {
          pendingFocusCondition = { lat: lat, lon: lon, id: id || null, shouldFrame: true };
        }
      },

      setLegendText: function (text) {
        pendingLegendText = String(text || '');
        if (keyTextEl) keyTextEl.textContent = pendingLegendText;
        else if (keyEl) keyEl.textContent = pendingLegendText;
      },

      setSelection: function (key, feature) {
        if (destroyed) return;
        const prevKeyStr = selectionState && selectionState.key ? keyToString(selectionState.key) : null;
        const nextKeyStr = key ? keyToString(key) : null;
        if (prevKeyStr !== nextKeyStr) {
          closeConditionPopup();
        }
        selectionState = null;
        lastSelectionBounds = null;
        userPannedSelection = false;
        if (!key || !feature) {
          syncSelectionToMap();
          syncConditionsToMap();
          return;
        }
        selectionState = { key: key, feature: feature };
        syncSelectionToMap();
        syncConditionsToMap();
      },

      hasSelection: function () {
        return selectionState !== null;
      },

      getSelectedKey: function () {
        return selectionState ? selectionState.key : null;
      },

      getSelectionPopupContent: function () {
        if (!selectionState || !selectionState.feature || !selectionState.feature.properties) return null;
        return selectionState.feature.properties.title || null;
      },

      clearSelection: function () {
        selectionState = null;
        lastSelectionBounds = null;
        userPannedSelection = false;
        syncSelectionToMap();
        syncConditionsToMap();
      },

      fitBounds: function (bounds) {
        if (destroyed || !bounds || bounds.length < 2) return;
        if (selectionState !== null) {
          lastSelectionBounds = bounds;
        }
        if (!map || !mapReady) {
          pendingFitBounds = bounds;
          return;
        }
        const padding = computeFitPadding();
        isProgrammaticMove = true;
        try {
          map.fitBounds(
            [[bounds[0][0], bounds[0][1]], [bounds[1][0], bounds[1][1]]],
            { padding: padding, animate: false, maxZoom: 15 }
          );
        } finally {
          queueMicrotask(function () { isProgrammaticMove = false; });
        }
      },

      reframeSelection: function () {
        if (destroyed || !this.hasSelection() || !lastSelectionBounds) return;
        userPannedSelection = false;
        this.fitBounds(lastSelectionBounds);
      },

      reframeOverview: function () {
        if (destroyed || this.hasSelection() || !lastOverviewBounds) return;
        const bottomPanel = document.querySelector('.bottom-panel');
        if (bottomPanel && bottomPanel.classList.contains('snap-expanded')) return;
        userPannedOverview = false;
        fitOverview();
      },

      reframeForPanelSnap: function () {
        if (destroyed || !map || window.innerWidth >= 768) return;
        const bottomPanel = document.querySelector('.bottom-panel');
        if (bottomPanel && bottomPanel.classList.contains('snap-expanded')) return;
        this.resize();
        if (activeConditionPopup || pendingFocusCondition) return;
        if (this.hasSelection() && !userPannedSelection && lastSelectionBounds) {
          this.fitBounds(lastSelectionBounds);
        } else if (!this.hasSelection() && !userPannedOverview && lastOverviewBounds) {
          fitOverview();
        }
      },

      probeGrantedLocation: function () {
        if (
          destroyed
          || userLocationState
          || locationProbeInFlight
          || typeof navigator === 'undefined'
          || !navigator.geolocation
          || !navigator.permissions
          || typeof navigator.permissions.query !== 'function'
        ) {
          return;
        }
        locationProbeInFlight = true;
        try {
          navigator.permissions.query({ name: 'geolocation' })
            .then(function (status) {
              if (destroyed || userLocationState || !status || status.state !== 'granted') {
                locationProbeInFlight = false;
                return;
              }
              navigator.geolocation.getCurrentPosition(
                function (pos) {
                  locationProbeInFlight = false;
                  if (destroyed || userLocationState) return;
                  const lat = pos.coords.latitude;
                  const lon = pos.coords.longitude;
                  const accuracy = pos.coords.accuracy || 0;
                  adapter.setUserLocation(lat, lon, accuracy, false);
                  if (typeof config.onPassiveUserLocation === 'function') {
                    config.onPassiveUserLocation(lat, lon, accuracy);
                  }
                },
                function () {
                  locationProbeInFlight = false;
                },
                { enableHighAccuracy: false, timeout: 8000, maximumAge: 300000 }
              );
            })
            .catch(function () {
              locationProbeInFlight = false;
            });
        } catch (_err) {
          locationProbeInFlight = false;
        }
      },

      locateUserForAlerts: function () {
        if (destroyed) return;
        if (typeof navigator === 'undefined' || !navigator.geolocation) {
          if (typeof config.onLocationError === 'function') {
            config.onLocationError('Geolocation is not supported by your browser');
          }
          return;
        }
        navigator.geolocation.getCurrentPosition(
          function (pos) {
            if (destroyed) return;
            const lat = pos.coords.latitude;
            const lon = pos.coords.longitude;
            const accuracy = pos.coords.accuracy || 0;
            adapter.setUserLocation(lat, lon, accuracy, false);
            if (typeof config.onPassiveUserLocation === 'function') {
              config.onPassiveUserLocation(lat, lon, accuracy);
            }
          },
          function (err) {
            if (destroyed) return;
            let msg = 'Unable to retrieve your location';
            if (err.code === 1) msg = 'Location access was denied. Please allow location permissions to sort alerts near you.';
            else if (err.code === 2) msg = 'Location information is currently unavailable.';
            else if (err.code === 3) msg = 'Location request timed out. Please try again.';
            if (typeof config.onLocationError === 'function') config.onLocationError(msg);
          },
          { enableHighAccuracy: true, timeout: 10000, maximumAge: 60000 }
        );
      },

      locateUser: function (onSuccess, onError) {
        if (destroyed) return;
        if (typeof navigator === 'undefined' || !navigator.geolocation) {
          const msg = 'Geolocation is not supported by your browser';
          if (typeof onError === 'function') onError(msg);
          if (typeof config.onLocationError === 'function') config.onLocationError(msg);
          return;
        }
        navigator.geolocation.getCurrentPosition(
          function (pos) {
            if (destroyed) return;
            const lat = pos.coords.latitude;
            const lon = pos.coords.longitude;
            const accuracy = pos.coords.accuracy || 0;
            adapter.setUserLocation(lat, lon, accuracy);
            if (typeof onSuccess === 'function') onSuccess(lat, lon, accuracy);
            if (typeof config.onUserLocation === 'function') config.onUserLocation(lat, lon, accuracy);
          },
          function (err) {
            if (destroyed) return;
            let msg = 'Unable to retrieve your location';
            if (err.code === 1) msg = 'Location access was denied. Please allow location permissions to find routes near you.';
            else if (err.code === 2) msg = 'Location information is currently unavailable.';
            else if (err.code === 3) msg = 'Location request timed out. Please try again.';
            if (typeof onError === 'function') onError(msg);
            if (typeof config.onLocationError === 'function') config.onLocationError(msg);
          },
          { enableHighAccuracy: true, timeout: 10000, maximumAge: 60000 }
        );
      },

      setUserLocation: function (lat, lon, accuracy, recenter) {
        if (destroyed) return;
        userLocationState = { lat: lat, lon: lon, accuracy: accuracy || 0 };
        syncUserLocationToMap();
        if (map && recenter !== false) {
          const currentZoom = map.getZoom();
          map.jumpTo({ center: [lon, lat], zoom: currentZoom < 10 ? 11 : currentZoom });
        }
      },

      clearUserLocation: function () {
        if (destroyed) return;
        userLocationState = null;
        syncUserLocationToMap();
      },

      resize: function () {
        if (destroyed || !map) return;
        map.resize();
      },

      destroy: function () {
        if (destroyed) return;
        destroyed = true;
        if (conditionsTimer) {
          clearInterval(conditionsTimer);
          conditionsTimer = null;
        }
        if (radarTimer) {
          clearInterval(radarTimer);
          radarTimer = null;
        }
        clearConditionMarkers();
        pendingFocusCondition = null;
        if (startMarker) { startMarker.remove(); startMarker = null; }
        if (userLocationMarker) { userLocationMarker.remove(); userLocationMarker = null; }
        if (hoverPopup) { hoverPopup.remove(); hoverPopup = null; }
        if (activePopup) { activePopup.remove(); activePopup = null; }
        overviewMap.clear();
        if (map) {
          map.remove();
          map = null;
        }
        document.removeEventListener('transitionend', handleTransitionEnd);
        container._rideAtlasAdapter = null;
      }
    };

    function handleTransitionEnd(e) {
      if (destroyed) return;
      if (e.target && e.target.classList && e.target.classList.contains('bottom-panel')) {
        if (e.propertyName === 'height') {
          adapter.reframeForPanelSnap();
        }
      }
    }
    document.addEventListener('transitionend', handleTransitionEnd);

    container._rideAtlasAdapter = adapter;

    if (window.maplibregl) {
      initMapInstance();
    } else {
      loadMapLibre().then(function () {
        if (!destroyed) initMapInstance();
      }).catch(function (err) {
        console.error('Failed to load MapLibre GL JS:', err);
      });
    }

    return adapter;
  };

  window.RideAtlasMap = {
    createMap: window.createMap
  };
})();
