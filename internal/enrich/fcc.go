package enrich

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	fccRes8QueryURL = "https://services8.arcgis.com/peDZJliSvYims39Q/arcgis/rest/services/FCC_Mobile_Broadband_Data_Collection_(Latest)/FeatureServer/2/query"
	fccSource       = "FCC Broadband Data Collection (Mobile 4G/5G)"
	fccSourceURL    = "https://broadbandmap.fcc.gov/location-summary/mobile"
	fccSampleStepM  = 600.0
	fccMaxSamples   = 500
	fccChunkVerts   = 55
	minDeadZoneMi   = 0.5
)

type hexStatus int

const (
	hexNoService hexStatus = iota
	hexWeak
	hexCovered
)

type fccFeatureCollection struct {
	Features              []fccFeature `json:"features"`
	ExceededTransferLimit bool         `json:"exceededTransferLimit"`
}

type fccFeature struct {
	Properties fccHexProps `json:"properties"`
	Geometry   fccGeometry `json:"geometry"`
}

type fccHexProps struct {
	BestAvailableTech *int     `json:"Best_Available_Tech"`
	ATT4G             *float64 `json:"ATT_4GLTE_minsignal"`
	TMobile4G         *float64 `json:"TMobile_4GLTE_minsignal"`
	Verizon4G         *float64 `json:"Verizon_4GLTE_minsignal"`
}

type fccGeometry struct {
	Type        string          `json:"type"`
	Coordinates json.RawMessage `json:"coordinates"`
}

type indexedHex struct {
	status hexStatus
	minLon float64
	minLat float64
	maxLon float64
	maxLat float64
	rings  [][]catalog.Coordinate
}

// RouteFromFCC queries FCC H3 Res-8 polygons along route geometry and builds RouteCoverage.
func RouteFromFCC(ctx context.Context, client *http.Client, endpoint string, coords []catalog.Coordinate, totalMi float64, updatedOn string) (*catalog.RouteCoverage, error) {
	if endpoint == "" {
		endpoint = fccRes8QueryURL
	}
	if client == nil {
		client = &http.Client{Timeout: 45 * time.Second}
	}
	sampled := SampleAlongTrack(coords, fccMaxSamples, fccSampleStepM)
	if len(sampled) < 2 || totalMi <= 0 {
		return nil, nil
	}

	var hexes []indexedHex
	for start := 0; start < len(sampled); {
		end := min(start+fccChunkVerts, len(sampled))
		chunk := make([][2]float64, 0, end-start)
		for _, s := range sampled[start:end] {
			chunk = append(chunk, [2]float64{s.Coord[0], s.Coord[1]})
		}
		feats, err := queryFCCChunk(ctx, client, endpoint, chunk)
		if err != nil {
			return nil, fmt.Errorf("fcc chunk %d-%d: %w", start, end, err)
		}
		for _, f := range feats {
			if ih, ok := indexFCCHex(f); ok {
				hexes = append(hexes, ih)
			}
		}
		if end == len(sampled) {
			break
		}
		start = end - 1
	}

	statuses := classifySamplesAgainstHexes(sampled, hexes)
	return buildRouteCoverage(sampled, statuses, totalMi, updatedOn), nil
}

// classifySamplesAgainstHexes labels each sample Covered > Weak > NoService.
func classifySamplesAgainstHexes(sampled []TrackSample, hexes []indexedHex) []hexStatus {
	statuses := make([]hexStatus, len(sampled))
	for i, s := range sampled {
		lon, lat := s.Coord[0], s.Coord[1]
		best := hexNoService
		found := false
		for _, h := range hexes {
			if lon < h.minLon || lon > h.maxLon || lat < h.minLat || lat > h.maxLat {
				continue
			}
			if pointInRings(lon, lat, h.rings) {
				if !found || h.status > best {
					best = h.status
					found = true
				}
			}
		}
		statuses[i] = best
	}
	return statuses
}

// buildRouteCoverage aggregates contiguous non-covered runs into RouteCoverage.
func buildRouteCoverage(sampled []TrackSample, statuses []hexStatus, totalMi float64, updatedOn string) *catalog.RouteCoverage {
	var noServiceMi, weakMi, longestDead float64
	var deadZones []catalog.DeadZoneSegment

	i := 0
	for i < len(statuses) {
		if statuses[i] == hexCovered {
			i++
			continue
		}
		st := statuses[i]
		j := i + 1
		for j < len(statuses) && statuses[j] == st {
			j++
		}
		startMi := sampled[i].DistanceMi
		if i > 0 {
			startMi = 0.5 * (sampled[i-1].DistanceMi + sampled[i].DistanceMi)
		}
		endIdx := j - 1
		endMi := sampled[endIdx].DistanceMi
		if endIdx+1 < len(sampled) {
			endMi = 0.5 * (sampled[endIdx].DistanceMi + sampled[endIdx+1].DistanceMi)
		}
		lenMi := math.Max(0, endMi-startMi)
		if st == hexNoService {
			noServiceMi += lenMi
		} else {
			weakMi += lenMi
		}
		if lenMi >= minDeadZoneMi {
			sev := "weak"
			if st == hexNoService {
				sev = "no_service"
				if lenMi > longestDead {
					longestDead = lenMi
				}
			}
			rawCoords := make([]catalog.Coordinate, 0, j-i)
			for k := i; k < j; k++ {
				rawCoords = append(rawCoords, sampled[k].Coord)
			}
			deadZones = append(deadZones, catalog.DeadZoneSegment{
				StartMi:     round1(startMi),
				EndMi:       round1(endMi),
				LengthMi:    round1(lenMi),
				Severity:    sev,
				Coordinates: decimateDeadZoneCoords(rawCoords),
			})
		}
		i = j
	}

	noServiceMi = round1(noServiceMi)
	noServicePct := 0.0
	if totalMi > 0 {
		noServicePct = round1(math.Min((noServiceMi/totalMi)*100.0, 100.0))
	}
	return &catalog.RouteCoverage{
		NoServiceMi:       noServiceMi,
		NoServicePct:      noServicePct,
		LongestDeadZoneMi: round1(longestDead),
		WeakSignalMi:      round1(weakMi),
		DeadZones:         deadZones,
		Source:            fccSource,
		SourceURL:         fccSourceURL,
		UpdatedOn:         updatedOn,
	}
}

