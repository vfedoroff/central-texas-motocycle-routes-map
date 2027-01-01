package export

import (
	"bytes"
	"context"
	"encoding/xml"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/uber/h3-go/v4"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

func repoRoot(t *testing.T) string {
	t.Helper()
	return filepath.Clean(filepath.Join("..", ".."))
}

func TestExpandRoadTokensAlphanumeric(t *testing.T) {
	tx := ExpandRoadTokens("FM 1431 and RM337 loop", []string{"fm", "rm", "rr"})
	if !strings.Contains(tx, "fm1431") || !strings.Contains(tx, "1431") || !strings.Contains(tx, "rm 337") || !strings.Contains(tx, "337") {
		t.Fatalf("unexpected TX tokens: %q", tx)
	}
	fl := ExpandRoadTokens("Coastal SR A1A scenic", []string{"sr", "cr"})
	if !strings.Contains(fl, "sra1a") || !strings.Contains(fl, "a1a") {
		t.Fatalf("unexpected FL alphanumeric tokens: %q", fl)
	}
}

func TestNormalizePlaceTown(t *testing.T) {
	addrTX := "101 Main St, Fredericksburg, TX 78624"
	if got := NormalizePlaceTown(&addrTX, "tx"); got == nil || *got != "Fredericksburg" {
		t.Fatalf("expected TX town 'Fredericksburg', got %v", got)
	}
	addrFL := "200 Ocean Blvd, St. Augustine, FL 32080"
	if got := NormalizePlaceTown(&addrFL, "fl"); got == nil || *got != "St. Augustine, FL" {
		t.Fatalf("expected FL town 'St. Augustine, FL', got %v", got)
	}
}

func TestSimplifyOverviewPreservesLoop(t *testing.T) {
	loop := []catalog.Coordinate{
		{-98.0, 30.0},
		{-98.00001, 30.005},
		{-98.0, 30.01},
		{-97.99, 30.01},
		{-97.99, 30.0},
		{-98.0, 30.0},
	}
	s := SimplifyOverview(loop, DefaultOverviewToleranceM)
	if len(s) < 4 || s[0] != s[len(s)-1] {
		t.Fatalf("closed loop not preserved: %+v", s)
	}
}

func TestGPXTrackAndRouteValidXML(t *testing.T) {
	obj := &catalog.Object{
		Key:   catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "sample-loop"},
		Title: "Sample & Loop",
		Geometry: []catalog.Coordinate{
			{-98.0, 30.0},
			{-98.01, 30.02},
			{-98.02, 30.0},
			{-98.0, 30.0},
		},
	}
	trk, err := RenderGPXTrack(obj, nil)
	if err != nil {
		t.Fatal(err)
	}
	if err := xml.Unmarshal(trk, new(any)); err != nil {
		t.Fatalf("invalid GPX track XML: %v", err)
	}
	rte, err := RenderGPXRoute(obj, nil)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Contains(rte, []byte("trp:ViaPoint")) {
		t.Fatalf("expected Garmin trp:ViaPoint in GPX route:\n%s", string(rte))
	}
	if err := xml.Unmarshal(rte, new(any)); err != nil {
		t.Fatalf("invalid GPX route XML: %v", err)
	}
	// Route geometry is derived from OpenStreetMap data, so every GPX
	// file must carry the ODbL attribution in its metadata.
	for _, doc := range [][]byte{trk, rte} {
		for _, want := range []string{
			`<copyright author="OpenStreetMap contributors">`,
			`<license>https://opendatacommons.org/licenses/odbl/1-0/</license>`,
			`<link href="https://www.openstreetmap.org/copyright">`,
		} {
			if !bytes.Contains(doc, []byte(want)) {
				t.Fatalf("GPX metadata missing %s:\n%s", want, string(doc))
			}
		}
	}
}

func TestPlacesAlongRouteBboxPrefilterParity(t *testing.T) {
	route := &catalog.Object{
		Key:   catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "r1"},
		Title: "Route 1",
		Geometry: []catalog.Coordinate{
			{-98.5, 30.2},
			{-98.4, 30.25},
		},
		Route: &catalog.RoutePayload{},
	}
	cat := &catalog.Collection{
		Objects: []catalog.Object{
			*route,
			{
				Key:   catalog.ObjectKey{Kind: catalog.ObjectKindPlace, ID: "near"},
				Title: "Near Place",
				Place: &catalog.PlacePayload{Coordinates: catalog.Coordinate{-98.45, 30.225}},
			},
			{
				Key:   catalog.ObjectKey{Kind: catalog.ObjectKindPlace, ID: "far"},
				Title: "Far Place",
				Place: &catalog.PlacePayload{Coordinates: catalog.Coordinate{-99.5, 31.2}},
			},
		},
	}
	_, nearby := RoutePlaces(route, cat, 2000, 10)
	if len(nearby) != 1 || nearby[0].Key.ID != "near" {
		t.Fatalf("expected only 'near', got %+v", nearby)
	}
}

