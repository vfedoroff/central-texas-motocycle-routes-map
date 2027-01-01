import type { Coordinate } from './types';
import { type RadiusMi } from './urlState';

export type ZipTable = Record<string, Coordinate>;

let zipTableCache: ZipTable | null = null;
let zipTablePromise: Promise<ZipTable> | null = null;

export function haversineDistanceMi(
  lon1: number,
  lat1: number,
  lon2: number,
  lat2: number,
): number {
  const EARTH_RADIUS_MI = 3958.8;
  const toRad = (deg: number) => (deg * Math.PI) / 180;
  const dLat = toRad(lat2 - lat1);
  const dLon = toRad(lon2 - lon1);
  const lat1Rad = toRad(lat1);
  const lat2Rad = toRad(lat2);
  const a =
    Math.sin(dLat / 2) ** 2 +
    Math.cos(lat1Rad) * Math.cos(lat2Rad) * Math.sin(dLon / 2) ** 2;
  return EARTH_RADIUS_MI * 2 * Math.asin(Math.sqrt(a));
}

export function isValidZipFormat(raw: string): boolean {
  return /^\d{5}$/.test(raw.trim());
}

export async function loadZipTable(): Promise<ZipTable> {
  if (zipTableCache) return zipTableCache;
  if (!zipTablePromise) {
    zipTablePromise = fetch('/data/zips.json')
      .then((res) => {
        if (res.ok) return res.json() as Promise<ZipTable>;
        return fetch('/data/tx-zips.json').then((fallback) => {
          if (!fallback.ok) throw new Error(`HTTP ${fallback.status}`);
          return fallback.json() as Promise<ZipTable>;
        });
      })
      .then((table) => {
        zipTableCache = table;
        return table;
      })
      .catch((err) => {
        zipTablePromise = null;
        throw err;
      });
  }
  return zipTablePromise;
}

export const loadTexasZipTable = loadZipTable;

export type ZipLookupResult =
  | { ok: true; zip: string; coords: Coordinate }
  | {
      ok: false;
      code: 'invalid_format' | 'outside_texas' | 'outside_coverage';
      zip: string;
      message: string;
    };

export function lookupZipInTable(
  rawZip: string,
  table: ZipTable,
  regionLabel?: string,
): ZipLookupResult {
  const zip = rawZip.trim();
  const isDefaultTX = !regionLabel;
  const label = regionLabel ?? 'Central Texas';
  if (!isValidZipFormat(zip)) {
    return {
      ok: false,
      code: 'invalid_format',
      zip,
      message: isDefaultTX
        ? 'Enter a 5-digit Texas ZIP code (for example, 78701).'
        : `Enter a 5-digit ZIP code within ${label}.`,
    };
  }
  const coords = table[zip];
  if (!coords || coords.length < 2) {
    return {
      ok: false,
      code: isDefaultTX ? 'outside_texas' : 'outside_coverage',
      zip,
      message: isDefaultTX
        ? `Ride Atlas covers Central Texas — ZIP ${zip} is outside Texas. Try a Texas ZIP like 78701 or explore the Central Texas map.`
        : `Ride Atlas currently covers ${label} — ZIP ${zip} is outside our mapped area.`,
    };
  }
  return { ok: true, zip, coords };
}

export interface OriginFilter {
  coords: Coordinate; // [lon, lat]
  zip: string | null;
  radiusMi: RadiusMi;
  label: string;
}

export function requestBrowserLocation(): Promise<{ coords: Coordinate } | { error: string }> {
  return new Promise((resolve) => {
    if (typeof navigator === 'undefined' || !navigator.geolocation) {
      resolve({
        error:
          'Location access is unavailable in this browser. Enter a 5-digit Texas ZIP code instead.',
      });
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (pos) => resolve({ coords: [pos.coords.longitude, pos.coords.latitude] }),
      (err) => {
        if (err.code === 1) {
          resolve({
            error:
              'Location access is off. Enter a 5-digit Texas ZIP code instead to find rides near you.',
          });
        } else if (err.code === 2) {
          resolve({
            error: 'Your location is currently unavailable. Try entering a 5-digit Texas ZIP code.',
          });
        } else {
          resolve({
            error: 'Location lookup timed out. Try again or enter a 5-digit Texas ZIP code.',
          });
        }
      },
      { enableHighAccuracy: true, timeout: 10000, maximumAge: 60000 },
    );
  });
}