func decimateDeadZoneCoords(coords []catalog.Coordinate) []catalog.Coordinate {
	if len(coords) <= 40 {
		return coords
	}
	stride := max(len(coords)/35, 2)
	out := make([]catalog.Coordinate, 0, len(coords)/stride+2)
	for i := 0; i < len(coords); i += stride {
		out = append(out, coords[i])
	}
	last := coords[len(coords)-1]
	if out[len(out)-1] != last {
		out = append(out, last)
	}
	return out
}

func classifyHex(p fccHexProps) hexStatus {
	tech := 7
	if p.BestAvailableTech != nil {
		tech = *p.BestAvailableTech
	}
	if tech >= 7 {
		return hexNoService
	}
	carriers := 0
	if p.ATT4G != nil {
		carriers++
	}
	if p.TMobile4G != nil {
		carriers++
	}
	if p.Verizon4G != nil {
		carriers++
	}
	if tech == 2 || tech == 4 || tech == 6 || carriers <= 1 {
		return hexWeak
	}
	return hexCovered
}

func indexFCCHex(f fccFeature) (indexedHex, bool) {
	rings := extractOuterRings(f.Geometry)
	if len(rings) == 0 {
		return indexedHex{}, false
	}
	minLon, minLat := math.Inf(1), math.Inf(1)
	maxLon, maxLat := math.Inf(-1), math.Inf(-1)
	for _, ring := range rings {
		for _, pt := range ring {
			minLon = math.Min(minLon, pt[0])
			minLat = math.Min(minLat, pt[1])
			maxLon = math.Max(maxLon, pt[0])
			maxLat = math.Max(maxLat, pt[1])
		}
	}
	return indexedHex{
		status: classifyHex(f.Properties),
		minLon: minLon,
		minLat: minLat,
		maxLon: maxLon,
		maxLat: maxLat,
		rings:  rings,
	}, true
}

func extractOuterRings(g fccGeometry) [][]catalog.Coordinate {
	switch g.Type {
	case "Polygon":
		var poly [][]catalog.Coordinate
		if err := json.Unmarshal(g.Coordinates, &poly); err == nil && len(poly) > 0 {
			return [][]catalog.Coordinate{poly[0]}
		}
	case "MultiPolygon":
		var mp [][][]catalog.Coordinate
		if err := json.Unmarshal(g.Coordinates, &mp); err == nil {
			out := make([][]catalog.Coordinate, 0, len(mp))
			for _, poly := range mp {
				if len(poly) > 0 {
					out = append(out, poly[0])
				}
			}
			return out
		}
	}
	return nil
}

func pointInRings(lon, lat float64, rings [][]catalog.Coordinate) bool {
	for _, ring := range rings {
		if pointInRing(lon, lat, ring) {
			return true
		}
	}
	return false
}

func pointInRing(x, y float64, ring []catalog.Coordinate) bool {
	inside := false
	n := len(ring)
	for i, j := 0, n-1; i < n; j, i = i, i+1 {
		xi, yi := ring[i][0], ring[i][1]
		xj, yj := ring[j][0], ring[j][1]
		if (yi > y) != (yj > y) && x < (xj-xi)*(y-yi)/(yj-yi)+xi {
			inside = !inside
		}
	}
	return inside
}

func queryFCCChunk(ctx context.Context, client *http.Client, endpoint string, chunk [][2]float64) ([]fccFeature, error) {
	geomBytes, err := json.Marshal(map[string]any{"paths": [][][2]float64{chunk}})
	if err != nil {
		return nil, err
	}
	var all []fccFeature
	offset := 0
	const pageSize = 2000
	for {
		form := url.Values{
			"geometry":          {string(geomBytes)},
			"geometryType":      {"esriGeometryPolyline"},
			"inSR":              {"4326"},
			"spatialRel":        {"esriSpatialRelIntersects"},
			"outFields":         {"Best_Available_Tech,ATT_4GLTE_minsignal,TMobile_4GLTE_minsignal,Verizon_4GLTE_minsignal"},
			"returnGeometry":    {"true"},
			"outSR":             {"4326"},
			"resultOffset":      {fmt.Sprintf("%d", offset)},
			"resultRecordCount": {fmt.Sprintf("%d", pageSize)},
			"f":                 {"geojson"},
		}.Encode()

		var body []byte
		var lastErr error
		for attempt := range 4 {
			req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewBufferString(form))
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
					lastErr = fmt.Errorf("fcc HTTP %d", resp.StatusCode)
				}
			} else {
				lastErr = err
			}
			if attempt < 3 {
				if err := sleepCtx(ctx, 600*time.Millisecond<<attempt); err != nil {
					return nil, err
				}
			}
		}
		if lastErr != nil {
			return nil, lastErr
		}
		var fc fccFeatureCollection
		if err := json.Unmarshal(body, &fc); err != nil {
			return nil, fmt.Errorf("decode fcc geojson: %w", err)
		}
		all = append(all, fc.Features...)
		if !fc.ExceededTransferLimit || len(fc.Features) < pageSize {
			break
		}
		offset += len(fc.Features)
	}
	return all, nil
}
