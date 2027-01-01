package export

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"slices"
	"time"

	"github.com/uber/h3-go/v4"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

const (
	fccRes7QueryURL   = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/1/query"
	fccRes7MetaURL    = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/1?f=json"
	fccCacheVersion   = 1
	fccBboxPadDeg     = 0.25
	fccRouteProxKM    = 6.0
	fccPageSize       = 2000
	fccRes7           = 7
	fccZonesSource    = "FCC Broadband Data Collection (Mobile 4G/5G · H3 Res 7)"
	fccZonesSourceURL = "https://broadbandmap.fcc.gov/location-summary/mobile"
)

// FCCZonesMetadata describes the cached H3 dead-zone GeoJSON overlay for build-info.json.
type FCCZonesMetadata struct {
	FetchedOn      *string `json:"fetched_on"`
	SourceEditedOn *string `json:"source_edited_on"`
	Resolution     uint32  `json:"resolution"`
}

type fccZonesFC struct {
	Type     string `json:"type"`
	Metadata struct {
		FetchedOn      *string `json:"fetched_on,omitempty"`
		SourceEditedOn *string `json:"source_edited_on,omitempty"`
		Resolution     uint32  `json:"resolution"`
		CacheVersion   int     `json:"cache_version"`
		Source         string  `json:"source"`
		SourceURL      string  `json:"source_url"`
	} `json:"metadata"`
	Features []fccZoneFeature `json:"features"`
}

type fccZoneFeature struct {
	Type       string          `json:"type"`
	Geometry   fccZoneGeometry `json:"geometry"`
	Properties fccZoneProps    `json:"properties"`
}

type fccZoneGeometry struct {
	Type        string         `json:"type"`
	Coordinates [][][2]float64 `json:"coordinates"`
}

type fccZoneProps struct {
	Severity       string  `json:"severity"`
	AreaSqMi       float64 `json:"area_sq_mi"`
	Source         string  `json:"source"`
	SourceURL      string  `json:"source_url"`
	FetchedOn      string  `json:"fetched_on"`
	SourceEditedOn *string `json:"source_edited_on,omitempty"`
}

type fccRes7Attrs struct {
	H3Index           string   `json:"h3_res7_id"`
	BestAvailableTech *int     `json:"Best_Available_Tech"`
	ATT4G             *float64 `json:"ATT_4GLTE_minsignal"`
	TMobile4G         *float64 `json:"TMobile_4GLTE_minsignal"`
	Verizon4G         *float64 `json:"Verizon_4GLTE_minsignal"`
}

// MergedRegionBboxes computes padded, merged route bounding boxes matching Rust fcc_zones.rs.
func MergedRegionBboxes(objects []model.CatalogObject) [][4]float64 {
	var boxes [][4]float64
	for i := range objects {
		if objects[i].Key.Kind == model.ObjectKindRoute {
			if b, ok := objectBbox(&objects[i]); ok {
				boxes = append(boxes, b)
			}
		}
	}
	if len(boxes) == 0 {
		for i := range objects {
			if objects[i].Key.Kind == model.ObjectKindPlace {
				if b, ok := objectBbox(&objects[i]); ok {
					boxes = append(boxes, b)
				}
			}
		}
	}
	padded := make([][4]float64, 0, len(boxes))
	for _, b := range boxes {
		padded = append(padded, [4]float64{
			clampFloat(b[0]-fccBboxPadDeg, -180.0, 180.0),
			clampFloat(b[1]-fccBboxPadDeg, -85.0, 85.0),
			clampFloat(b[2]+fccBboxPadDeg, -180.0, 180.0),
			clampFloat(b[3]+fccBboxPadDeg, -85.0, 85.0),
		})
	}

	var merged [][4]float64
	for _, b := range padded {
		cur := b
		changed := true
		for changed {
			changed = false
			next := merged[:0]
			for _, m := range merged {
				if boxesIntersect(cur, m) {
					cur = [4]float64{
						math.Min(cur[0], m[0]),
						math.Min(cur[1], m[1]),
						math.Max(cur[2], m[2]),
						math.Max(cur[3], m[3]),
					}
					changed = true
				} else {
					next = append(next, m)
				}
			}
			merged = next
		}
		merged = append(merged, cur)
	}
	slices.SortFunc(merged, func(a, b [4]float64) int {
		for i := range 4 {
			if a[i] < b[i] {
				return -1
			}
			if a[i] > b[i] {
				return 1
			}
		}
		return 0
	})
	return merged
}

