package enrich

import (
	"context"
	"encoding/json"
	"math"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

func TestComputeRouteCurvinessStraightVsTwisty(t *testing.T) {
	straight := make([]model.Coordinate, 0, 20)
	for i := range 20 {
		straight = append(straight, model.Coordinate{-98.0 + float64(i)*0.002, 30.0})
	}
	c := ComputeRouteCurviness(straight, 2.3)
	if c == nil {
		t.Fatal("expected curviness result for straight route")
	}
	if c.TotalTurns != 0 || c.Level != model.CurvinessCruising {
		t.Fatalf("unexpected straight curviness: %+v", c)
	}

	twisty := make([]model.Coordinate, 0, 40)
	for i := range 40 {
		lon := -98.0 + float64(i)*0.0005
		lat := 30.0 + 0.0008*math.Sin(float64(i)*0.9)
		twisty = append(twisty, model.Coordinate{lon, lat})
	}
	tc := ComputeRouteCurviness(twisty, 1.5)
	if tc == nil || tc.TotalTurns == 0 || tc.Score <= 0 {
		t.Fatalf("expected non-zero turns for twisty route, got %+v", tc)
	}
}

func TestComputeRouteElevationHysteresisAndProfile(t *testing.T) {
	samples := [][2]float64{
		{0.0, 100},
		{0.5, 102}, // noise below 15ft hysteresis
		{1.0, 130}, // climb
		{1.5, 160},
		{2.0, 120}, // descent
	}
	elev := ComputeRouteElevation(samples, 2.0, "2026-12-31")
	if elev == nil {
		t.Fatal("expected elevation result")
	}
	if elev.GainFt == 0 || elev.LossFt == 0 || elev.ReliefFt == 0 {
		t.Fatalf("unexpected elevation summary: %+v", elev)
	}
	if len(elev.Profile) != len(samples) {
		t.Fatalf("expected %d profile points, got %d", len(samples), len(elev.Profile))
	}
}

func TestProcessOSMElementsUsesStateFuelHints(t *testing.T) {
	route := &model.CatalogObject{
		Key: model.ObjectKey{Kind: model.ObjectKindRoute, ID: "demo-loop"},
		Geometry: []model.Coordinate{
			{-98.000, 30.000},
			{-98.000, 30.050},
			{-98.000, 30.100},
		},
		Route: &model.RoutePayload{DistanceMi: 7.0, RouteType: model.RouteTypeCorridor},
	}
	lat1, lon1 := 30.010, -98.000
	lat2, lon2 := 30.012, -98.000
	lat3, lon3 := 30.013, -98.000
	elements := []overpassElement{
		{
			Type: "node", ID: 1, Lat: &lat1, Lon: &lon1,
			Tags: map[string]string{"amenity": "fuel", "name": "Publix Gas"},
		},
		{
			Type: "node", ID: 2, Lat: &lat2, Lon: &lon2,
			Tags: map[string]string{"amenity": "fuel", "name": "Generic Stop"},
		},
		{
			Type: "node", ID: 3, Lat: &lat3, Lon: &lon3,
			Tags: map[string]string{"amenity": "fuel", "name": "Wawa Food Market"},
		},
	}
	stateCfg := &model.StateConfig{
		Code: "fl",
		FuelHints: model.FuelHints{
			BigBoxChains:    []string{"publix"},
			PreferredBrands: []string{"wawa"},
		},
	}
	res := ProcessOSMElements(elements, route, nil, model.RouteOverrideEntry{}, nil, stateCfg, "2026-12-31")
	if len(res.Fuel.Stops) != 1 || res.Fuel.Stops[0].Name != "Wawa Food Market" {
		t.Fatalf("expected Wawa to survive state big-box filter & win thinning, got %+v", res.Fuel.Stops)
	}
}

func TestFetchRouteElevationAndFCCMocked(t *testing.T) {
	elevSrv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_ = json.NewEncoder(w).Encode(map[string]any{
			"status": "OK",
			"results": []map[string]any{
				{"elevation": 200.0},
				{"elevation": 230.0},
				{"elevation": 210.0},
			},
		})
	}))
	defer elevSrv.Close()

	coords := []model.Coordinate{{-98.0, 30.0}, {-98.0, 30.002}, {-98.0, 30.005}}
	elev, err := FetchRouteElevation(context.Background(), elevSrv.Client(), elevSrv.URL, coords, 0.35, "2026-12-31")
	if err != nil || elev == nil || elev.GainFt == 0 {
		t.Fatalf("unexpected mocked elevation: elev=%+v err=%v", elev, err)
	}

	fccSrv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_ = json.NewEncoder(w).Encode(map[string]any{
			"type":     "FeatureCollection",
			"features": []any{},
		})
	}))
	defer fccSrv.Close()

	longCoords := []model.Coordinate{{-98.0, 30.0}, {-98.0, 30.02}}
	cov, err := EnrichRouteFromFCC(context.Background(), fccSrv.Client(), fccSrv.URL, longCoords, 1.4, "2026-12-31")
	if err != nil || cov == nil || cov.NoServiceMi == 0 {
		t.Fatalf("unexpected mocked FCC coverage: cov=%+v err=%v", cov, err)
	}
}

func TestGeometrySHA256Deterministic(t *testing.T) {
	coords := []model.Coordinate{{-98.123456, 30.654321}}
	h1 := GeometrySHA256(coords)
	h2 := GeometrySHA256(coords)
	if len(h1) != 64 || h1 != h2 {
		t.Fatalf("unexpected hash: %q vs %q", h1, h2)
	}
}
