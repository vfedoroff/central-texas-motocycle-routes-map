import { haversineDistanceMi } from './search';
import type { ConditionsFilter } from './state';
import type { Bounds, CatalogIndex, Coordinate, RoadCondition } from './types';

export const ROUTE_ALERT_BOUNDS_PAD_DEG = 0.03;
export const TXDOT_SOURCE_LABEL = 'TxDOT DriveTexas';
export const TXDOT_SOURCE_URL = 'https://drivetexas.org';
export const MAX_LISTED_ALERTS = 100;

export interface ConditionSourceLink {
  label: string;
  url: string;
}

export interface ConditionSource {
  name: string;
  note: string;
  links: ConditionSourceLink[];
}

export const STATE_CONDITION_SOURCES: ConditionSource[] = [
  {
    name: 'DriveTexas — TxDOT',
    note: 'All state roads (US, TX/SH, FM, RM, RR) · Phone: 800-452-9292',
    links: [{ label: 'Open ↗', url: 'https://drivetexas.org' }],
  },
  {
    name: 'TxDOT Project Tracker',
    note: 'Planned & active state road projects',
    links: [{ label: 'Open ↗', url: 'https://www.txdot.gov/projects/project-tracker.html' }],
  },
  {
    name: 'ATXFloods',
    note: 'Central Texas low-water crossings & flood closures',
    links: [{ label: 'Open ↗', url: 'https://www.atxfloods.com' }],
  },
  {
    name: 'Austin Mobility',
    note: 'City of Austin street closures',
    links: [{ label: 'Open ↗', url: 'https://www.austintexas.gov/mobility' }],
  },
];

export const COUNTY_CONDITION_SOURCES: ConditionSource[] = [
  {
    name: 'Williamson County',
    note: 'Standing closure & detour page · R&B 512-943-3330',
    links: [
      { label: 'Closures ↗', url: 'https://www.wilcotx.gov/657/Road-Closures-Detours' },
      { label: 'Projects ↗', url: 'https://www.wilcotx.gov/2063/Projects-Construction' },
    ],
  },
  {
    name: 'Kerr County',
    note: 'Standing R&B closure table · 830-257-2993',
    links: [
      {
        label: 'Closures ↗',
        url: 'https://kerrcountytx.gov/kerr-county-all-departments/kerr-county-road-and-bridge',
      },
      { label: 'Facebook ↗', url: 'https://www.facebook.com/kerrcountytexas' },
    ],
  },
  {
    name: 'Gillespie County',
    note: 'Emergency Management road & flood updates · 830-997-7521',
    links: [
      {
        label: 'EM Page ↗',
        url: 'https://www.gillespiecounty.gov/1196/Emergency-Management-Fire-Rescue-EMS',
      },
      {
        label: 'Facebook ↗',
        url: 'https://www.facebook.com/people/FredericksburgGillespie-County-TX-Emergency-Management/61584893912658/',
      },
    ],
  },
  {
    name: 'Llano County',
    note: 'OEM Facebook posts R&B & TxDOT closures',
    links: [
      { label: 'OEM FB ↗', url: 'https://www.facebook.com/LlanoCountyOEM' },
      { label: 'County ↗', url: 'https://www.llanocounty.gov/' },
    ],
  },
  {
    name: 'Burnet County',
    note: 'Event-driven flood/closure lists · 512-756-5420',
    links: [
      { label: 'Sheriff FB ↗', url: 'https://www.facebook.com/burnetsheriff' },
      { label: 'County ↗', url: 'https://www.burnetcountytexas.org/' },
    ],
  },
  {
    name: 'Blanco County',
    note: 'No county closure feed · Judge 830-868-4266',
    links: [
      { label: 'Roads Desk ↗', url: 'https://blanco.report/topics/roads-and-traffic' },
      { label: 'Notices ↗', url: 'https://www.co.blanco.tx.us/page/blanco.Public.Notices' },
    ],
  },
  {
    name: 'Bandera County',
    note: 'Event-driven flood lists · R&B 830-796-4524',
    links: [
      { label: 'Sheriff FB ↗', url: 'https://www.facebook.com/banderacountysheriff' },
      { label: 'R&B ↗', url: 'https://www.banderacounty.gov/page/road.bridge' },
    ],
  },
  {
    name: 'Medina County',
    note: 'Event-driven flood closure lists',
    links: [
      { label: 'OEM FB ↗', url: 'https://www.facebook.com/MedinaCountyOEM' },
      { label: 'County ↗', url: 'https://www.medinacountytexas.org/' },
    ],
  },
  {
    name: 'Kimble County',
    note: 'Sheriff advisories & flood closures',
    links: [
      { label: 'Sheriff FB ↗', url: 'https://www.facebook.com/kimblecountysheriff' },
      { label: 'County ↗', url: 'https://www.co.kimble.tx.us/' },
    ],
  },
  {
    name: 'Real County',
    note: 'No online county feed (use DriveTexas) · Sheriff 830-232-5201',
    links: [
      { label: 'Sheriff ↗', url: 'https://www.co.real.tx.us/page/real.Sheriff' },
      { label: 'County ↗', url: 'https://www.co.real.tx.us/' },
    ],
  },
  {
    name: 'Mason County',
    note: 'No online county feed (use DriveTexas) · R&B 325-347-2302',
    links: [{ label: 'County ↗', url: 'https://www.co.mason.tx.us/page/mason.Home' }],
  },
];

