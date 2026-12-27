import { describe, expect, it } from 'vitest';
import {
  LoaderState,
  LruCache,
  MAX_ATTACHED_LAYERS,
  type OverviewCandidate,
  sortAndCapCandidates,
} from '../loader';

function makeCandidates(count: number): OverviewCandidate[] {
  return Array.from({ length: count }, (_, i) => ({
    key: { kind: 'route' as const, id: `r-${i}` },
    overviewUrl: `/overview/${i}`,
    bounds: [0, 0, 1, 1] as [number, number, number, number],
    color: null,
    centerDistanceSq: i,
  }));
}

describe('loader', () => {
  it('evicts least-recently-used entry when over capacity', () => {
    const cache = new LruCache<number>(3);
    expect(cache.insert('a', 1)).toBeNull();
    expect(cache.insert('b', 2)).toBeNull();
    expect(cache.insert('c', 3)).toBeNull();
    expect(cache.get('a')).toBe(1);
    expect(cache.insert('d', 4)).toBe('b');
    expect(cache.contains('b')).toBe(false);
    expect(cache.contains('a')).toBe(true);
  });

  it('prioritizes selected key and caps candidates', () => {
    const cands = makeCandidates(3);
    const [sorted, exceeded] = sortAndCapCandidates(cands, cands[2].key, 2);
    expect(exceeded).toBe(true);
    expect(sorted.map((c) => c.key.id)).toEqual(['r-2', 'r-0']);
  });

  it('enforces 4-request concurrency cap and ignores stale generations', () => {
    const loader = new LoaderState();
    loader.setTargetCandidates(1, makeCandidates(8));
    const gen1 = loader.generation;
    const reqs = [
      loader.nextRequest(),
      loader.nextRequest(),
      loader.nextRequest(),
      loader.nextRequest(),
    ];
    expect(reqs.every(Boolean)).toBe(true);
    expect(loader.nextRequest()).toBeNull();

    // Advance generation
    loader.setTargetCandidates(2, makeCandidates(8).reverse());
    const stale = loader.completeRequest(gen1, reqs[0]!.key, { type: 'Feature' });
    expect(stale.add).toBeNull();
    expect(loader.cache.size).toBe(0);
    expect(loader.activeRequests).toBe(3);
    expect(loader.nextRequest()).not.toBeNull();
  });

  it('evicts attached layers cleanly when cache reaches cap', () => {
    const loader = new LoaderState();
    const [targets, exceeded] = sortAndCapCandidates(makeCandidates(205), null, MAX_ATTACHED_LAYERS);
    expect(exceeded).toBe(true);
    loader.setTargetCandidates(1, targets);
    let req = loader.nextRequest();
    while (req) {
      loader.completeRequest(loader.generation, req.key, { type: 'Feature' });
      req = loader.nextRequest();
    }
    expect(loader.cache.size).toBe(200);
    expect(loader.attachedLayers.size).toBe(200);
    const { remove } = loader.completeRequest(
      loader.generation,
      { kind: 'route', id: 'extra' },
      { type: 'Feature' },
    );
    expect(remove).toBe('route:r-0');
    expect(loader.attachedLayers.has('route:r-0')).toBe(false);
  });
});
