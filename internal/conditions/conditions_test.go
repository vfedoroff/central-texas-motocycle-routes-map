package conditions

import (
	"context"
	"encoding/json"
	"errors"
	"slices"
	"sync/atomic"
	"testing"
	"testing/synctest"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
)

func TestPrettifiesTxDOTRoutesAndStripsHTML(t *testing.T) {
	if got := PrettifyRoute("RM0336"); got != "RM 336" {
		t.Fatalf("RM0336: got %q", got)
	}
	if got := PrettifyRoute("IH0035"); got != "IH 35" {
		t.Fatalf("IH0035: got %q", got)
	}
	if got := PrettifyRoute("FM1431"); got != "FM1431" {
		t.Fatalf("FM1431: got %q", got)
	}
	if got := PrettifyRoute("   "); got != "Texas highway" {
		t.Fatalf("blank: got %q", got)
	}
	if got := StripHTML("<p>Chip seal &amp; loose&nbsp;aggregate   ahead</p>"); got != "Chip seal & loose aggregate ahead" {
		t.Fatalf("StripHTML: got %q", got)
	}
	if !IsSealCoat("Seal coat operations Mon-Fri") {
		t.Fatalf("expected seal coat match")
	}
	if IsSealCoat("Bridge deck repair") {
		t.Fatalf("unexpected seal coat match")
	}
}

func TestFormatsIANATimezonesForDSTAndNonDST(t *testing.T) {
	winter, _ := time.Parse(time.RFC3339, "2026-01-15T18:05:00Z")
	if got := FormatLocalTimeLabel(winter, "America/Chicago"); got != "12:05 PM CT" {
		t.Fatalf("winter CT: got %q", got)
	}
	summer, _ := time.Parse(time.RFC3339, "2026-07-15T18:05:00Z")
	if got := FormatLocalTimeLabel(summer, "America/Chicago"); got != "1:05 PM CT" {
		t.Fatalf("summer CT: got %q", got)
	}
	// Arizona does not observe DST (always MST = UTC-7).
	if got := FormatLocalTimeLabel(winter, "America/Phoenix"); got != "11:05 AM MT" {
		t.Fatalf("winter AZ: got %q", got)
	}
	if got := FormatLocalTimeLabel(summer, "America/Phoenix"); got != "11:05 AM MT" {
		t.Fatalf("summer AZ: got %q", got)
	}
}

func TestNormalizesAndSortsTxDOTFeaturesWithRouteMatching(t *testing.T) {
	m := matcher.New([]matcher.NamedRoute{
		{ID: "three-sisters", Coords: []catalog.Coordinate{{-99.75, 29.70}, {-99.75, 29.80}}},
	})
	raw := json.RawMessage(`{
		"type": "FeatureCollection",
		"features": [
			{
				"type": "Feature",
				"geometry": {"type": "LineString", "coordinates": [[-99.75, 29.71], [-99.75, 29.72]]},
				"properties": {
					"CNSTRNT_TYPE_CD": "C",
					"RTE_NM": "RM0336",
					"COND_LMT_FROM_DSCR": "Mile <b>1</b>",
					"COND_LMT_TO_DSCR": "Mile 5",
					"COND_DSCR": "Chip seal work",
					"CNSTRNT_DETOUR_FLAG": "N"
				}
			},
			{
				"type": "Feature",
				"geometry": {"type": "LineString", "coordinates": [[-97.70, 30.25], [-97.70, 30.26]]},
				"properties": {
					"CNSTRNT_TYPE_CD": "Z",
					"RTE_NM": "IH0035",
					"COND_LMT_FROM_DSCR": "Exit 230",
					"COND_LMT_TO_DSCR": "Exit 232",
					"COND_DSCR": "Full closure",
					"CNSTRNT_DETOUR_FLAG": "Y"
				}
			}
		]
	}`)

	items := NormalizeTxDOTFeatures(raw, m, 150.0)
	if len(items) != 2 {
		t.Fatalf("expected 2 items, got %d", len(items))
	}
	if items[0].Alert.Kind != "Z" || items[0].Alert.Road != "IH 35" || !items[0].Alert.Detour || len(items[0].Alert.RouteIDs) != 0 {
		t.Fatalf("unexpected first item: %+v", items[0].Alert)
	}
	if items[1].Alert.Kind != "C" || items[1].Alert.Road != "RM 336" || !items[1].Alert.Seal || items[1].Alert.From != "Mile 1" || !slices.Equal(items[1].Alert.RouteIDs, []string{"three-sisters"}) {
		t.Fatalf("unexpected second item: %+v", items[1].Alert)
	}
}

type stubProvider struct {
	id      string
	scope   Scope
	states  []string
	ttl     time.Duration
	timeout time.Duration
	calls   atomic.Int32
	fn      func(ctx context.Context) ([]Event, error)
}

