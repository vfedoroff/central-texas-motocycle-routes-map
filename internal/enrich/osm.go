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
	"regexp"
	"slices"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	osmSource            = "OpenStreetMap (ODbL)"
	fuelCorridorM        = 1200.0
	placeMatchM          = 120.0
	fuelDedupM           = 90.0
	fuelClusterSpacingMi = 2.5
	surfaceMatchM        = 35.0
	minUnpavedSegMi      = 0.05
	waterMatchM          = 45.0
	waterDedupM          = 120.0
)

var overpassEndpoints = []string{
	"https://overpass.kumi.systems/api/interpreter",
	"https://overpass.private.coffee/api/interpreter",
	"https://overpass-api.de/api/interpreter",
}

// Universal big-box chains merged with stateCfg.FuelHints.BigBoxChains.
var universalBigBoxChains = []string{
	"costco", "sam's club", "sams club", "walmart",
	"murphy usa", "murphy express", "kroger", "albertsons",
	"target", "bj's", "winco",
}

var fuelNameKeepRE = regexp.MustCompile(`(?i)\b(gas|fuel|store|mart|travel|truck|stop)\b`)

type overpassResponse struct {
	Elements []overpassElement `json:"elements"`
}

type overpassElement struct {
	Type     string             `json:"type"`
	ID       int64              `json:"id"`
	Lat      *float64           `json:"lat"`
	Lon      *float64           `json:"lon"`
	Tags     map[string]string  `json:"tags"`
	Geometry []overpassGeomNode `json:"geometry"`
}

type overpassGeomNode struct {
	Lat float64 `json:"lat"`
	Lon float64 `json:"lon"`
}

// OSMResult holds fuel, surface, and low-water crossing enrichment outputs for a route.
type OSMResult struct {
	Fuel           catalog.RouteFuel
	Surface        catalog.RouteSurface
	WaterCrossings catalog.RouteWaterCrossings
}

// RouteFromOSM queries Overpass for fuel, surface, and low-water crossings along route.
func RouteFromOSM(
	ctx context.Context,
	client *http.Client,
	endpoints []string,
	route *catalog.Object,
	places []*catalog.Object,
	overrides catalog.RouteOverrideEntry,
	favorites []catalog.CuratedFuelStop,
	stateCfg *catalog.StateConfig,
	updatedOn string,
) (*OSMResult, error) {
	if route == nil || len(route.Geometry) < 2 || route.Route == nil {
		return nil, fmt.Errorf("route has insufficient geometry for OSM enrichment")
	}
	if len(endpoints) == 0 {
		endpoints = overpassEndpoints
	}
	if client == nil {
		client = &http.Client{Timeout: 60 * time.Second}
	}

	query := buildOverpassQuery(route.Geometry)
	body, err := postOverpass(ctx, client, endpoints, query)
	if err != nil {
		return nil, err
	}
	var resp overpassResponse
	if err := json.Unmarshal(body, &resp); err != nil {
		return nil, fmt.Errorf("decode overpass response: %w", err)
	}
	return processOSMElements(resp.Elements, route, places, overrides, favorites, stateCfg, updatedOn), nil
}