export function alertFocusId(alert: RoadCondition): string {
  const trimmed = alert.id?.trim();
  if (trimmed) return trimmed;
  return `${alert.road}|${alert.type}|${alert.from}|${alert.to}`;
}

export function isCuratedAlert(alert: RoadCondition): boolean {
  return alert.source === 'curated';
}

export function displaySourceLabel(alert: RoadCondition): string {
  const trimmed = alert.source_label?.trim();
  if (trimmed) return trimmed;
  return isCuratedAlert(alert) ? 'Curated source' : TXDOT_SOURCE_LABEL;
}

export function displaySourceUrl(alert: RoadCondition, fallbackUrl?: string | null): string | null {
  const trimmed = alert.source_url?.trim();
  if (trimmed && trimmed.startsWith('https://')) return trimmed;
  if (isCuratedAlert(alert)) return null;
  if (fallbackUrl && fallbackUrl.startsWith('https://')) return fallbackUrl;
  return TXDOT_SOURCE_URL;
}

export function displayDatesSuffix(alert: RoadCondition): string {
  if (alert.verified_on && alert.valid_until) {
    return ` · Verified ${alert.verified_on} · valid thru ${alert.valid_until}`;
  }
  if (alert.verified_on) return ` · Verified ${alert.verified_on}`;
  if (alert.valid_until) return ` · Valid thru ${alert.valid_until}`;
  return '';
}

export function alertBadgeInfo(alert: RoadCondition): { cls: string; label: string } {
  if (alert.type === 'Z') return { cls: 'cond-badge cond-badge-closed', label: 'CLOSED' };
  if (alert.seal) return { cls: 'cond-badge cond-badge-seal', label: 'CHIP SEAL' };
  if (alert.type === 'F') return { cls: 'cond-badge cond-badge-flood', label: 'FLOODING' };
  if (alert.type === 'D') return { cls: 'cond-badge cond-badge-work', label: 'DAMAGE' };
  return { cls: 'cond-badge cond-badge-work', label: 'WORK' };
}

export function alertPriority(alert: RoadCondition): number {
  if (alert.type === 'Z') return 0;
  if (alert.seal) return 1;
  if (alert.type === 'D') return 2;
  if (alert.type === 'F') return 3;
  return 4;
}

export function alertMatchesFilter(alert: RoadCondition, filter: ConditionsFilter): boolean {
  if (filter === 'closed') return alert.type === 'Z';
  if (filter === 'seal') return alert.seal;
  return true;
}

