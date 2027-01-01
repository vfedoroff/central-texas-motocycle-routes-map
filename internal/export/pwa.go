package export

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"io/fs"
	"math"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

// OfflineResource describes a single cached file in offline-manifest.json or a route pack.
type OfflineResource struct {
	URL       string `json:"url"`
	SHA256    string `json:"sha256"`
	SizeBytes uint64 `json:"size_bytes"`
	Required  bool   `json:"required,omitempty"`
}

// RouteOfflinePack mirrors dist/data/offline/routes/{id}.json.
type RouteOfflinePack struct {
	SchemaVersion uint32            `json:"schema_version"`
	Key           catalog.ObjectKey `json:"key"`
	PackVersion   string            `json:"pack_version"`
	Resources     []OfflineResource `json:"resources"`
}

// OfflinePackRef links a route to its pack manifest URL in offline-manifest.json.
type OfflinePackRef struct {
	Key         catalog.ObjectKey `json:"key"`
	ManifestURL string            `json:"manifest_url"`
}

// GlobalOfflineManifest mirrors dist/offline-manifest.json.
type GlobalOfflineManifest struct {
	SchemaVersion uint32            `json:"schema_version"`
	SiteVersion   string            `json:"site_version"`
	Shell         []OfflineResource `json:"shell"`
	Packs         []OfflinePackRef  `json:"packs"`
}