// processOSMElements turns Overpass elements into fuel, surface, and water-crossing telemetry.
func processOSMElements(
	elements []overpassElement,
	route *catalog.Object,
	places []*catalog.Object,
	overrides catalog.RouteOverrideEntry,
	favorites []catalog.CuratedFuelStop,
	stateCfg *catalog.StateConfig,
	updatedOn string,
) *OSMResult {
	coords := route.Geometry
	cumM := cumulativeMeters(coords)
	totalMi := cumM[len(cumM)-1] / metersPerMile
	if route.Route != nil && route.Route.DistanceMi > 0 {
		totalMi = route.Route.DistanceMi
	}

	bigBox := mergeBigBoxChains(stateCfg)
	preferred := preferredBrands(stateCfg)

	excludeFuel := make(map[string]struct{}, len(overrides.ExcludeFuelOSMIds))
	for _, id := range overrides.ExcludeFuelOSMIds {
		excludeFuel[id] = struct{}{}
	}
	excludeWater := make(map[string]struct{}, len(overrides.ExcludeWaterOSMIds))
	for _, id := range overrides.ExcludeWaterOSMIds {
		excludeWater[id] = struct{}{}
	}

	type rawFuel struct {
		stop     catalog.FuelStop
		richness int
	}
	var rawFuels []rawFuel
	var unpavedEdges [][2]float64
	var unpavedSegs []catalog.UnpavedSegment
	var waterCrossings []catalog.WaterCrossing

	for _, el := range elements {
		osmKey := fmt.Sprintf("%s/%d", el.Type, el.ID)
		tags := el.Tags
		if tags == nil {
			continue
		}

		// Fuel stations.
		if tags["amenity"] == "fuel" {
			if _, excluded := excludeFuel[osmKey]; excluded {
				continue
			}
			pt, ok := elementPoint(el)
			if !ok {
				continue
			}
			projMile, offM := projectToPolyline(pt, coords, cumM)
			if offM > fuelCorridorM {
				continue
			}
			brand := firstNonEmpty(tags["brand"], tags["operator"])
			name := firstNonEmpty(tags["name"], brand, "Fuel Station")
			if isBigBoxFuel(name, brand, bigBox) {
				continue
			}
			addr := formatOSMAddress(tags)
			desc := formatFuelDescription(tags)
			var brandPtr, addrPtr, descPtr, notePtr, placeURLPtr *string
			if brand != "" {
				brandPtr = new(brand)
			}
			if addr != "" {
				addrPtr = new(addr)
			}
			if desc != "" {
				descPtr = new(desc)
			}
			if n, ok := overrides.FuelNotes[osmKey]; ok && strings.TrimSpace(n) != "" {
				notePtr = new(strings.TrimSpace(n))
			}

			for _, pl := range places {
				if pl.Place == nil {
					continue
				}
				if HaversineM(pt, pl.Place.Coordinates) <= placeMatchM {
					placeURLPtr = new(fmt.Sprintf("/places/%s/", pl.Key.ID))
					if addrPtr == nil && pl.Place.Address != nil && strings.TrimSpace(*pl.Place.Address) != "" {
						addrPtr = new(strings.TrimSpace(*pl.Place.Address))
					}
					if notePtr == nil && pl.AuthorNote != nil && strings.TrimSpace(pl.AuthorNote.Text) != "" {
						notePtr = new(strings.TrimSpace(pl.AuthorNote.Text))
					}
					break
				}
			}

			richness := len(tags)
			if name != "Fuel Station" {
				richness += 3
			}
			osmIDCopy := osmKey
			rawFuels = append(rawFuels, rawFuel{
				stop: catalog.FuelStop{
					OSMID:       &osmIDCopy,
					Name:        name,
					Brand:       brandPtr,
					Address:     addrPtr,
					Coordinates: pt,
					Mile:        round1(projMile),
					OffRouteMi:  round2(offM / metersPerMile),
					Description: descPtr,
					Note:        notePtr,
					PlaceURL:    placeURLPtr,
					MapsURL:     GoogleMapsPinURL(name, addrPtr, pt),
					Source:      "osm",
				},
				richness: richness,
			})
		}

		// Water crossings / low-water fords.
		ford := tags["ford"]
		isFord := ford == "yes" || ford == "stepping_stones" || ford == "boat"
		if isFord || tags["hazard"] == "flooding" {
			if _, excluded := excludeWater[osmKey]; !excluded {
				pt, ok := elementPoint(el)
				if ok {
					projMile, offM := projectToPolyline(pt, coords, cumM)
					if offM <= waterMatchM {
						nameVal := firstNonEmpty(tags["name"], tags["waterway"])
						var namePtr *string
						if nameVal != "" {
							namePtr = new(nameVal)
						}
						osmIDCopy := osmKey
						waterCrossings = append(waterCrossings, catalog.WaterCrossing{
							OSMID:       &osmIDCopy,
							Coordinates: pt,
							Mile:        round1(projMile),
							Name:        namePtr,
							Source:      "osm",
						})
					}
				}
			}
		}

		// Unpaved highway segments.
		if el.Type == "way" && tags["highway"] != "" && isUnpavedSurface(tags["surface"]) && len(el.Geometry) >= 2 {
			surf := tags["surface"]
			roadName := strings.TrimSpace(tags["name"])
			var roadPtr *string
			if roadName != "" {
				roadPtr = new(roadName)
			}
			prevPt := catalog.Coordinate{el.Geometry[0].Lon, el.Geometry[0].Lat}
			prevMile, prevOff := projectToPolyline(prevPt, coords, cumM)
			for k := 1; k < len(el.Geometry); k++ {
				curPt := catalog.Coordinate{el.Geometry[k].Lon, el.Geometry[k].Lat}
				curMile, curOff := projectToPolyline(curPt, coords, cumM)
				edgeMi := HaversineM(prevPt, curPt) / metersPerMile
				if prevOff <= surfaceMatchM && curOff <= surfaceMatchM && edgeMi >= 0.005 && math.Abs(curMile-prevMile) <= edgeMi*1.6+0.05 {
					startMi := math.Min(prevMile, curMile)
					endMi := math.Max(prevMile, curMile)
					unpavedEdges = append(unpavedEdges, [2]float64{startMi, endMi})
					unpavedSegs = append(unpavedSegs, catalog.UnpavedSegment{
						StartMi:  startMi,
						EndMi:    endMi,
						LengthMi: endMi - startMi,
						Surface:  surf,
						RoadName: roadPtr,
					})
				}
				prevPt, prevMile, prevOff = curPt, curMile, curOff
			}
		}
	}

	// Deduplicate OSM fuel stops by richness within 90 m.
	slices.SortFunc(rawFuels, func(a, b rawFuel) int {
		if a.richness != b.richness {
			return b.richness - a.richness
		}
		return strings.Compare(a.stop.Name, b.stop.Name)
	})
	var stops []catalog.FuelStop
	for _, rf := range rawFuels {
		dup := false
		for _, kept := range stops {
			if HaversineM(rf.stop.Coordinates, kept.Coordinates) <= fuelDedupM {
				dup = true
				break
			}
		}
		if !dup {
			stops = append(stops, rf.stop)
		}
	}

	// Auto-include catalog places tagged "fuel" within corridor.
	for _, pl := range places {
		if pl.Place == nil || !hasTagCaseInsensitive(pl.Tags, "fuel") {
			continue
		}
		projMile, offM := projectToPolyline(pl.Place.Coordinates, coords, cumM)
		if offM > fuelCorridorM {
			continue
		}
		exists := false
		for _, s := range stops {
			if HaversineM(pl.Place.Coordinates, s.Coordinates) <= placeMatchM {
				exists = true
				break
			}
		}
		if exists {
			continue
		}
		var notePtr *string
		if pl.AuthorNote != nil && strings.TrimSpace(pl.AuthorNote.Text) != "" {
			notePtr = new(strings.TrimSpace(pl.AuthorNote.Text))
		}
		stops = append(stops, catalog.FuelStop{
			Name:        pl.Title,
			Address:     pl.Place.Address,
			Coordinates: pl.Place.Coordinates,
			Mile:        round1(projMile),
			OffRouteMi:  round2(offM / metersPerMile),
			Note:        notePtr,
			PlaceURL:    new(fmt.Sprintf("/places/%s/", pl.Key.ID)),
			MapsURL:     GoogleMapsPinURL(pl.Title, pl.Place.Address, pl.Place.Coordinates),
			Source:      "curated",
		})
	}

	// Global favorite fuel stops replace nearby stops within 120 m.
	for _, fav := range favorites {
		projMile, offM := projectToPolyline(fav.Coordinates, coords, cumM)
		if offM > fuelCorridorM {
			continue
		}
		mapsURL := GoogleMapsPinURL(fav.Name, fav.Address, fav.Coordinates)
		if fav.MapsURL != nil && strings.TrimSpace(*fav.MapsURL) != "" {
			mapsURL = strings.TrimSpace(*fav.MapsURL)
		}
		curated := catalog.FuelStop{
			Name:        fav.Name,
			Brand:       fav.Brand,
			Address:     fav.Address,
			Coordinates: fav.Coordinates,
			Mile:        round1(projMile),
			OffRouteMi:  round2(offM / metersPerMile),
			Description: fav.Description,
			Note:        fav.Note,
			MapsURL:     mapsURL,
			Source:      "curated",
		}
		replaced := false
		for i, s := range stops {
			if HaversineM(fav.Coordinates, s.Coordinates) <= placeMatchM {
				stops[i] = curated
				replaced = true
				break
			}
		}
		if !replaced {
			stops = append(stops, curated)
		}
	}

	// Route-specific curated fuel stops.
	for _, add := range overrides.AddFuelStops {
		projMile, offM := projectToPolyline(add.Coordinates, coords, cumM)
		mapsURL := GoogleMapsPinURL(add.Name, add.Address, add.Coordinates)
		if add.MapsURL != nil && strings.TrimSpace(*add.MapsURL) != "" {
			mapsURL = strings.TrimSpace(*add.MapsURL)
		}
		stops = append(stops, catalog.FuelStop{
			Name:        add.Name,
			Brand:       add.Brand,
			Address:     add.Address,
			Coordinates: add.Coordinates,
			Mile:        round1(projMile),
			OffRouteMi:  round2(offM / metersPerMile),
			Description: add.Description,
			Note:        add.Note,
			MapsURL:     mapsURL,
			Source:      "curated",
		})
	}

	slices.SortFunc(stops, func(a, b catalog.FuelStop) int {
		if a.Mile != b.Mile {
			if a.Mile < b.Mile {
				return -1
			}
			return 1
		}
		return strings.Compare(a.Name, b.Name)
	})

	routeType := catalog.RouteTypeCorridor
	if route.Route != nil {
		routeType = route.Route.RouteType
	}
	maxGap, gapStart, gapEnd := ComputeFuelGaps(stops, totalMi, routeType)
	thinned := ThinFuelStops(stops, preferred)

	// Deduplicate water crossings within 120 m, then append curated crossings.
	var dedupWater []catalog.WaterCrossing
	for _, wc := range waterCrossings {
		dup := false
		for _, kept := range dedupWater {
			if HaversineM(wc.Coordinates, kept.Coordinates) <= waterDedupM {
				dup = true
				break
			}
		}
		if !dup {
			dedupWater = append(dedupWater, wc)
		}
	}
	for _, cw := range overrides.AddWaterCrossings {
		projMile, _ := projectToPolyline(cw.Coordinates, coords, cumM)
		dedupWater = append(dedupWater, catalog.WaterCrossing{
			Coordinates: cw.Coordinates,
			Mile:        round1(projMile),
			Name:        cw.Name,
			Note:        cw.Note,
			Source:      "curated",
		})
	}
	slices.SortFunc(dedupWater, func(a, b catalog.WaterCrossing) int {
		if a.Mile < b.Mile {
			return -1
		}
		if a.Mile > b.Mile {
			return 1
		}
		return 0
	})

	_ = unpavedEdges
	mergedUnpaved := mergeUnpavedSegments(unpavedSegs)
	unpavedMi := 0.0
	for _, seg := range mergedUnpaved {
		unpavedMi += seg.LengthMi
	}
	unpavedMi = round1(unpavedMi)
	unpavedPct := 0.0
	if totalMi > 0 {
		unpavedPct = round1(math.Min((unpavedMi/totalMi)*100.0, 100.0))
	}

	return &OSMResult{
		Fuel: catalog.RouteFuel{
			StopCount:     uint32(len(thinned)),
			MaxGapMi:      round1(maxGap),
			MaxGapStartMi: round1(gapStart),
			MaxGapEndMi:   round1(gapEnd),
			Stops:         thinned,
			Source:        osmSource,
			UpdatedOn:     updatedOn,
		},
		Surface: catalog.RouteSurface{
			UnpavedMi:       unpavedMi,
			UnpavedPct:      unpavedPct,
			UnpavedSegments: mergedUnpaved,
			Source:          osmSource,
			UpdatedOn:       updatedOn,
		},
		WaterCrossings: catalog.RouteWaterCrossings{
			Count:     uint32(len(dedupWater)),
			Crossings: dedupWater,
			Source:    osmSource,
			UpdatedOn: updatedOn,
		},
	}
}

