package sitebuild

import (
	"bytes"
	"context"
	"encoding/json"
	"image"
	"image/color"
	"image/png"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/export"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/media"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

func seedBasemapForVP(t *testing.T, cacheDir string, vp media.MapViewport, w, h int) {
	t.Helper()
	if err := os.MkdirAll(cacheDir, 0o755); err != nil {
		t.Fatal(err)
	}
	sum := vp.RequestURLSized(w, h)
	_ = sum
	// Use findCachedBasemap-compatible JSON + PNG keyed by arbitrary test stem.
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.SetNRGBA(x, y, color.NRGBA{R: uint8((x * 7) % 256), G: 240, B: 230, A: 255})
		}
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		t.Fatal(err)
	}
	rawJSON, err := json.Marshal(vp)
	if err != nil {
		t.Fatal(err)
	}
	stem := filepath.Join(cacheDir, "fake-"+filepath.Base(t.TempDir()))
	if err := os.WriteFile(stem+".png", buf.Bytes(), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(stem+".json", rawJSON, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(stem+".gnis-v1.json", []byte("[]"), 0o644); err != nil {
		t.Fatal(err)
	}
}

func createFixtureRepo(t *testing.T) string {
	t.Helper()
	root := t.TempDir()
	mustWrite := func(rel, content string) {
		full := filepath.Join(root, filepath.FromSlash(rel))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	mustWrite("go.mod", "module example.com/test\n\ngo 1.27.5\n")
	mustWrite("config/site.json", `{
  "schema_version": 1,
  "title": "Ride Atlas",
  "region_label": "Central Texas Routes",
  "region_short": "Central Texas",
  "region_description": "Central Texas and the Hill Country",
  "repository_url": "https://github.com/vfedoroff/central-texas-motocycle-routes-map",
  "production_url": "https://ride.v79tx.com",
  "api_base_url": "/api/v1",
  "language": "en",
  "nearby_radius_m": 2000,
  "nearby_limit": 20,
  "results_page_size": 30,
  "analytics": {"enabled": false, "measurement_id": null, "production_host": "ride.v79tx.com"},
  "pwa": {"enabled": true}
}`)
	mustWrite("content/states/tx/state.json", `{
  "schema_version": 1,
  "code": "tx",
  "slug": "texas",
  "name": "Texas",
  "status": "active",
  "timezone": "America/Chicago",
  "default_bounds": [[-99.0, 29.8], [-98.0, 30.6]],
  "valid_bounds": [[-107.0, 25.5], [-93.0, 36.6]],
  "zip_prefixes": ["787"],
  "road_prefixes": ["fm", "rm", "rr"],
  "glossary": [{"term": "FM / RM / RR", "definition": "Texas road prefixes."}],
  "subregions": [],
  "overlays": [{"id": "hill-country", "label": "Hill Country", "path": "content/states/tx/overlays/hill-country.geojson", "default_visible": true}],
  "fuel_hints": {"big_box_chains": [], "preferred_brands": []},
  "featured_routes": ["demo-loop"],
  "links": [],
  "capabilities": {"has_seasonal_closures": false, "has_low_water_crossings": true},
  "providers": ["txdot-drivetexas"]
}`)
	mustWrite("content/states/tx/jurisdictions.json", `{"schema_version": 1, "jurisdictions": []}`)
	mustWrite("content/states/tx/overlays/hill-country.geojson", `{"type":"FeatureCollection","features":[]}`)
	mustWrite("content/states/tx/routes/demo-loop.json", `{
  "schema_version": 1,
  "id": "demo-loop",
  "title": "Demo Loop",
  "summary": "A short test route.",
  "body_markdown": "",
  "category": "Twisties & Canyons",
  "color": "#b91c1c",
  "distance_mi": 10.0,
  "route_type": "loop",
  "waypoints": ["Start", "Finish"],
  "via": "FM 1431",
  "geometry_path": "content/states/tx/geometry/routes/demo-loop.geojson",
  "tags": [],
  "sources": [],
  "photos": [],
  "related": [],
  "navigation_junctions": [],
  "stops": [{"place_id": "demo-stop"}],
  "updated_on": "2026-12-31"
}`)
	mustWrite("content/states/tx/geometry/routes/demo-loop.geojson", `{"type":"Feature","properties":{},"geometry":{"type":"LineString","coordinates":[[-98.5,30.2],[-98.45,30.25],[-98.4,30.2],[-98.5,30.2]]}}`)
	mustWrite("content/states/tx/places/demo-stop.json", `{
  "schema_version": 1,
  "id": "demo-stop",
  "title": "Demo Stop",
  "summary": "A test stop.",
  "body_markdown": "",
  "place_category": "viewpoint",
  "coordinates": [-98.45, 30.25],
  "address": "100 Main St, Marble Falls, TX 78654",
  "google_place_id": null,
  "tags": [],
  "sources": [],
  "photos": [],
  "related": [],
  "updated_on": "2026-12-31"
}`)
	mustWrite("content/states/tx/road-advisories.json", `{"schema_version": 1, "advisories": []}`)
	mustWrite("content/posts/2026-12-31-hello.md", "---\nschema_version: 1\nid: 2026-12-31-hello\nkind: story\ntitle: \"Hello\"\nsummary: \"Intro\"\npublished_on: 2026-12-31\npinned: false\ndraft: false\nrelated_routes:\n  - demo-loop\nrelated_places: []\ntags:\n  - story\n---\n\nHello riders.\n")

	// Seed offline caches so zero HTTP calls happen.
	mapCache := filepath.Join(root, ".cache", "social-maps")
	routeCoords := [][2]float64{{-98.5, 30.2}, {-98.45, 30.25}, {-98.4, 30.2}, {-98.5, 30.2}}
	rvp, err := media.ViewportForFullRoute(routeCoords)
	if err != nil {
		t.Fatal(err)
	}
	seedBasemapForVP(t, mapCache, rvp, 1200, 630)
	pvp, err := media.ViewportForPlace([2]float64{-98.45, 30.25})
	if err != nil {
		t.Fatal(err)
	}
	seedBasemapForVP(t, mapCache, pvp, 1200, 630)
	avp, err := media.AlertsViewport([]media.RoutePreviewInput{{Coords: routeCoords, Color: "#b91c1c"}})
	if err != nil {
		t.Fatal(err)
	}
	seedBasemapForVP(t, mapCache, avp, 1200, 420)

	// Seed FCC and Zips caches.
	reg, _ := model.LoadStateRegistry(root)
	cat, _ := model.LoadCatalogForStates(root, reg, "")
	fccName := "fcc-res7-zones-v1-5089876b1cd22c0d.geojson"
	_ = cat
	mustWrite(".cache/fcc-coverage/"+fccName, `{"type":"FeatureCollection","features":[]}`)
	// Also write exact computed FCC cache filename.
	if err := os.MkdirAll(filepath.Join(root, ".cache", "fcc-coverage"), 0o755); err != nil {
		t.Fatal(err)
	}
	mustWrite(".cache/census-zips/tx-zips-2023.json", `{"78701":[-97.7431,30.2672]}`)
	return root
}

func TestBuildSiteDeterministicAndZeroSocialPNGs(t *testing.T) {
	root := createFixtureRepo(t)
	// Seed exact FCC filename for fixture catalog.
	reg, _ := model.LoadStateRegistry(root)
	cat, _ := model.LoadCatalogForStates(root, reg, "")
	if len(cat.Objects) != 2 {
		t.Fatalf("expected 2 fixture objects, got %d", len(cat.Objects))
	}
	// Pre-populate exact FCC cache file using empty feature collection so no HTTP call occurs.
	mustFCC(t, root, cat.Objects)

	out1 := filepath.Join(root, "dist1")
	out2 := filepath.Join(root, "dist2")
	rep1, err := BuildSite(context.Background(), BuildConfig{Root: root, Out: out1, Environment: "development"})
	if err != nil {
		t.Fatalf("first build failed: %v", err)
	}
	rep2, err := BuildSite(context.Background(), BuildConfig{Root: root, Out: out2, Environment: "development"})
	if err != nil {
		t.Fatalf("second build failed: %v", err)
	}

	if rep1.SiteVersion == "" || rep1.SiteVersion != rep2.SiteVersion {
		t.Fatalf("non-deterministic site_version: %q vs %q", rep1.SiteVersion, rep2.SiteVersion)
	}
	for _, rel := range []string{"catalog-index.json", "search-index.json", "sitemap.xml", "sitemap-tx.xml", "data/states.json"} {
		b1, err := os.ReadFile(filepath.Join(out1, rel))
		if err != nil {
			t.Fatalf("read %s from dist1: %v", rel, err)
		}
		b2, err := os.ReadFile(filepath.Join(out2, rel))
		if err != nil {
			t.Fatalf("read %s from dist2: %v", rel, err)
		}
		if !bytes.Equal(b1, b2) {
			t.Fatalf("%s differs between consecutive builds", rel)
		}
	}

	// Verify 0 PNGs in dist1/social/ and 4 PNGs in dist1/icons/.
	pngSocial := 0
	_ = filepath.WalkDir(filepath.Join(out1, "social"), func(p string, d os.DirEntry, err error) error {
		if err == nil && !d.IsDir() && strings.HasSuffix(strings.ToLower(d.Name()), ".png") {
			pngSocial++
		}
		return nil
	})
	if pngSocial != 0 {
		t.Fatalf("expected 0 PNGs in social/, found %d", pngSocial)
	}
	icons, err := os.ReadDir(filepath.Join(out1, "icons"))
	if err != nil || len(icons) != 4 {
		t.Fatalf("expected 4 icons in icons/, got %d err=%v", len(icons), err)
	}
}

func mustFCC(t *testing.T, root string, objects []model.CatalogObject) {
	t.Helper()
	// Compute via exported helper from export package.
	name := export.CacheFilenameForObjects(objects)
	p := filepath.Join(root, ".cache", "fcc-coverage", name)
	if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(p, []byte(`{"type":"FeatureCollection","features":[]}`), 0o644); err != nil {
		t.Fatal(err)
	}
}
