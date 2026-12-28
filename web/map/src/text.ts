/** Strip inline Markdown emphasis markers (* and **) for plain-text titles/labels. */
export function stripMarkdownInline(input: string): string {
  if (!input) return '';
  return input
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/\*([^*]+)\*/g, '$1')
    .replace(/\*/g, '')
    .replace(/\s{2,}/g, ' ')
    .trim();
}

export function placeCategoryLabel(cat?: string | null): string {
  switch ((cat ?? '').toLowerCase()) {
    case 'viewpoint':
      return 'Viewpoint';
    case 'food':
      return 'Food & Drink';
    case 'landmark':
      return 'Landmark';
    case 'stop':
      return 'Stop';
    case 'nature':
      return 'Nature';
    case 'history':
      return 'History';
    case 'film':
      return 'Film Locations';
    case 'other':
      return 'Other';
    default:
      return cat ? cat.charAt(0).toUpperCase() + cat.slice(1) : 'Stop';
  }
}

export function placeCategoryDescription(cat?: string | null): string | null {
  switch ((cat ?? '').toLowerCase()) {
    case 'film':
      return 'Movie & TV filming sites';
    default:
      return null;
  }
}

export function formatRideTime(minutes?: number | null): string | null {
  if (minutes == null || !Number.isFinite(minutes) || minutes <= 0) return null;
  const rounded = Math.max(15, Math.round(minutes / 5) * 5);
  const hrs = Math.floor(rounded / 60);
  const mins = rounded % 60;
  if (hrs === 0) return `~${mins} min`;
  if (mins === 0) return `~${hrs} hr`;
  return `~${hrs} hr ${mins} min`;
}

export function formatHumanDate(isoDate: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate.trim());
  if (!m) return isoDate;
  const months = [
    'January',
    'February',
    'March',
    'April',
    'May',
    'June',
    'July',
    'August',
    'September',
    'October',
    'November',
    'December',
  ];
  const monthIdx = Number(m[2]) - 1;
  const day = Number(m[3]);
  if (monthIdx < 0 || monthIdx > 11 || day < 1 || day > 31) return isoDate;
  return `${months[monthIdx]} ${day}, ${m[1]}`;
}

export function normalizeRoadQuery(q: string): string {
  return q
    .toLowerCase()
    .replace(/\b(fm|rm|rr|sh|tx|us|cr|pr)\s+(\d+[a-z]?)\b/g, '$1$2')
    .trim();
}

export const JARGON_DEFINITIONS: Record<string, string> = {
  twisty: 'Frequent curves requiring steady lean transitions and moderate speed (roughly 2.5–4.5 turns/mi).',
  technical: 'Tight curves, hairpins, or steep grades that reward smooth throttle and braking control.',
  flowing: 'Sweeping, rhythmic curves with good sightlines and comfortable pacing.',
  cruising: 'Open, straighter highways and relaxed ranch roads built for steady mileage.',
  'turns/mi': 'Average number of distinct curves per mile along the route geometry.',
  twistiness: 'Combined score of curve count, tightness, and peak 5-mile density computed from route geometry.',
  grade: 'Road steepness expressed as rise over run percentage (e.g., 8% = 8 ft climb per 100 ft).',
  'chip seal': 'Pavement treatment of sprayed asphalt topped with loose gravel; expect reduced traction until swept.',
  'fm/rm/rr': 'Texas road prefixes: Farm-to-Market (FM), Ranch-to-Market (RM), and Ranch Road (RR).',
  txdot: 'Texas Department of Transportation, source of live state highway closure and roadwork alerts.',
};