// ComputeFuelGaps computes the maximum fuel gap before suburban thinning.
func ComputeFuelGaps(stops []catalog.FuelStop, totalMi float64, routeType catalog.RouteType) (maxGap, startMi, endMi float64) {
	if len(stops) == 0 {
		return totalMi, 0, totalMi
	}
	for i := 1; i < len(stops); i++ {
		gap := stops[i].Mile - stops[i-1].Mile
		if gap > maxGap {
			maxGap, startMi, endMi = gap, stops[i-1].Mile, stops[i].Mile
		}
	}
	if routeType == catalog.RouteTypeLoop {
		wrap := (totalMi - stops[len(stops)-1].Mile) + stops[0].Mile
		if wrap > maxGap {
			maxGap, startMi, endMi = wrap, stops[len(stops)-1].Mile, stops[0].Mile
		}
	} else {
		if head := stops[0].Mile; head > maxGap {
			maxGap, startMi, endMi = head, 0, stops[0].Mile
		}
		if tail := totalMi - stops[len(stops)-1].Mile; tail > maxGap {
			maxGap, startMi, endMi = tail, stops[len(stops)-1].Mile, totalMi
		}
	}
	return maxGap, startMi, endMi
}

// ThinFuelStops collapses suburban clusters within 2.5 mi keeping the highest-quality stop.
func ThinFuelStops(stops []catalog.FuelStop, preferred []string) []catalog.FuelStop {
	if len(stops) <= 1 {
		return stops
	}
	out := make([]catalog.FuelStop, 0, len(stops))
	clusterStart := 0
	for i := 1; i <= len(stops); i++ {
		if i < len(stops) && stops[i].Mile-stops[clusterStart].Mile <= fuelClusterSpacingMi {
			continue
		}
		best := stops[clusterStart]
		bestScore := fuelStopQuality(best, preferred)
		for j := clusterStart + 1; j < i; j++ {
			if sc := fuelStopQuality(stops[j], preferred); sc > bestScore {
				best = stops[j]
				bestScore = sc
			}
		}
		out = append(out, best)
		clusterStart = i
	}
	return out
}