func TestComputeSiteVersionIgnoresSocialAndDownloads(t *testing.T) {
	dir := t.TempDir()
	for _, p := range []string{"static/site.css", "social/routes/a-og.jpg", "downloads/routes/a.gpx", "catalog-index.json"} {
		full := filepath.Join(dir, p)
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte("v1"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	v1, err := ComputeSiteVersion(dir)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "social/routes/a-og.jpg"), []byte("changed-social"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "downloads/routes/a.gpx"), []byte("changed-gpx"), 0o644); err != nil {
		t.Fatal(err)
	}
	v2, err := ComputeSiteVersion(dir)
	if err != nil {
		t.Fatal(err)
	}
	if v1 != v2 {
		t.Fatalf("expected site_version unchanged for /social/ and /downloads/, got %s vs %s", v1, v2)
	}
	if err := os.WriteFile(filepath.Join(dir, "static/site.css"), []byte("v2"), 0o644); err != nil {
		t.Fatal(err)
	}
	v3, err := ComputeSiteVersion(dir)
	if err != nil {
		t.Fatal(err)
	}
	if v3 == v1 {
		t.Fatal("expected site_version to change when /static/site.css changes")
	}
}

func TestFCCCacheFilenameParityWithRealCache(t *testing.T) {
	root := repoRoot(t)
	reg, _ := catalog.LoadStateRegistry(root)
	cat, loadDiags := catalog.LoadForStates(root, reg, "")
	if len(loadDiags) > 0 {
		t.Fatalf("load catalog: %+v", loadDiags)
	}
	got := CacheFilenameForObjects(cat.Objects)
	cachePath := filepath.Join(root, ".cache", "fcc-coverage", got)
	if _, err := os.Stat(cachePath); err != nil {
		t.Fatalf("FCC cache filename mismatch: generated %q, stat error: %v", got, err)
	}
}

func TestZipsPrefixMatchingAndCacheHit(t *testing.T) {
	tx := []catalog.StateConfig{{Code: "tx", ZipPrefixes: []string{"733", "750-799", "885"}}}
	if !MatchesZIPPrefixes("78701", tx) || !MatchesZIPPrefixes("73301", tx) || !MatchesZIPPrefixes("88510", tx) {
		t.Fatal("expected TX zips to match")
	}
	if MatchesZIPPrefixes("33101", tx) {
		t.Fatal("expected FL zip not to match TX")
	}
	data, meta, err := EnsureZIPCache(context.Background(), filepath.Join(repoRoot(t), ".cache", "census-zips"), tx)
	if err != nil || len(data) < 1000 || meta.DatasetYear != "2023" {
		t.Fatalf("expected TX zips cache hit, got len=%d meta=%+v err=%v", len(data), meta, err)
	}
}

func TestFCCDissolveProducesValidPolygon(t *testing.T) {
	cell, err := h3.LatLngToCell(h3.NewLatLng(30.25, -98.5), fccRes7)
	if err != nil {
		t.Fatal(err)
	}
	feats, err := dissolveCellsToFeatures([]h3.Cell{cell}, "no_service", "2026-12-31", nil)
	if err != nil || len(feats) != 1 || feats[0].Properties.AreaSqMi <= 0 {
		t.Fatalf("unexpected H3 dissolve output: feats=%+v err=%v", feats, err)
	}
	if math.IsNaN(feats[0].Properties.AreaSqMi) {
		t.Fatal("area is NaN")
	}
}

func TestBuildStatesManifestSanitizesInternalFields(t *testing.T) {
	reg, _ := catalog.LoadStateRegistry(repoRoot(t))
	m := BuildStatesManifest(reg)
	if m.SchemaVersion != 1 || len(m.ActiveStates) != 1 || m.ActiveStates[0] != "tx" {
		t.Fatalf("unexpected states manifest: %+v", m)
	}
	if len(m.States[0].Overlays) == 0 || m.States[0].Overlays[0].URL != "/data/overlays/tx/hill-country.geojson" {
		t.Fatalf("unexpected overlay URL: %+v", m.States[0].Overlays)
	}
}