// GenerateBrandIcon renders the procedural Ride Atlas PNG app icon (stays PNG in dist/icons/).
func GenerateBrandIcon(size int, maskable bool) ([]byte, error) {
	img := image.NewNRGBA(image.Rect(0, 0, size, size))
	bg := color.NRGBA{R: 0x0f, G: 0x17, B: 0x2a, A: 0xff}
	road := color.NRGBA{R: 0x33, G: 0x41, B: 0x55, A: 0xff}
	border := color.NRGBA{R: 0x64, G: 0x74, B: 0x8b, A: 0xff}
	center := color.NRGBA{R: 0xf5, G: 0x9e, B: 0x0b, A: 0xff}

	sz := float64(size)
	half := sz * 0.5
	radius := sz * 0.44
	if maskable {
		radius = sz * 0.38
	}
	roadHalf := sz * 0.07
	borderHalf := roadHalf + 2.0
	lineHalf := sz * 0.0125

	for y := range size {
		for x := range size {
			img.SetNRGBA(x, y, bg)
		}
	}

	// Draw S-curve road centerline ny = 0.55 * sin(nx * PI).
	steps := size * 6
	for i := 0; i <= steps; i++ {
		t := float64(i)/float64(steps)*2.0 - 1.0 // -1..1
		px := half + t*radius
		py := half - 0.55*math.Sin(t*math.Pi)*radius
		fillCircle(img, px, py, borderHalf, border)
	}
	for i := 0; i <= steps; i++ {
		t := float64(i)/float64(steps)*2.0 - 1.0
		px := half + t*radius
		py := half - 0.55*math.Sin(t*math.Pi)*radius
		fillCircle(img, px, py, roadHalf, road)
	}
	for i := 0; i <= steps; i++ {
		t := float64(i)/float64(steps)*2.0 - 1.0
		px := half + t*radius
		py := half - 0.55*math.Sin(t*math.Pi)*radius
		fillCircle(img, px, py, lineHalf, center)
	}

	var buf bytes.Buffer
	if err := png.Encode(&buf, img); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func fillCircle(img *image.NRGBA, cx, cy, r float64, c color.NRGBA) {
	b := img.Bounds()
	minX := max(b.Min.X, int(math.Floor(cx-r)))
	maxX := min(b.Max.X-1, int(math.Ceil(cx+r)))
	minY := max(b.Min.Y, int(math.Floor(cy-r)))
	maxY := min(b.Max.Y-1, int(math.Ceil(cy+r)))
	r2 := r * r
	for y := minY; y <= maxY; y++ {
		dy := float64(y) + 0.5 - cy
		for x := minX; x <= maxX; x++ {
			dx := float64(x) + 0.5 - cx
			if dx*dx+dy*dy <= r2 {
				img.SetNRGBA(x, y, c)
			}
		}
	}
}

// ComputeSiteVersion computes a deterministic SHA-256 over staging files,
// excluding /service-worker.js, /offline-manifest.json, /social/*, and /downloads/* (Phase 0.3).
func ComputeSiteVersion(stagingRoot string) (string, error) {
	type fileEntry struct {
		rel  string
		hash string
	}
	var entries []fileEntry
	err := filepath.WalkDir(stagingRoot, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			return nil
		}
		rel, err := filepath.Rel(stagingRoot, p)
		if err != nil {
			return err
		}
		urlPath := "/" + filepath.ToSlash(rel)
		if urlPath == "/service-worker.js" || urlPath == "/offline-manifest.json" ||
			strings.HasPrefix(urlPath, "/social/") || strings.HasPrefix(urlPath, "/downloads/") {
			return nil
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		sum := sha256.Sum256(data)
		entries = append(entries, fileEntry{rel: urlPath, hash: hex.EncodeToString(sum[:])})
		return nil
	})
	if err != nil {
		return "", err
	}
	slices.SortFunc(entries, func(a, b fileEntry) int {
		return strings.Compare(a.rel, b.rel)
	})
	h := sha256.New()
	for _, e := range entries {
		_, _ = fmt.Fprintf(h, "%s:%s\n", e.rel, e.hash)
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

// HashStagingFile hashes a file under stagingRoot corresponding to urlPath.
func HashStagingFile(stagingRoot, urlPath string) (OfflineResource, bool) {
	rel := strings.TrimPrefix(urlPath, "/")
	if strings.HasSuffix(urlPath, "/") {
		rel += "index.html"
	}
	full := filepath.Join(stagingRoot, filepath.FromSlash(rel))
	data, err := os.ReadFile(full)
	if err != nil {
		return OfflineResource{}, false
	}
	sum := sha256.Sum256(data)
	return OfflineResource{
		URL:       urlPath,
		SHA256:    hex.EncodeToString(sum[:]),
		SizeBytes: uint64(len(data)),
	}, true
}

// ChooseOfflinePhotoVariant picks the largest variant with width <= 960, else the smallest variant.
func ChooseOfflinePhotoVariant(photo catalog.OutputPhoto) (string, bool) {
	if len(photo.Variants) == 0 {
		return "", false
	}
	var bestUnder *catalog.PhotoVariant
	smallest := &photo.Variants[0]
	for i := range photo.Variants {
		v := &photo.Variants[i]
		if v.Width < smallest.Width {
			smallest = v
		}
		if v.Width <= 960 && (bestUnder == nil || v.Width > bestUnder.Width) {
			bestUnder = v
		}
	}
	if bestUnder != nil {
		return bestUnder.URL, true
	}
	return smallest.URL, true
}

// BuildRouteOfflinePack builds the offline pack manifest for a single route.
func BuildRouteOfflinePack(stagingRoot string, routeDetail catalog.ObjectDetail, placeDetails map[string]catalog.ObjectDetail) RouteOfflinePack {
	id := routeDetail.Key.ID
	urls := []string{
		fmt.Sprintf("/routes/%s/", id),
		fmt.Sprintf("/data/routes/%s.json", id),
		fmt.Sprintf("/data/geometry/routes/%s.geojson", id),
		fmt.Sprintf("/downloads/routes/%s.gpx", id),
		fmt.Sprintf("/downloads/routes/%s-route.gpx", id),
	}
	for _, ph := range routeDetail.Photos {
		if u, ok := ChooseOfflinePhotoVariant(ph); ok {
			urls = append(urls, u)
		}
	}
	for _, st := range routeDetail.Stops {
		sid := st.Key.ID
		urls = append(urls, fmt.Sprintf("/places/%s/", sid), fmt.Sprintf("/data/places/%s.json", sid))
		if pd, ok := placeDetails[sid]; ok {
			for _, ph := range pd.Photos {
				if u, ok := ChooseOfflinePhotoVariant(ph); ok {
					urls = append(urls, u)
				}
			}
		}
	}

	seen := make(map[string]struct{}, len(urls))
	resources := make([]OfflineResource, 0, len(urls))
	for _, u := range urls {
		if _, dup := seen[u]; dup {
			continue
		}
		seen[u] = struct{}{}
		if res, ok := HashStagingFile(stagingRoot, u); ok {
			res.Required = true
			resources = append(resources, res)
		}
	}
	slices.SortFunc(resources, func(a, b OfflineResource) int {
		return strings.Compare(a.URL, b.URL)
	})

	h := sha256.New()
	for _, r := range resources {
		_, _ = fmt.Fprintf(h, "%s:%s:%d\n", r.URL, r.SHA256, r.SizeBytes)
	}
	return RouteOfflinePack{
		SchemaVersion: 1,
		Key:           routeDetail.Key,
		PackVersion:   hex.EncodeToString(h.Sum(nil)),
		Resources:     resources,
	}
}

// RenderManifestWebmanifest renders manifest.webmanifest JSON bytes.
func RenderManifestWebmanifest(siteTitle string) ([]byte, error) {
	manifest := map[string]any{
		"name":             siteTitle,
		"short_name":       siteTitle,
		"start_url":        "/",
		"scope":            "/",
		"display":          "standalone",
		"theme_color":      "#1e293b",
		"background_color": "#0f172a",
		"icons": []map[string]string{
			{"src": "/icons/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
			{"src": "/icons/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
			{"src": "/icons/icon-maskable-192.png", "sizes": "192x192", "type": "image/png", "purpose": "maskable"},
			{"src": "/icons/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"},
		},
	}
	return json.MarshalIndent(manifest, "", "  ")
}

// RenderServiceWorkerJS generates dist/service-worker.js embedding SITE_VERSION and SHELL_URLS.
func RenderServiceWorkerJS(siteVersion string, shellURLs []string) ([]byte, error) {
	sorted := slices.Clone(shellURLs)
	slices.Sort(sorted)
	sorted = slices.Compact(sorted)
	urlsJSON, err := json.Marshal(sorted)
	if err != nil {
		return nil, err
	}
	sw := fmt.Sprintf(`const SITE_VERSION = %q;
const SHELL_CACHE = %s;
const SHELL_URLS = %s;

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(SHELL_CACHE).then((cache) => cache.addAll(SHELL_URLS)).then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k.startsWith("ride-atlas-shell-") && k !== SHELL_CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener("message", (event) => {
  if (event.data && event.data.type === "SKIP_WAITING") {
    self.skipWaiting();
  }
});

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  if (url.pathname.startsWith("/api/")) return;
  if (/google-analytics|googletagmanager|openstreetmap|tile/.test(url.href)) return;

  if (req.mode === "navigate") {
    event.respondWith(
      fetch(req, { cache: "no-cache" })
        .then((res) => {
          if (res.status === 200) {
            const copy = res.clone();
            caches.open(SHELL_CACHE).then((cache) => cache.put(req, copy));
          }
          return res;
        })
        .catch(() => caches.match(req).then((hit) => hit || caches.match("/")))
    );
    return;
  }

  if (url.pathname.startsWith("/app/")) {
    event.respondWith(
      caches.match(req).then((hit) => hit || fetch(req).then((res) => {
        if (res.status === 200) {
          const copy = res.clone();
          caches.open(SHELL_CACHE).then((cache) => cache.put(req, copy));
        }
        return res;
      }))
    );
    return;
  }

  event.respondWith(
    fetch(req, { cache: "no-cache" })
      .then((res) => {
        if (res.status === 200 && SHELL_URLS.includes(url.pathname)) {
          const copy = res.clone();
          caches.open(SHELL_CACHE).then((cache) => cache.put(req, copy));
        }
        return res;
      })
      .catch(() => caches.match(req))
  );
});
`, siteVersion, "`ride-atlas-shell-${SITE_VERSION}`", string(urlsJSON))
	return []byte(sw), nil
}