// CacheFilenameForBboxes returns the exact cache filename matching Rust fcc_zones.rs.
func CacheFilenameForBboxes(bboxes [][4]float64) string {
	h := sha256.New()
	_, _ = fmt.Fprintf(h, "fcc-res7-v%d:", fccCacheVersion)
	for _, b := range bboxes {
		_, _ = fmt.Fprintf(h, "%.2f,%.2f,%.2f,%.2f;", b[0], b[1], b[2], b[3])
	}
	sum := h.Sum(nil)
	return fmt.Sprintf("fcc-res7-zones-v%d-%s.geojson", fccCacheVersion, hex.EncodeToString(sum[:8]))
}

// CacheFilenameForObjects returns the cache filename for the given catalog objects.
func CacheFilenameForObjects(objects []model.CatalogObject) string {
	bboxes := MergedRegionBboxes(objects)
	if len(bboxes) == 0 {
		return "fcc-res7-zones-empty.geojson"
	}
	return CacheFilenameForBboxes(bboxes)
}

// EnsureFCCZonesCache loads the H3 Res-7 dead-zone GeoJSON from cacheDir,
// fetching from FCC ArcGIS FeatureServer/1 only on a cache miss.
func EnsureFCCZonesCache(ctx context.Context, cacheDir string, objects []model.CatalogObject) ([]byte, FCCZonesMetadata, error) {
	if err := os.MkdirAll(cacheDir, 0o755); err != nil {
		return nil, FCCZonesMetadata{}, fmt.Errorf("create fcc cache dir: %w", err)
	}
	bboxes := MergedRegionBboxes(objects)
	if len(bboxes) == 0 {
		empty := []byte(`{"type":"FeatureCollection","features":[]}`)
		return empty, FCCZonesMetadata{Resolution: fccRes7}, nil
	}

	filename := CacheFilenameForBboxes(bboxes)
	cachePath := filepath.Join(cacheDir, filename)
	if data, err := os.ReadFile(cachePath); err == nil && len(data) > 2 {
		return data, extractFCCMeta(data), nil
	}

	client := &http.Client{Timeout: 45 * time.Second}
	sourceEdited := fetchFCCLastEditDate(ctx, client)
	fetchedOn := time.Now().UTC().Format(time.DateOnly)

	covered := make(map[h3.Cell]struct{})
	weak := make(map[h3.Cell]struct{})
	for _, bb := range bboxes {
		rows, err := fetchFCCRes7Rows(ctx, client, bb)
		if err != nil {
			return nil, FCCZonesMetadata{}, err
		}
		for _, r := range rows {
			if r.H3Index == "" {
				continue
			}
			cell := h3.CellFromString(r.H3Index)
			if !cell.IsValid() {
				continue
			}
			covered[cell] = struct{}{}
			if isWeakHex(r) {
				weak[cell] = struct{}{}
			}
		}
	}

	routePts := subsampleRouteCoords(objects)
	noService := classifyUncoveredCells(bboxes, covered, routePts)
	weakCells := make([]h3.Cell, 0, len(weak))
	for c := range weak {
		weakCells = append(weakCells, c)
	}

	features := make([]fccZoneFeature, 0)
	weakFeats, err := dissolveCellsToFeatures(weakCells, "weak", fetchedOn, sourceEdited)
	if err != nil {
		return nil, FCCZonesMetadata{}, fmt.Errorf("dissolve weak h3 cells: %w", err)
	}
	noSvcFeats, err := dissolveCellsToFeatures(noService, "no_service", fetchedOn, sourceEdited)
	if err != nil {
		return nil, FCCZonesMetadata{}, fmt.Errorf("dissolve no_service h3 cells: %w", err)
	}
	features = append(features, weakFeats...)
	features = append(features, noSvcFeats...)

	fc := fccZonesFC{Type: "FeatureCollection", Features: features}
	fc.Metadata.FetchedOn = &fetchedOn
	fc.Metadata.SourceEditedOn = sourceEdited
	fc.Metadata.Resolution = fccRes7
	fc.Metadata.CacheVersion = fccCacheVersion
	fc.Metadata.Source = fccZonesSource
	fc.Metadata.SourceURL = fccZonesSourceURL

	encoded, err := json.Marshal(fc)
	if err != nil {
		return nil, FCCZonesMetadata{}, err
	}
	if err := writeFileAtomic(cachePath, encoded); err != nil {
		return nil, FCCZonesMetadata{}, err
	}
	return encoded, FCCZonesMetadata{
		FetchedOn:      &fetchedOn,
		SourceEditedOn: sourceEdited,
		Resolution:     fccRes7,
	}, nil
}