func fuelStopQuality(s catalog.FuelStop, preferred []string) int {
	score := 0
	if s.Source == "curated" || s.PlaceURL != nil {
		score += 100
	}
	if s.Note != nil {
		score += 30
	}
	if s.Description != nil {
		if strings.Contains(*s.Description, "24/7") {
			score += 15
		}
		score += 8
	}
	hay := strings.ToLower(s.Name)
	if s.Brand != nil {
		hay += " " + strings.ToLower(*s.Brand)
	}
	for _, p := range preferred {
		if p != "" && strings.Contains(hay, strings.ToLower(p)) {
			score += 25
			break
		}
	}
	switch {
	case strings.Contains(hay, "buc-ee"):
		score += 25
	case containsAny(hay, "shell", "chevron", "exxon", "texaco", "quiktrip", "phillips 66", "conoco") || strings.Contains(hay, " qt"):
		score += 18
	case containsAny(hay, "valero", "stripes", "cefco", "love's", "loves", "pilot"):
		score += 11
	}
	score -= int(math.Round(s.OffRouteMi * 25.0))
	return score
}

// GoogleMapsPinURL builds a Google Maps search URL anchored to exact station coordinates.
func GoogleMapsPinURL(name string, addr *string, pt catalog.Coordinate) string {
	trimmed := strings.TrimSpace(name)
	var query string
	switch {
	case trimmed != "" && trimmed != "Fuel Station":
		if addr != nil && strings.TrimSpace(*addr) != "" {
			query = trimmed + ", " + strings.TrimSpace(*addr)
		} else if fuelNameKeepRE.MatchString(trimmed) {
			query = trimmed
		} else {
			query = trimmed + " gas station"
		}
	default:
		query = "gas station"
	}
	return fmt.Sprintf("https://www.google.com/maps/search/%s/@%.6f,%.6f,18z", url.PathEscape(query), pt[1], pt[0])
}

