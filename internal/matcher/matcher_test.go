package matcher

import (
	"encoding/json"
	"path/filepath"
	"slices"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

func TestMatchesNearbyAndIntersectingSegmentsOnly(t *testing.T) {
	m := New([]NamedRoute{
		{ID: "rm-336", Coords: []catalog.Coordinate{{-99.7500, 29.7000}, {-99.7500, 29.8000}}},
		{ID: "far-route", Coords: []catalog.Coordinate{{-98.0000, 30.0000}, {-98.0000, 30.1000}}},
	})

	crossing := json.RawMessage(`{"type":"LineString","coordinates":[[-99.7600,29.7500],[-99.7400,29.7500]]}`)
	if got := m.MatchGeometry(crossing, 150.0); !slices.Equal(got, []string{"rm-336"}) {
		t.Fatalf("crossing: expected [rm-336], got %v", got)
	}

	closeSeg := json.RawMessage(`{"type":"LineString","coordinates":[[-99.7494,29.7200],[-99.7494,29.7400]]}`)
	if got := m.MatchGeometry(closeSeg, 150.0); !slices.Equal(got, []string{"rm-336"}) {
		t.Fatalf("close: expected [rm-336], got %v", got)
	}

	away := json.RawMessage(`{"type":"LineString","coordinates":[[-99.7448,29.7200],[-99.7448,29.7400]]}`)
	if got := m.MatchGeometry(away, 150.0); len(got) != 0 {
		t.Fatalf("away: expected empty, got %v", got)
	}
}

func TestLoadsRealRepositorySnapshotAndDownsamplesCleanly(t *testing.T) {
	root := filepath.Clean(filepath.Join("..", ".."))
	snapshot, err := LoadSnapshot(root)
	if err != nil {
		t.Fatalf("LoadSnapshot failed: %v", err)
	}
	if snapshot.Counts.Routes < 30 || snapshot.Counts.Places < 150 || snapshot.CatalogVersion == "" {
		t.Fatalf("unexpected snapshot counts=%+v version=%q", snapshot.Counts, snapshot.CatalogVersion)
	}

	point := json.RawMessage(`{"type":"Point","coordinates":[-98.848575,30.437375]}`)
	matched := snapshot.Matcher.MatchGeometry(point, 150.0)
	if !slices.Contains(matched, "willow-city-loop-enchanted-rock-run") {
		t.Fatalf("expected willow-city-loop-enchanted-rock-run in matches, got %v", matched)
	}

	if !snapshot.CatalogIDs.Contains("place", "fuel-curated-foodie-s-corner") {
		t.Fatalf("expected curated fuel stop slug to be indexed")
	}
	if !snapshot.CatalogIDs.Contains("place", "fuel-osm-way-131447019") {
		t.Fatalf("expected osm fuel stop slug to be indexed")
	}

	// Phase 0.2: verify 50m downsampling parity against full-resolution R-tree at 150m threshold.
	reg, _ := catalog.LoadStateRegistry(root)
	cat, diags := catalog.LoadForStates(root, reg, "")
	if len(diags) > 0 {
		t.Fatalf("load catalog: %+v", diags)
	}
	var routes []NamedRoute
	for i := range cat.Objects {
		obj := &cat.Objects[i]
		if obj.Key.Kind == catalog.ObjectKindRoute && len(obj.Geometry) > 0 {
			routes = append(routes, NamedRoute{ID: obj.Key.ID, Coords: obj.Geometry})
		}
	}
	full := NewWithSpacing(routes, 0)
	down := NewWithSpacing(routes, DefaultDownsampleSpacing)
	if down.SegmentCount() >= full.SegmentCount() {
		t.Fatalf("expected downsampled segment count (%d) < full (%d)", down.SegmentCount(), full.SegmentCount())
	}
	t.Logf("R-tree segments: full=%d downsampled=%d (%.1f%% reduction)",
		full.SegmentCount(), down.SegmentCount(),
		100.0*(1.0-float64(down.SegmentCount())/float64(full.SegmentCount())))

	// Sample representative vertices across every route and compare match sets at 150m.
	for _, r := range routes {
		step := max(len(r.Coords)/5, 1)
		for idx := 0; idx < len(r.Coords); idx += step {
			pt := r.Coords[idx]
			raw, _ := json.Marshal(map[string]any{"type": "Point", "coordinates": []float64{pt[0], pt[1]}})
			want := full.MatchGeometry(raw, 150.0)
			got := down.MatchGeometry(raw, 150.0)
			if !slices.Equal(want, got) {
				t.Fatalf("downsampling mismatch on route %s idx=%d: full=%v down=%v", r.ID, idx, want, got)
			}
		}
	}
}