func extractFCCMeta(raw []byte) FCCZonesMetadata {
	var fc fccZonesFC
	if err := json.Unmarshal(raw, &fc); err != nil {
		return FCCZonesMetadata{Resolution: fccRes7}
	}
	res := fc.Metadata.Resolution
	if res == 0 {
		res = fccRes7
	}
	return FCCZonesMetadata{
		FetchedOn:      fc.Metadata.FetchedOn,
		SourceEditedOn: fc.Metadata.SourceEditedOn,
		Resolution:     res,
	}
}

func classifyUncoveredCells(bboxes [][4]float64, covered map[h3.Cell]struct{}, routePts []model.Coordinate) []h3.Cell {
	bboxCells := make(map[h3.Cell]struct{})
	for _, bb := range bboxes {
		poly := h3.GeoPolygon{
			GeoLoop: h3.GeoLoop{
				h3.NewLatLng(bb[1], bb[0]),
				h3.NewLatLng(bb[1], bb[2]),
				h3.NewLatLng(bb[3], bb[2]),
				h3.NewLatLng(bb[3], bb[0]),
			},
		}
		cells, err := h3.PolygonToCellsExperimental(poly, fccRes7, h3.ContainmentCenter)
		if err != nil {
			continue
		}
		for _, c := range cells {
			bboxCells[c] = struct{}{}
		}
	}

	uncovered := make(map[h3.Cell]struct{})
	for c := range bboxCells {
		if _, ok := covered[c]; !ok {
			uncovered[c] = struct{}{}
		}
	}

	// BFS flood-fill uncovered cells touching the exterior of bboxCells.
	outside := make(map[h3.Cell]struct{})
	var queue []h3.Cell
	for c := range uncovered {
		neighbors, err := h3.GridDisk(c, 1)
		if err != nil {
			continue
		}
		touchesEdge := false
		for _, n := range neighbors {
			if _, in := bboxCells[n]; !in {
				touchesEdge = true
				break
			}
		}
		if touchesEdge {
			outside[c] = struct{}{}
			queue = append(queue, c)
		}
	}
	for len(queue) > 0 {
		cur := queue[0]
		queue = queue[1:]
		neighbors, err := h3.GridDisk(cur, 1)
		if err != nil {
			continue
		}
		for _, n := range neighbors {
			if _, isUncov := uncovered[n]; !isUncov {
				continue
			}
			if _, seen := outside[n]; !seen {
				outside[n] = struct{}{}
				queue = append(queue, n)
			}
		}
	}

	var result []h3.Cell
	for c := range uncovered {
		if _, isOut := outside[c]; !isOut {
			result = append(result, c)
			continue
		}
		ll, err := h3.CellToLatLng(c)
		if err != nil {
			continue
		}
		for _, pt := range routePts {
			if approxDistKM(ll.Lng, ll.Lat, pt[0], pt[1]) <= fccRouteProxKM {
				result = append(result, c)
				break
			}
		}
	}
	slices.Sort(result)
	return result
}