func mergeBigBoxChains(stateCfg *catalog.StateConfig) []string {
	out := make([]string, 0, len(universalBigBoxChains)+8)
	out = append(out, universalBigBoxChains...)
	if stateCfg != nil {
		for _, c := range stateCfg.FuelHints.BigBoxChains {
			low := strings.ToLower(c)
			if low != "" && !slices.Contains(out, low) {
				out = append(out, low)
			}
		}
	}
	return out
}

func preferredBrands(stateCfg *catalog.StateConfig) []string {
	if stateCfg == nil {
		return nil
	}
	out := make([]string, 0, len(stateCfg.FuelHints.PreferredBrands))
	for _, b := range stateCfg.FuelHints.PreferredBrands {
		if low := strings.ToLower(strings.TrimSpace(b)); low != "" {
			out = append(out, low)
		}
	}
	return out
}

func isBigBoxFuel(name string, brand string, patterns []string) bool {
	lowName := strings.ToLower(strings.TrimSpace(name))
	if lowName == "heb" {
		return true
	}
	hay := lowName + " " + strings.ToLower(strings.TrimSpace(brand))
	for _, p := range patterns {
		if strings.Contains(hay, p) {
			return true
		}
	}
	return false
}

func isUnpavedSurface(surface string) bool {
	switch strings.ToLower(strings.TrimSpace(surface)) {
	case "unpaved", "gravel", "fine_gravel", "compacted", "dirt", "earth", "ground", "sand", "pebblestone":
		return true
	default:
		return false
	}
}