function isAsciiAlnum(ch: string): boolean {
  const code = ch.charCodeAt(0);
  return (code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
}

function roadNameVariants(road: string): string[] {
  const trimmed = road.trim().toLowerCase();
  if (!trimmed || trimmed === 'texas highway') return [];
  const tokens = trimmed.split(/[\s-]+/).filter(Boolean);
  if (tokens.length === 0) return [];

  const variants: string[] = [];
  const pushUnique = (cand: string) => {
    if (cand.length >= 2 && /[a-z0-9]/.test(cand) && !variants.includes(cand)) {
      variants.push(cand);
    }
  };

  pushUnique(trimmed);
  pushUnique(tokens.join(' '));
  pushUnique(tokens.join('-'));
  pushUnique(tokens.join(''));

  if (tokens.length === 1) {
    const tok = tokens[0];
    const m = /^([a-z]+)(\d.*)$/.exec(tok);
    if (m) {
      pushUnique(`${m[1]} ${m[2]}`);
      pushUnique(`${m[1]}-${m[2]}`);
    }
  }
  return variants;
}

export function roadNameMatchesText(road: string, text: string): boolean {
  const variants = roadNameVariants(road);
  if (variants.length === 0) return false;
  const haystack = text.toLowerCase();
  if (!haystack) return false;

  for (const needle of variants) {
    let from = 0;
    while (from <= haystack.length - needle.length) {
      const idx = haystack.indexOf(needle, from);
      if (idx === -1) break;
      const end = idx + needle.length;
      const prevOk = idx === 0 || !isAsciiAlnum(haystack[idx - 1]);
      const nextOk = end >= haystack.length || !isAsciiAlnum(haystack[end]);
      if (prevOk && nextOk) return true;
      from = idx + 1;
    }
  }
  return false;
}

function alertWithinBounds(alert: RoadCondition, bounds: Bounds): boolean {
  if (alert.lat == null || alert.lon == null) return true;
  return (
    alert.lon >= bounds[0] - ROUTE_ALERT_BOUNDS_PAD_DEG &&
    alert.lon <= bounds[2] + ROUTE_ALERT_BOUNDS_PAD_DEG &&
    alert.lat >= bounds[1] - ROUTE_ALERT_BOUNDS_PAD_DEG &&
    alert.lat <= bounds[3] + ROUTE_ALERT_BOUNDS_PAD_DEG
  );
}

export function alertDistanceToUserMi(
  alert: RoadCondition,
  userLoc: Coordinate,
): number | null {
  if (alert.lat == null || alert.lon == null) return null;
  if (!Number.isFinite(alert.lat) || !Number.isFinite(alert.lon)) return null;
  return haversineDistanceMi(userLoc[0], userLoc[1], alert.lon, alert.lat);
}

function roadSortKey(road: string): [string, number, string] {
  const lower = road.trim().toLowerCase();
  const m = /^(\D*?)(\d+)/.exec(lower);
  if (m) {
    const num = Number.parseInt(m[2], 10);
    return [m[1].trim(), Number.isFinite(num) ? num : Number.MAX_SAFE_INTEGER, lower];
  }
  return [lower, Number.MAX_SAFE_INTEGER, lower];
}

export function cmpAlertSeverityAndRoad(a: RoadCondition, b: RoadCondition): number {
  const pri = alertPriority(a) - alertPriority(b);
  if (pri !== 0) return pri;

  const [ap, an, al] = roadSortKey(a.road);
  const [bp, bn, bl] = roadSortKey(b.road);
  if (ap !== bp) return ap < bp ? -1 : 1;
  if (an !== bn) return an - bn;
  if (al !== bl) return al < bl ? -1 : 1;

  const af = a.from.toLowerCase();
  const bf = b.from.toLowerCase();
  if (af !== bf) return af < bf ? -1 : 1;

  const aid = alertFocusId(a);
  const bid = alertFocusId(b);
  return aid < bid ? -1 : aid > bid ? 1 : 0;
}

export function sortAlerts(
  alerts: RoadCondition[],
  userLocation: Coordinate | null,
  preferSeverity: boolean,
): RoadCondition[] {
  const copy = [...alerts];
  if (userLocation && !preferSeverity) {
    copy.sort((a, b) => {
      const da = alertDistanceToUserMi(a, userLocation);
      const db = alertDistanceToUserMi(b, userLocation);
      if (da !== null && db !== null && da !== db) return da - db;
      if (da !== null && db === null) return -1;
      if (da === null && db !== null) return 1;
      return cmpAlertSeverityAndRoad(a, b);
    });
  } else {
    copy.sort(cmpAlertSeverityAndRoad);
  }
  return copy;
}

export function matchedRouteIdsForAlert(
  alert: RoadCondition,
  catalog: CatalogIndex,
): string[] {
  if (alert.route_ids && alert.route_ids.length > 0) {
    const valid = new Set(
      catalog.objects.filter((o) => o.key.kind === 'route').map((o) => o.key.id),
    );
    const out: string[] = [];
    for (const id of alert.route_ids) {
      if (valid.has(id) && !out.includes(id)) out.push(id);
    }
    return out;
  }

  if (isCuratedAlert(alert)) return [];

  return catalog.objects
    .filter(
      (o) =>
        o.key.kind === 'route' &&
        alertWithinBounds(alert, o.bounds) &&
        roadNameMatchesText(alert.road, o.search_text),
    )
    .map((o) => o.key.id);
}

export function matchingAlertsForRoute(
  alerts: RoadCondition[],
  routeId: string,
  via: string | null | undefined,
  title: string,
  bounds: Bounds | undefined,
): RoadCondition[] {
  return alerts
    .filter((a) => {
      if (a.route_ids && a.route_ids.length > 0) {
        return a.route_ids.includes(routeId);
      }
      if (isCuratedAlert(a)) return false;
      const boundsOk = !bounds || alertWithinBounds(a, bounds);
      return (
        boundsOk &&
        ((via ? roadNameMatchesText(a.road, via) : false) || roadNameMatchesText(a.road, title))
      );
    })
    .sort((a, b) => {
      const pri = alertPriority(a) - alertPriority(b);
      if (pri !== 0) return pri;
      return a.road < b.road ? -1 : a.road > b.road ? 1 : 0;
    });
}

export function routeAlertSummaryMap(
  alerts: RoadCondition[],
  catalog: CatalogIndex | null,
): Map<string, [number, boolean]> {
  const summary = new Map<string, [number, boolean]>();
  if (!catalog) return summary;
  for (const alert of alerts) {
    const isClosure = alert.type === 'Z';
    for (const rid of matchedRouteIdsForAlert(alert, catalog)) {
      const prev = summary.get(rid) ?? [0, false];
      summary.set(rid, [prev[0] + 1, prev[1] || isClosure]);
    }
  }
  return summary;
}