func dissolveCellsToFeatures(cells []h3.Cell, severity, fetchedOn string, sourceEdited *string) ([]fccZoneFeature, error) {
	if len(cells) == 0 {
		return nil, nil
	}
	polys, err := h3.CellsToMultiPolygon(cells)
	if err != nil {
		return nil, err
	}
	feats := make([]fccZoneFeature, 0, len(polys))
	for _, poly := range polys {
		if len(poly.GeoLoop) < 3 {
			continue
		}
		rings := make([][][2]float64, 0, 1+len(poly.Holes))
		outer := loopToRing(poly.GeoLoop)
		rings = append(rings, outer)
		area := ringAreaSqMi(outer)
		for _, h := range poly.Holes {
			if len(h) < 3 {
				continue
			}
			hr := loopToRing(h)
			rings = append(rings, hr)
			area -= ringAreaSqMi(hr)
		}
		if area < 0 {
			area = 0
		}
		feats = append(feats, fccZoneFeature{
			Type: "Feature",
			Geometry: fccZoneGeometry{
				Type:        "Polygon",
				Coordinates: rings,
			},
			Properties: fccZoneProps{
				Severity:       severity,
				AreaSqMi:       round1Simple(area),
				Source:         fccZonesSource,
				SourceURL:      fccZonesSourceURL,
				FetchedOn:      fetchedOn,
				SourceEditedOn: sourceEdited,
			},
		})
	}
	return feats, nil
}

func loopToRing(loop h3.GeoLoop) [][2]float64 {
	ring := make([][2]float64, 0, len(loop)+1)
	for _, ll := range loop {
		ring = append(ring, [2]float64{round4(ll.Lng), round4(ll.Lat)})
	}
	if len(ring) > 0 && ring[0] != ring[len(ring)-1] {
		ring = append(ring, ring[0])
	}
	return ring
}

func ringAreaSqMi(ring [][2]float64) float64 {
	if len(ring) < 4 {
		return 0
	}
	avgLat := 0.0
	for _, pt := range ring {
		avgLat += pt[1]
	}
	avgLat /= float64(len(ring))
	kx := 111.32 * math.Cos(avgLat*math.Pi/180.0)
	ky := 110.574
	sum := 0.0
	for i := 0; i < len(ring)-1; i++ {
		x1, y1 := ring[i][0]*kx, ring[i][1]*ky
		x2, y2 := ring[i+1][0]*kx, ring[i+1][1]*ky
		sum += x1*y2 - x2*y1
	}
	return math.Abs(sum) * 0.5 / 2.58999
}

func round1Simple(v float64) float64 {
	return math.Round(v*10.0) / 10.0
}

func isWeakHex(a fccRes7Attrs) bool {
	if a.BestAvailableTech != nil {
		t := *a.BestAvailableTech
		if t == 2 || t == 4 || t == 6 {
			return true
		}
	}
	carriers := 0
	if a.ATT4G != nil {
		carriers++
	}
	if a.TMobile4G != nil {
		carriers++
	}
	if a.Verizon4G != nil {
		carriers++
	}
	return carriers <= 1
}

func approxDistKM(aLon, aLat, bLon, bLat float64) float64 {
	midLat := ((aLat + bLat) * 0.5) * math.Pi / 180.0
	dx := (aLon - bLon) * 111.32 * math.Cos(midLat)
	dy := (aLat - bLat) * 110.574
	return math.Hypot(dx, dy)
}

func subsampleRouteCoords(objects []model.CatalogObject) []model.Coordinate {
	var pts []model.Coordinate
	for i := range objects {
		if objects[i].Key.Kind != model.ObjectKindRoute || len(objects[i].Geometry) == 0 {
			continue
		}
		coords := objects[i].Geometry
		last := coords[0]
		pts = append(pts, last)
		for _, c := range coords[1:] {
			if approxDistKM(last[0], last[1], c[0], c[1]) >= 2.0 {
				pts = append(pts, c)
				last = c
			}
		}
		if end := coords[len(coords)-1]; end != last {
			pts = append(pts, end)
		}
	}
	return pts
}

func objectBbox(obj *model.CatalogObject) ([4]float64, bool) {
	if obj.Place != nil {
		c := obj.Place.Coordinates
		return [4]float64{c[0], c[1], c[0], c[1]}, true
	}
	if len(obj.Geometry) == 0 {
		return [4]float64{}, false
	}
	b := ComputeBounds(obj.Geometry)
	return [4]float64(b), true
}