func elementPoint(el overpassElement) (catalog.Coordinate, bool) {
	if el.Lon != nil && el.Lat != nil {
		return catalog.Coordinate{*el.Lon, *el.Lat}, true
	}
	if len(el.Geometry) > 0 {
		var lon, lat float64
		for _, g := range el.Geometry {
			lon += g.Lon
			lat += g.Lat
		}
		n := float64(len(el.Geometry))
		return catalog.Coordinate{lon / n, lat / n}, true
	}
	return catalog.Coordinate{}, false
}

func formatOSMAddress(tags map[string]string) string {
	street := strings.TrimSpace(tags["addr:housenumber"] + " " + tags["addr:street"])
	city := strings.TrimSpace(tags["addr:city"])
	state := strings.TrimSpace(tags["addr:state"])
	parts := make([]string, 0, 3)
	if street != "" {
		parts = append(parts, street)
	}
	if city != "" {
		parts = append(parts, city)
	}
	if state != "" {
		parts = append(parts, state)
	}
	return strings.Join(parts, ", ")
}

func formatFuelDescription(tags map[string]string) string {
	var parts []string
	if oh := strings.TrimSpace(tags["opening_hours"]); oh != "" && (oh == "24/7" || len(oh) <= 28) {
		parts = append(parts, oh)
	}
	if tags["fuel:octane_93"] == "yes" {
		parts = append(parts, "93 octane")
	} else if tags["fuel:octane_91"] == "yes" {
		parts = append(parts, "91 octane")
	}
	if tags["fuel:ethanol_free"] == "yes" {
		parts = append(parts, "ethanol-free")
	}
	if tags["shop"] == "convenience" {
		parts = append(parts, "store")
	}
	if tags["toilets"] == "yes" {
		parts = append(parts, "restrooms")
	}
	if tags["compressed_air"] == "yes" {
		parts = append(parts, "air")
	}
	if tags["atm"] == "yes" {
		parts = append(parts, "ATM")
	}
	return strings.Join(parts, " · ")
}

func buildOverpassQuery(coords []catalog.Coordinate) string {
	minLon, minLat := coords[0][0], coords[0][1]
	maxLon, maxLat := coords[0][0], coords[0][1]
	for _, c := range coords[1:] {
		minLon = math.Min(minLon, c[0])
		minLat = math.Min(minLat, c[1])
		maxLon = math.Max(maxLon, c[0])
		maxLat = math.Max(maxLat, c[1])
	}
	const pad = 0.018
	bbox := fmt.Sprintf("%.5f,%.5f,%.5f,%.5f", minLat-pad, minLon-pad, maxLat+pad, maxLon+pad)
	return fmt.Sprintf(`[out:json][timeout:45];(node["amenity"="fuel"](%s);way["amenity"="fuel"](%s);node["ford"~"^(yes|stepping_stones|boat)$"](%s);way["ford"~"^(yes|stepping_stones|boat)$"](%s);node["hazard"="flooding"](%s);way["highway"]["surface"~"^(unpaved|gravel|fine_gravel|compacted|dirt|earth|ground|sand|pebblestone)$"](%s););out geom tags;`,
		bbox, bbox, bbox, bbox, bbox, bbox)
}

