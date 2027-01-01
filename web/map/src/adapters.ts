import type { Bounds, CatalogConfig, ObjectKey, PackStatus } from './types';

export type ConsentStatus = 'allowed' | 'declined' | 'unset';
export type LazyLayerId = 'fuel' | 'repair' | 'dead_zones' | 'zips';

export interface MapAdapterConfig {
  onSelect?: (key: ObjectKey) => void;
  onBoundsChanged?: (bounds: [[number, number], [number, number]], initial?: boolean) => void;
  onUserLocation?: (lat: number, lon: number, accuracy?: number) => void;
  onPassiveUserLocation?: (lat: number, lon: number, accuracy?: number) => void;
  onLocationError?: (message: string) => void;
  onConditionsUpdate?: (update: unknown) => void;
  onConditionSelect?: (id: string | null) => void;
  onLayerError?: (layer: LazyLayerId, message: string) => void;
  onLayerLoaded?: (layer: LazyLayerId) => void;
  onZipSelect?: (zip: string) => void;
}

export interface JsMapAdapter {
  setOverview: (key: ObjectKey, feature: unknown) => void;
  removeOverview: (key: ObjectKey) => void;
  setPlaces: (points: unknown[]) => void;
  setConditions: (visible: boolean, filter: string, force: boolean, shouldFetch: boolean) => void;
  setRoutesVisible: (visible: boolean) => void;
  setHillCountry: (visible: boolean) => void;
  setFuelLayer: (visible: boolean) => void;
  setZipsLayer: (visible: boolean) => void;
  setZipRadius: (
    lat: number | null,
    lon: number | null,
    radiusMi: number | null,
    activeZip: string | null,
  ) => void;
  setDeadZonesLayer: (visible: boolean) => void;
  fitDeadZones?: () => void;
  setRepairLayer: (visible: boolean) => void;
  retryLayer?: (layer: LazyLayerId) => void;
  getCenterZoom?: () => { lat: number; lng: number; zoom: number } | null;
  setCenterZoom?: (lat: number, lng: number, zoom: number) => void;
  setHoveredKey?: (key: ObjectKey | null) => void;
  setRouteIndex: (routes: unknown[]) => void;
  focusCondition: (lat: number, lon: number, id?: string | null) => void;
  focusFuel: (lat: number, lon: number) => void;
  focusRepair: (lat: number, lon: number) => void;
  setLegendText: (text: string) => void;
  setSelection: (key: ObjectKey, feature: unknown) => void;
  clearSelection: () => void;
  fitBounds: (bounds: [[number, number], [number, number]]) => void;
  reframeSelection: () => void;
  reframeOverview: () => void;
  reframeForPanelSnap: () => void;
  locateUser: (onSuccess?: unknown, onError?: unknown) => void;
  probeGrantedLocation: () => void;
  locateUserForAlerts: () => void;
  setUserLocation: (lat: number, lon: number, accuracy: number, recenter?: boolean) => void;
  clearUserLocation: () => void;
  resize: () => void;
  destroy: () => void;
}

export interface CatalogPWAAdapter {
  getSavedKeys?: () => Promise<ObjectKey[] | string[]>;
  saveObject?: (kind: string, id: string) => Promise<void>;
  removeSaved?: (kind: string, id: string) => Promise<void>;
  clearSaved?: () => Promise<void>;
  isSaved?: (kind: string, id: string) => Promise<boolean>;
  getPackStatus?: (routeId: string) => Promise<PackStatus>;
  downloadPack?: (routeId: string) => Promise<void>;
  cancelDownload?: (routeId: string) => void;
  removePack?: (routeId: string) => Promise<void>;
  initServiceWorker?: () => void;
  applyUpdate?: () => void;
  isUpdateAvailable?: () => boolean;
}

export interface CatalogAnalyticsAdapter {
  init?: () => boolean;
  getConsent?: () => string;
  setConsent?: (status: ConsentStatus) => void;
  trackEvent?: (name: string, params?: Record<string, unknown>) => void;
  isAnalyticsActive?: () => boolean;
}

declare global {
  interface Window {
    createMap?: (elementId: string, config: MapAdapterConfig) => JsMapAdapter;
    CatalogPWA?: CatalogPWAAdapter;
    CatalogAnalytics?: CatalogAnalyticsAdapter;
  }
}

export function flatToNestedBounds(b: Bounds): [[number, number], [number, number]] {
  return [
    [b[0], b[1]],
    [b[2], b[3]],
  ];
}

export function readCatalogConfig(): CatalogConfig | null {
  const el = document.getElementById('catalog-config');
  if (!el?.textContent) return null;
  try {
    return JSON.parse(el.textContent) as CatalogConfig;
  } catch {
    return null;
  }
}

export function initAnalytics(): boolean {
  return window.CatalogAnalytics?.init?.() ?? false;
}

export function getConsent(): ConsentStatus {
  const raw = window.CatalogAnalytics?.getConsent?.();
  if (raw === 'allowed' || raw === 'declined') return raw;
  return 'unset';
}

export function setConsent(status: ConsentStatus): void {
  window.CatalogAnalytics?.setConsent?.(status);
}

export function trackObjectOpen(kind: string, id: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_object_open', {
    object_kind: kind,
    object_id: id,
  });
}

export function trackFilterApply(category: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_filter_apply', { category });
}

export function trackSearchEmpty(): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_search_empty', { result_count: 0 });
}

export function trackMapsClick(kind: string, id: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_maps_click', {
    object_kind: kind,
    object_id: id,
  });
}

export function trackGpxDownload(id: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_gpx_download', {
    object_kind: 'route',
    object_id: id,
  });
}

export function trackShare(kind: string, id: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_share', {
    object_kind: kind,
    object_id: id,
  });
}

export function trackOpenMapClick(kind: string, id: string): void {
  window.CatalogAnalytics?.trackEvent?.('catalog_open_map_click', {
    object_kind: kind,
    object_id: id,
  });
}
