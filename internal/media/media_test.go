package media

import (
	"bytes"
	"context"
	"encoding/json"
	"image"
	"image/color"
	"image/jpeg"
	"image/png"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

func repoRoot(t *testing.T) string {
	t.Helper()
	return filepath.Clean(filepath.Join("..", ".."))
}

func TestSocialMapsCacheKeyParityWithRealCatalog(t *testing.T) {
	root := repoRoot(t)
	mapCacheDir := filepath.Join(root, ".cache", "social-maps")
	if _, err := os.Stat(mapCacheDir); err != nil {
		t.Skip("no .cache/social-maps present")
	}

	reg, _ := model.LoadStateRegistry(root)
	catalog, diags := model.LoadCatalogForStates(root, reg, "")
	if len(diags) > 0 {
		t.Fatalf("load catalog: %+v", diags)
	}

	routeHits, routes := 0, 0
	placeHits, places := 0, 0
	for i := range catalog.Objects {
		obj := &catalog.Objects[i]
		switch obj.Key.Kind {
		case model.ObjectKindRoute:
			if len(obj.Geometry) == 0 {
				continue
			}
			routes++
			vp, err := ViewportForFullRoute(toCoordPairs(obj.Geometry))
			if err != nil {
				t.Fatalf("viewport %s: %v", obj.Key.ID, err)
			}
			if _, _, ok := findCachedBasemap(vp, fullExportW, fullExportH, mapCacheDir); ok {
				routeHits++
			} else {
				t.Errorf("MISS route %s", obj.Key.ID)
			}
		case model.ObjectKindPlace:
			if obj.Place == nil {
				continue
			}
			places++
			vp, err := ViewportForPlace([2]float64{obj.Place.Coordinates[0], obj.Place.Coordinates[1]})
			if err != nil {
				t.Fatalf("viewport place %s: %v", obj.Key.ID, err)
			}
			if _, _, ok := findCachedBasemap(vp, fullExportW, fullExportH, mapCacheDir); ok {
				placeHits++
			} else {
				t.Errorf("MISS place %s", obj.Key.ID)
			}
		}
	}
	t.Logf("social-maps cache hits: routes=%d/%d places=%d/%d", routeHits, routes, placeHits, places)
	if routeHits != routes || placeHits != places {
		t.Fatalf("expected 100%% cache hits, got routes=%d/%d places=%d/%d", routeHits, routes, placeHits, places)
	}
}

func TestRenderRouteAndPlaceJPEGOutputsNoPNGs(t *testing.T) {
	tmp := t.TempDir()
	mapCache := filepath.Join(tmp, "social-maps")
	outDir := filepath.Join(tmp, "dist-social")
	if err := os.MkdirAll(mapCache, 0o755); err != nil {
		t.Fatal(err)
	}

	coords := []model.Coordinate{{-98.5, 30.2}, {-98.4, 30.25}}
	vp, err := ViewportForFullRoute(toCoordPairs(coords))
	if err != nil {
		t.Fatal(err)
	}
	seedFakeBasemap(t, vp, fullExportW, fullExportH, mapCache)

	// Render concurrently to exercise thread-safety of font.Face creation under -race.
	var wg sync.WaitGroup
	errs := make(chan error, 4)
	for range 4 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			prev, err := RenderRouteImage(context.Background(), coords, "#b91c1c", "Test Route", 12.3, "Central Texas", outDir, "test-route", mapCache)
			if err != nil {
				errs <- err
				return
			}
			if !strings.HasSuffix(prev.OGFilename, ".jpg") || !strings.HasSuffix(prev.FullFilename, ".jpg") || !strings.HasSuffix(prev.CardFilename, ".jpg") {
				errs <- os.ErrInvalid
			}
		}()
	}
	wg.Wait()
	close(errs)
	for err := range errs {
		t.Fatalf("concurrent route render failed: %v", err)
	}

	entries, err := os.ReadDir(outDir)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if strings.HasSuffix(strings.ToLower(e.Name()), ".png") {
			t.Fatalf("unexpected PNG emitted in social dir: %s", e.Name())
		}
		if strings.Contains(e.Name(), "-og.") {
			raw, err := os.ReadFile(filepath.Join(outDir, e.Name()))
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.HasPrefix(raw, jpegMagic) {
				t.Fatalf("expected JPEG magic on %s", e.Name())
			}
			cfg, err := jpeg.DecodeConfig(bytes.NewReader(raw))
			if err != nil {
				t.Fatal(err)
			}
			if cfg.Width != 1200 || cfg.Height != 630 {
				t.Fatalf("expected 1200x630 OG JPEG, got %dx%d", cfg.Width, cfg.Height)
			}
		}
	}
}

func seedFakeBasemap(t *testing.T, vp MapViewport, w, h int, mapCache string) {
	t.Helper()
	pngPath, jsonPath, err := vp.cachePathsSized(mapCache, w, h)
	if err != nil {
		t.Fatal(err)
	}
	img := image.NewNRGBA(image.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.SetNRGBA(x, y, color.NRGBA{R: uint8((x * 13) % 256), G: 235, B: 225, A: 255})
		}
	}
	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(pngPath, buf.Bytes(), 0o644); err != nil {
		t.Fatal(err)
	}
	ext, err := json.Marshal(vp)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(jsonPath, ext, 0o644); err != nil {
		t.Fatal(err)
	}
	// Also seed empty GNIS file so tests stay 100% offline.
	gnisPath := strings.TrimSuffix(pngPath, filepath.Ext(pngPath)) + ".gnis-v1.json"
	if err := os.WriteFile(gnisPath, []byte("[]"), 0o644); err != nil {
		t.Fatal(err)
	}
}