func postOverpass(ctx context.Context, client *http.Client, endpoints []string, query string) ([]byte, error) {
	form := url.Values{"data": {query}}.Encode()
	var lastErr error
	for attempt := range 3 {
		for _, ep := range endpoints {
			req, err := http.NewRequestWithContext(ctx, http.MethodPost, ep, bytes.NewBufferString(form))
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
					return data, nil
				}
				if readErr != nil {
					lastErr = readErr
				} else {
					lastErr = fmt.Errorf("overpass HTTP %d from %s", resp.StatusCode, ep)
				}
			} else {
				lastErr = err
			}
			if err := sleepCtx(ctx, 800*time.Millisecond); err != nil {
				return nil, err
			}
		}
		if attempt < 2 {
			if err := sleepCtx(ctx, 2500*time.Millisecond<<attempt); err != nil {
				return nil, err
			}
		}
	}
	return nil, fmt.Errorf("all overpass endpoints failed: %w", lastErr)
}

func cumulativeMeters(coords []catalog.Coordinate) []float64 {
	cum := make([]float64, len(coords))
	for i := 1; i < len(coords); i++ {
		cum[i] = cum[i-1] + HaversineM(coords[i-1], coords[i])
	}
	return cum
}

func projectToPolyline(p catalog.Coordinate, coords []catalog.Coordinate, cumM []float64) (mile, offM float64) {
	bestDist := math.Inf(1)
	bestM := 0.0
	for i := 0; i < len(coords)-1; i++ {
		a, b := coords[i], coords[i+1]
		latMid := ((a[1] + b[1]) * 0.5) * math.Pi / 180.0
		kx := math.Cos(latMid) * 111320.0
		ky := 110540.0
		abx := (b[0] - a[0]) * kx
		aby := (b[1] - a[1]) * ky
		apx := (p[0] - a[0]) * kx
		apy := (p[1] - a[1]) * ky
		lenSq := abx*abx + aby*aby
		t := 0.0
		if lenSq > 1e-6 {
			t = math.Max(0, math.Min(1, (apx*abx+apy*aby)/lenSq))
		}
		proj := catalog.Coordinate{a[0] + t*(b[0]-a[0]), a[1] + t*(b[1]-a[1])}
		d := HaversineM(p, proj)
		if d < bestDist {
			bestDist = d
			bestM = cumM[i] + t*(cumM[i+1]-cumM[i])
		}
	}
	return bestM / metersPerMile, bestDist
}

func mergeUnpavedSegments(segs []catalog.UnpavedSegment) []catalog.UnpavedSegment {
	if len(segs) == 0 {
		return nil
	}
	slices.SortFunc(segs, func(a, b catalog.UnpavedSegment) int {
		if a.StartMi < b.StartMi {
			return -1
		}
		if a.StartMi > b.StartMi {
			return 1
		}
		return 0
	})
	merged := []catalog.UnpavedSegment{segs[0]}
	for _, s := range segs[1:] {
		last := &merged[len(merged)-1]
		if s.StartMi-last.EndMi <= 0.15 {
			if s.EndMi > last.EndMi {
				last.EndMi = s.EndMi
			}
			last.LengthMi = last.EndMi - last.StartMi
			if last.RoadName == nil && s.RoadName != nil {
				last.RoadName = s.RoadName
			}
		} else {
			merged = append(merged, s)
		}
	}
	out := make([]catalog.UnpavedSegment, 0, len(merged))
	for _, s := range merged {
		if s.LengthMi >= minUnpavedSegMi {
			s.StartMi = round1(s.StartMi)
			s.EndMi = round1(s.EndMi)
			s.LengthMi = round1(s.LengthMi)
			out = append(out, s)
		}
	}
	return out
}

func hasTagCaseInsensitive(tags []string, target string) bool {
	for _, t := range tags {
		if strings.EqualFold(strings.TrimSpace(t), target) {
			return true
		}
	}
	return false
}

func firstNonEmpty(values ...string) string {
	for _, v := range values {
		if t := strings.TrimSpace(v); t != "" {
			return t
		}
	}
	return ""
}

func containsAny(s string, subs ...string) bool {
	for _, sub := range subs {
		if strings.Contains(s, sub) {
			return true
		}
	}
	return false
}