func (p *stubProvider) ID() string             { return p.id }
func (p *stubProvider) Scope() Scope           { return p.scope }
func (p *stubProvider) States() []string       { return p.states }
func (p *stubProvider) Label() string          { return p.id }
func (p *stubProvider) TTL() time.Duration     { return p.ttl }
func (p *stubProvider) Timeout() time.Duration { return p.timeout }
func (p *stubProvider) Fetch(ctx context.Context, _ *matcher.Matcher, _ float64) ([]Event, error) {
	p.calls.Add(1)
	return p.fn(ctx)
}

func TestAggregatorIsolatesProviderFailureAndReportsDegraded(t *testing.T) {
	healthy := &stubProvider{
		id:      "healthy-state",
		scope:   ScopeState,
		states:  []string{"tx"},
		ttl:     time.Minute,
		timeout: time.Second,
		fn: func(_ context.Context) ([]Event, error) {
			return []Event{{
				Alert: Alert{
					ID:          "a1",
					Road:        "FM 165",
					Kind:        "Z",
					Severity:    "critical",
					SourceID:    "healthy-state",
					SourceScope: ScopeState,
					States:      []string{"tx"},
					RouteIDs:    []string{},
				},
			}}, nil
		},
	}
	failing := &stubProvider{
		id:      "failing-county",
		scope:   ScopeCounty,
		states:  []string{"tx"},
		ttl:     time.Minute,
		timeout: time.Second,
		fn: func(_ context.Context) ([]Event, error) {
			return nil, errors.New("county feed down")
		},
	}

	agg := NewAggregator(matcher.New(nil), nil, []Provider{healthy, failing}, nil, 150.0, 30*time.Second)
	snap, err := agg.Get(context.Background(), "tx")
	if err != nil {
		t.Fatalf("expected partial success, got error: %v", err)
	}
	if snap.Stale {
		t.Fatalf("expected Stale=false when a live provider succeeded")
	}
	if len(snap.Items) != 1 || snap.Items[0].Alert.ID != "a1" {
		t.Fatalf("unexpected items: %+v", snap.Items)
	}
	if !slices.Equal(snap.DegradedProviders, []string{"failing-county"}) {
		t.Fatalf("expected degraded_providers=[failing-county], got %v", snap.DegradedProviders)
	}
}

func TestAggregatorTTLExpiryAndFailureCooldownSynctest(t *testing.T) {
	synctest.Test(t, func(t *testing.T) {
		shouldFail := false
		prov := &stubProvider{
			id:      "tx-test",
			scope:   ScopeState,
			states:  []string{"tx"},
			ttl:     10 * time.Second,
			timeout: time.Second,
			fn: func(_ context.Context) ([]Event, error) {
				if shouldFail {
					return nil, errors.New("upstream down")
				}
				return []Event{{Alert: Alert{ID: "ok1", Road: "RM 12", Kind: "C", RouteIDs: []string{}}}}, nil
			},
		}
		agg := NewAggregator(matcher.New(nil), nil, []Provider{prov}, nil, 150.0, 30*time.Second)

		// Initial fetch fills cache.
		if _, err := agg.Get(context.Background(), "tx"); err != nil {
			t.Fatalf("initial fetch: %v", err)
		}
		if prov.calls.Load() != 1 {
			t.Fatalf("expected 1 call, got %d", prov.calls.Load())
		}

		// Within TTL -> cache hit.
		time.Sleep(5 * time.Second)
		if _, err := agg.Get(context.Background(), "tx"); err != nil {
			t.Fatalf("cached fetch: %v", err)
		}
		if prov.calls.Load() != 1 {
			t.Fatalf("expected cache hit (1 call), got %d", prov.calls.Load())
		}

		// After TTL expires and upstream fails -> stale returned, cooldown kicks in.
		shouldFail = true
		time.Sleep(6 * time.Second)
		snap, err := agg.Get(context.Background(), "tx")
		if err != nil || !snap.Stale {
			t.Fatalf("expected stale snapshot, got stale=%v err=%v", snap != nil && snap.Stale, err)
		}
		if prov.calls.Load() != 2 {
			t.Fatalf("expected 2 calls, got %d", prov.calls.Load())
		}

		// Inside failure cooldown -> no retry.
		time.Sleep(10 * time.Second)
		if _, err := agg.Get(context.Background(), "tx"); err != nil {
			t.Fatalf("cooldown fetch: %v", err)
		}
		if prov.calls.Load() != 2 {
			t.Fatalf("expected cooldown to block retry (2 calls), got %d", prov.calls.Load())
		}

		// After cooldown expires and upstream recovers -> live fetch succeeds.
		shouldFail = false
		time.Sleep(21 * time.Second)
		snap, err = agg.Get(context.Background(), "tx")
		if err != nil || snap.Stale {
			t.Fatalf("expected recovered live snapshot, got stale=%v err=%v", snap != nil && snap.Stale, err)
		}
		if prov.calls.Load() != 3 {
			t.Fatalf("expected 3 calls after cooldown recovery, got %d", prov.calls.Load())
		}
	})
}