func boxesIntersect(a, b [4]float64) bool {
	return a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

func clampFloat(v, lo, hi float64) float64 {
	if v < lo {
		return lo
	}
	if v > hi {
		return hi
	}
	return v
}

func fetchFCCLastEditDate(ctx context.Context, client *http.Client) *string {
	reqCtx, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()
	req, err := http.NewRequestWithContext(reqCtx, http.MethodGet, fccRes7MetaURL, nil)
	if err != nil {
		return nil
	}
	req.Header.Set("User-Agent", "RideAtlas/1.0 (https://ride.v79tx.com)")
	resp, err := client.Do(req)
	if err != nil {
		return nil
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil
	}
	var meta struct {
		EditingInfo struct {
			DataLastEditDate *int64 `json:"dataLastEditDate"`
			LastEditDate     *int64 `json:"lastEditDate"`
		} `json:"editingInfo"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&meta); err != nil {
		return nil
	}
	ms := meta.EditingInfo.DataLastEditDate
	if ms == nil {
		ms = meta.EditingInfo.LastEditDate
	}
	if ms == nil || *ms <= 0 {
		return nil
	}
	t := time.UnixMilli(*ms).UTC()
	if t.Year() < 1970 || t.Year() > 2100 {
		return nil
	}
	return new(t.Format(time.DateOnly))
}

func fetchFCCRes7Rows(ctx context.Context, client *http.Client, bb [4]float64) ([]fccRes7Attrs, error) {
	geom := fmt.Sprintf(`{"xmin":%g,"ymin":%g,"xmax":%g,"ymax":%g,"spatialReference":{"wkid":4326}}`, bb[0], bb[1], bb[2], bb[3])
	var all []fccRes7Attrs
	offset := 0
	for {
		form := url.Values{
			"geometry":          {geom},
			"geometryType":      {"esriGeometryEnvelope"},
			"inSR":              {"4326"},
			"spatialRel":        {"esriSpatialRelIntersects"},
			"outFields":         {"h3_res7_id,Best_Available_Tech,ATT_4GLTE_minsignal,TMobile_4GLTE_minsignal,Verizon_4GLTE_minsignal"},
			"returnGeometry":    {"false"},
			"resultOffset":      {fmt.Sprintf("%d", offset)},
			"resultRecordCount": {fmt.Sprintf("%d", fccPageSize)},
			"f":                 {"json"},
		}.Encode()

		var body []byte
		var lastErr error
		for attempt := range 4 {
			req, err := http.NewRequestWithContext(ctx, http.MethodPost, fccRes7QueryURL, bytes.NewBufferString(form))
			if err != nil {
				return nil, err
			}
			req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
			req.Header.Set("User-Agent", "RideAtlas/1.0 (https://ride.v79tx.com)")
			resp, err := client.Do(req)
			if err == nil {
				data, readErr := io.ReadAll(io.LimitReader(resp.Body, 16<<20))
				_ = resp.Body.Close()
				if readErr == nil && resp.StatusCode >= 200 && resp.StatusCode < 300 {
					body = data
					lastErr = nil
					break
				}
				if readErr != nil {
					lastErr = readErr
				} else {
					lastErr = fmt.Errorf("fcc res7 HTTP %d", resp.StatusCode)
				}
			} else {
				lastErr = err
			}
			if attempt < 3 {
				t := time.NewTimer(700 * time.Millisecond << attempt)
				select {
				case <-ctx.Done():
					t.Stop()
					return nil, ctx.Err()
				case <-t.C:
				}
			}
		}
		if lastErr != nil {
			return nil, lastErr
		}
		var page struct {
			Features []struct {
				Attributes fccRes7Attrs `json:"attributes"`
			} `json:"features"`
			ExceededTransferLimit bool `json:"exceededTransferLimit"`
		}
		if err := json.Unmarshal(body, &page); err != nil {
			return nil, fmt.Errorf("decode fcc res7 json: %w", err)
		}
		for _, f := range page.Features {
			all = append(all, f.Attributes)
		}
		if !page.ExceededTransferLimit || len(page.Features) < fccPageSize {
			break
		}
		offset += len(page.Features)
	}
	return all, nil
}
