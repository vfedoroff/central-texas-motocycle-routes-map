import { type Bounds, type ObjectKey, compareObjectKeys, objectKeyStr } from './types';

export const MAX_CONCURRENT_REQUESTS = 4;
export const MAX_OVERVIEW_CACHE = 200;
export const MAX_ATTACHED_LAYERS = 200;

export interface OverviewCandidate {
  key: ObjectKey;
  overviewUrl: string;
  bounds: Bounds;
  color: string | null;
  centerDistanceSq: number;
}

export function distanceToViewportCenterSq(objBounds: Bounds, vpBounds: Bounds): number {
  const objCx = (objBounds[0] + objBounds[2]) / 2;
  const objCy = (objBounds[1] + objBounds[3]) / 2;
  const vpCx = (vpBounds[0] + vpBounds[2]) / 2;
  const vpCy = (vpBounds[1] + vpBounds[3]) / 2;
  const dx = objCx - vpCx;
  const dy = objCy - vpCy;
  return dx * dx + dy * dy;
}

export function sortAndCapCandidates(
  candidates: OverviewCandidate[],
  selectedKey: ObjectKey | null,
  limit: number,
): [OverviewCandidate[], boolean] {
  const selId = selectedKey ? objectKeyStr(selectedKey) : null;
  const sorted = [...candidates].sort((a, b) => {
    const aSel = selId !== null && objectKeyStr(a.key) === selId;
    const bSel = selId !== null && objectKeyStr(b.key) === selId;
    if (aSel !== bSel) return aSel ? -1 : 1;
    if (a.centerDistanceSq !== b.centerDistanceSq) {
      return a.centerDistanceSq - b.centerDistanceSq;
    }
    return compareObjectKeys(a.key, b.key);
  });
  const exceeded = sorted.length > limit;
  return [sorted.slice(0, limit), exceeded];
}

export class LruCache<V> {
  private readonly capacity: number;
  private readonly map = new Map<string, V>();

  constructor(capacity: number) {
    this.capacity = capacity;
  }

  get(key: string): V | undefined {
    const val = this.map.get(key);
    if (val === undefined) return undefined;
    // Refresh recency using Map insertion order.
    this.map.delete(key);
    this.map.set(key, val);
    return val;
  }

  insert(key: string, val: V): string | null {
    let evictedKey: string | null = null;
    if (this.map.has(key)) {
      this.map.delete(key);
    } else if (this.map.size >= this.capacity) {
      const oldest = this.map.keys().next();
      if (!oldest.done) {
        this.map.delete(oldest.value);
        evictedKey = oldest.value;
      }
    }
    this.map.set(key, val);
    return evictedKey;
  }

  contains(key: string): boolean {
    return this.map.has(key);
  }

  remove(key: string): V | undefined {
    const val = this.map.get(key);
    this.map.delete(key);
    return val;
  }

  get size(): number {
    return this.map.size;
  }
}

export class LoaderState {
  generation = 0;
  private targetFilterGeneration = 0;
  private targetOrder: string[] = [];
  cache = new LruCache<unknown>(MAX_OVERVIEW_CACHE);
  attachedLayers = new Set<string>();
  targetKeys = new Set<string>();
  pendingQueue: OverviewCandidate[] = [];
  activeRequests = 0;
  hasError = false;

  setTargetCandidates(
    filterGeneration: number,
    candidates: OverviewCandidate[],
  ): { toRemove: string[]; toAdd: Array<[ObjectKey, unknown]> } {
    const targetOrder = candidates.map((c) => objectKeyStr(c.key));
    const sameTarget =
      this.targetFilterGeneration === filterGeneration &&
      this.targetOrder.length === targetOrder.length &&
      this.targetOrder.every((k, i) => k === targetOrder[i]);
    if (sameTarget) {
      return { toRemove: [], toAdd: [] };
    }

    this.targetFilterGeneration = filterGeneration;
    this.targetOrder = targetOrder;
    this.generation += 1;
    this.targetKeys = new Set(targetOrder);
    this.pendingQueue = [];
    this.hasError = false;

    const toRemove: string[] = [];
    for (const k of this.attachedLayers) {
      if (!this.targetKeys.has(k)) toRemove.push(k);
    }
    for (const k of toRemove) {
      this.attachedLayers.delete(k);
    }

    const toAdd: Array<[ObjectKey, unknown]> = [];
    for (const cand of candidates) {
      const id = objectKeyStr(cand.key);
      const cached = this.cache.get(id);
      if (cached !== undefined) {
        if (!this.attachedLayers.has(id)) {
          this.attachedLayers.add(id);
          toAdd.push([cand.key, cached]);
        }
      } else {
        this.pendingQueue.push(cand);
      }
    }
    return { toRemove, toAdd };
  }

  nextRequest(): OverviewCandidate | null {
    if (this.activeRequests < MAX_CONCURRENT_REQUESTS && this.pendingQueue.length > 0) {
      this.activeRequests += 1;
      return this.pendingQueue.shift() ?? null;
    }
    return null;
  }

  completeRequest(
    reqGeneration: number,
    key: ObjectKey,
    val: unknown | null,
  ): { add: [ObjectKey, unknown] | null; remove: string | null } {
    if (this.activeRequests > 0) this.activeRequests -= 1;
    if (reqGeneration !== this.generation) return { add: null, remove: null };

    if (val === null) {
      this.hasError = true;
      return { add: null, remove: null };
    }

    const id = objectKeyStr(key);
    const evicted = this.cache.insert(id, val);
    let remove: string | null = null;
    if (evicted && this.attachedLayers.delete(evicted)) {
      remove = evicted;
    }

    let add: [ObjectKey, unknown] | null = null;
    if (this.targetKeys.has(id)) {
      this.attachedLayers.add(id);
      add = [key, val];
    }
    return { add, remove };
  }
}
