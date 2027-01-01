package export

import (
	"bytes"
	"encoding/json"
	"encoding/xml"
	"fmt"
	"math"
	"slices"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	maxGPXTrackSegmentM  = 250.0
	maxGPXRoutePoints    = 95
	loopFinishOffsetM    = 150.0
	minRouteSpacingM     = 800.0
	defaultRouteSpacingM = 3000.0
	intersectionTurnDeg  = 50.0
	gpxEarthRadiusM      = 6371000.0
)

func gpxHaversineM(a, b catalog.Coordinate) float64 {
	lat1 := a[1] * math.Pi / 180.0
	lat2 := b[1] * math.Pi / 180.0
	dLat := (b[1] - a[1]) * math.Pi / 180.0
	dLon := (b[0] - a[0]) * math.Pi / 180.0
	sLat := math.Sin(dLat / 2.0)
	sLon := math.Sin(dLon / 2.0)
	h := sLat*sLat + math.Cos(lat1)*math.Cos(lat2)*sLon*sLon
	return 2.0 * gpxEarthRadiusM * math.Asin(math.Min(1.0, math.Sqrt(h)))
}

func round6(v float64) float64 {
	return math.Round(v*1_000_000.0) / 1_000_000.0
}

// DensifyTrackCoords linearly interpolates segments longer than maxSegmentM while preserving original vertices.
func DensifyTrackCoords(coords []catalog.Coordinate, maxSegmentM float64) []catalog.Coordinate {
	if len(coords) <= 1 || maxSegmentM <= 0 {
		out := make([]catalog.Coordinate, len(coords))
		copy(out, coords)
		return out
	}
	out := make([]catalog.Coordinate, 0, len(coords))
	out = append(out, coords[0])
	for i := 1; i < len(coords); i++ {
		a, b := coords[i-1], coords[i]
		dist := gpxHaversineM(a, b)
		if dist > maxSegmentM {
			steps := int(math.Ceil(dist / maxSegmentM))
			for s := 1; s < steps; s++ {
				t := float64(s) / float64(steps)
				out = append(out, catalog.Coordinate{
					round6(a[0] + t*(b[0]-a[0])),
					round6(a[1] + t*(b[1]-a[1])),
				})
			}
		}
		out = append(out, b)
	}
	return out
}

// SelectRouteShapingPoints selects up to 95 GPX route shaping points nudged off sharp intersections.
func SelectRouteShapingPoints(coords []catalog.Coordinate) []catalog.Coordinate {
	if len(coords) <= 2 {
		out := make([]catalog.Coordinate, len(coords))
		copy(out, coords)
		return out
	}

	fullCum := gpxCumDist(coords)
	fullTotalM := fullCum[len(fullCum)-1]
	work := coords
	closed := coords[0] == coords[len(coords)-1]
	if closed && fullTotalM > loopFinishOffsetM*4.0 && len(coords) > 3 {
		finishIdx := len(coords) - 1
		for i := len(coords) - 2; i > 0; i-- {
			if gpxHaversineM(coords[0], coords[i]) >= loopFinishOffsetM {
				finishIdx = i
				break
			}
		}
		work = coords[:finishIdx+1]
	}

	n := len(work)
	if n <= 2 {
		out := make([]catalog.Coordinate, len(work))
		copy(out, work)
		return out
	}

	cum := gpxCumDist(work)
	totalM := cum[n-1]
	const interiorBudget = maxGPXRoutePoints - 2
	spacingM := math.Max(defaultRouteSpacingM, math.Max(totalM/float64(interiorBudget), minRouteSpacingM))
	minSepM := spacingM * 0.5
	dpBudget := (interiorBudget * 3) / 5

	selected := make([]int, 0, maxGPXRoutePoints)
	selected = append(selected, 0, n-1)
	selectedSet := map[int]struct{}{0: {}, n - 1: {}}

	canAdd := func(idx int) bool {
		if idx <= 0 || idx >= n-1 {
			return false
		}
		if _, exists := selectedSet[idx]; exists {
			return false
		}
		for _, s := range selected {
			if math.Abs(cum[idx]-cum[s]) < minSepM {
				return false
			}
		}
		return true
	}

	// Closed-loop seed: farthest vertex from start.
	if closed {
		farIdx := 0
		farDist := -1.0
		for i := 1; i < n-1; i++ {
			if d := gpxHaversineM(work[0], work[i]); d > farDist {
				farDist = d
				farIdx = i
			}
		}
		farIdx = nudgeOffIntersection(work, cum, farIdx)
		if canAdd(farIdx) {
			selected = append(selected, farIdx)
			selectedSet[farIdx] = struct{}{}
		}
	}

	// Phase A: greedy Douglas-Peucker up to dpBudget.
	for added := 0; added < dpBudget; added++ {
		slices.Sort(selected)
		bestIdx := -1
		bestDist := 120.0
		for s := 0; s < len(selected)-1; s++ {
			aIdx, bIdx := selected[s], selected[s+1]
			for i := aIdx + 1; i < bIdx; i++ {
				d := perpDistMeters(work[i], work[aIdx], work[bIdx])
				if d > bestDist {
					cand := nudgeOffIntersection(work, cum, i)
					if canAdd(cand) {
						bestDist = d
						bestIdx = cand
					}
				}
			}
		}
		if bestIdx < 0 {
			break
		}
		selected = append(selected, bestIdx)
		selectedSet[bestIdx] = struct{}{}
	}

	// Phase B: gap fill for spans exceeding 1.35 * spacingM.
	slices.Sort(selected)
	var fills []int
	for s := 0; s < len(selected)-1; s++ {
		aIdx, bIdx := selected[s], selected[s+1]
		spanM := cum[bIdx] - cum[aIdx]
		if spanM <= spacingM*1.35 {
			continue
		}
		count := int(math.Ceil(spanM/spacingM)) - 1
		for k := 1; k <= count; k++ {
			target := cum[aIdx] + (float64(k)/float64(count+1))*spanM
			idx := nearestIndexByCum(cum, aIdx+1, bIdx-1, target)
			cand := nudgeOffIntersection(work, cum, idx)
			if cand > aIdx && cand < bIdx {
				fills = append(fills, cand)
			}
		}
	}
	for _, f := range fills {
		if _, ok := selectedSet[f]; !ok && f > 0 && f < n-1 {
			selected = append(selected, f)
			selectedSet[f] = struct{}{}
		}
	}

	slices.Sort(selected)
	// Hard cap at maxGPXRoutePoints by dropping interior point with smallest neighbor gap.
	for len(selected) > maxGPXRoutePoints {
		dropPos := 1
		minGap := math.Inf(1)
		for i := 1; i < len(selected)-1; i++ {
			gap := cum[selected[i+1]] - cum[selected[i-1]]
			if gap < minGap {
				minGap = gap
				dropPos = i
			}
		}
		selected = slices.Delete(selected, dropPos, dropPos+1)
	}

	out := make([]catalog.Coordinate, len(selected))
	for i, idx := range selected {
		out[i] = work[idx]
	}
	return out
}

func gpxCumDist(coords []catalog.Coordinate) []float64 {
	cum := make([]float64, len(coords))
	for i := 1; i < len(coords); i++ {
		cum[i] = cum[i-1] + gpxHaversineM(coords[i-1], coords[i])
	}
	return cum
}

func perpDistMeters(p, a, b catalog.Coordinate) float64 {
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
	return gpxHaversineM(p, proj)
}

func localTurnAngleDeg(coords []catalog.Coordinate, idx int) float64 {
	if idx <= 0 || idx >= len(coords)-1 {
		return 0
	}
	a, b, c := coords[idx-1], coords[idx], coords[idx+1]
	latRad := b[1] * math.Pi / 180.0
	kx := math.Cos(latRad) * 111320.0
	ky := 110540.0
	h1 := math.Atan2((b[1]-a[1])*ky, (b[0]-a[0])*kx)
	h2 := math.Atan2((c[1]-b[1])*ky, (c[0]-b[0])*kx)
	diff := math.Mod((h2-h1)*180.0/math.Pi, 360.0)
	if diff > 180 {
		diff -= 360
	} else if diff < -180 {
		diff += 360
	}
	return math.Abs(diff)
}

func nudgeOffIntersection(coords []catalog.Coordinate, cum []float64, idx int) int {
	if idx <= 0 || idx >= len(coords)-1 || localTurnAngleDeg(coords, idx) <= intersectionTurnDeg {
		return idx
	}
	base := cum[idx]
	for j := idx + 1; j < len(coords)-1; j++ {
		d := cum[j] - base
		if d > 250.0 {
			break
		}
		if d >= 150.0 && localTurnAngleDeg(coords, j) <= intersectionTurnDeg {
			return j
		}
	}
	for j := idx + 1; j < len(coords)-1; j++ {
		d := cum[j] - base
		if d > 250.0 {
			break
		}
		if d >= 50.0 && localTurnAngleDeg(coords, j) <= intersectionTurnDeg {
			return j
		}
	}
	return idx
}

func nearestIndexByCum(cum []float64, lo, hi int, target float64) int {
	if lo >= hi {
		return lo
	}
	best := lo
	bestDiff := math.Abs(cum[lo] - target)
	for i := lo + 1; i <= hi; i++ {
		if d := math.Abs(cum[i] - target); d < bestDiff {
			bestDiff = d
			best = i
		}
	}
	return best
}

type gpxDoc struct {
	XMLName  xml.Name  `xml:"gpx"`
	Version  string    `xml:"version,attr"`
	Creator  string    `xml:"creator,attr"`
	Xmlns    string    `xml:"xmlns,attr"`
	XmlnsTrp string    `xml:"xmlns:trp,attr,omitempty"`
	Metadata gpxMeta   `xml:"metadata"`
	Waypts   []gpxWpt  `xml:"wpt,omitempty"`
	Route    *gpxRoute `xml:"rte,omitempty"`
	Track    *gpxTrack `xml:"trk,omitempty"`
}

type gpxMeta struct {
	Name      string        `xml:"name"`
	Copyright *gpxCopyright `xml:"copyright,omitempty"`
	Link      *gpxLink      `xml:"link,omitempty"`
}

type gpxCopyright struct {
	Author  string `xml:"author,attr"`
	Year    string `xml:"year"`
	License string `xml:"license"`
}

type gpxLink struct {
	Href string `xml:"href,attr"`
	Text string `xml:"text"`
}

// gpxMetadata attributes the route geometry to OpenStreetMap. The
// geometry is derived from OSM road data, so the ODbL attribution
// travels with every downloaded file.
func gpxMetadata(title string) gpxMeta {
	return gpxMeta{
		Name: title,
		Copyright: &gpxCopyright{
			Author:  "OpenStreetMap contributors",
			Year:    "2027",
			License: "https://opendatacommons.org/licenses/odbl/1-0/",
		},
		Link: &gpxLink{
			Href: "https://www.openstreetmap.org/copyright",
			Text: "OpenStreetMap copyright and license",
		},
	}
}

type gpxWpt struct {
	Lat  string `xml:"lat,attr"`
	Lon  string `xml:"lon,attr"`
	Name string `xml:"name"`
	Desc string `xml:"desc,omitempty"`
}

type gpxRoute struct {
	Name   string     `xml:"name"`
	Points []gpxRtePt `xml:"rtept"`
}

type gpxRtePt struct {
	Lat  string     `xml:"lat,attr"`
	Lon  string     `xml:"lon,attr"`
	Name string     `xml:"name"`
	Ext  *gpxTrpExt `xml:"extensions,omitempty"`
}

type gpxTrpExt struct {
	ViaPoint     *struct{} `xml:"trp:ViaPoint,omitempty"`
	ShapingPoint *struct{} `xml:"trp:ShapingPoint,omitempty"`
}

type gpxTrack struct {
	Name     string      `xml:"name"`
	Segments []gpxTrkSeg `xml:"trkseg"`
}

type gpxTrkSeg struct {
	Points []gpxTrkPt `xml:"trkpt"`
}

type gpxTrkPt struct {
	Lat string `xml:"lat,attr"`
	Lon string `xml:"lon,attr"`
}

func buildGPXWaypoints(stops []catalog.StopDetail) []gpxWpt {
	if len(stops) == 0 {
		return nil
	}
	wpts := make([]gpxWpt, 0, len(stops))
	for _, s := range stops {
		desc := ""
		if s.Note != nil {
			desc = *s.Note
		}
		wpts = append(wpts, gpxWpt{
			Lat:  formatCoord(s.Coordinates[1]),
			Lon:  formatCoord(s.Coordinates[0]),
			Name: s.Title,
			Desc: desc,
		})
	}
	return wpts
}

func formatCoord(v float64) string {
	return fmt.Sprintf("%.6f", v)
}

func marshalGPX(doc gpxDoc) ([]byte, error) {
	var buf bytes.Buffer
	buf.WriteString(xml.Header)
	enc := xml.NewEncoder(&buf)
	enc.Indent("", "  ")
	if err := enc.Encode(doc); err != nil {
		return nil, err
	}
	buf.WriteByte('\n')
	return buf.Bytes(), nil
}

// RenderGPXTrack produces a GPX 1.1 Track file densified to <= 250 m segments.
func RenderGPXTrack(obj *catalog.Object, stops []catalog.StopDetail) ([]byte, error) {
	densified := DensifyTrackCoords(obj.Geometry, maxGPXTrackSegmentM)
	pts := make([]gpxTrkPt, len(densified))
	for i, c := range densified {
		pts[i] = gpxTrkPt{Lat: formatCoord(c[1]), Lon: formatCoord(c[0])}
	}
	doc := gpxDoc{
		Version:  "1.1",
		Creator:  "Ride Atlas",
		Xmlns:    "http://www.topografix.com/GPX/1/1",
		Metadata: gpxMetadata(obj.Title),
		Waypts:   buildGPXWaypoints(stops),
		Track: &gpxTrack{
			Name:     obj.Title,
			Segments: []gpxTrkSeg{{Points: pts}},
		},
	}
	return marshalGPX(doc)
}

// RenderGPXRoute produces a GPX 1.1 Route file with Garmin TripExtensions plus a backup track.
func RenderGPXRoute(obj *catalog.Object, stops []catalog.StopDetail) ([]byte, error) {
	shaping := SelectRouteShapingPoints(obj.Geometry)
	rtePts := make([]gpxRtePt, len(shaping))
	for i, c := range shaping {
		name := fmt.Sprintf("Via %d", i)
		ext := &gpxTrpExt{ShapingPoint: &struct{}{}}
		if i == 0 {
			name = "Start"
			ext = &gpxTrpExt{ViaPoint: &struct{}{}}
		} else if i == len(shaping)-1 {
			name = "Finish"
			ext = &gpxTrpExt{ViaPoint: &struct{}{}}
		}
		rtePts[i] = gpxRtePt{
			Lat:  formatCoord(c[1]),
			Lon:  formatCoord(c[0]),
			Name: name,
			Ext:  ext,
		}
	}

	densified := DensifyTrackCoords(obj.Geometry, maxGPXTrackSegmentM)
	trkPts := make([]gpxTrkPt, len(densified))
	for i, c := range densified {
		trkPts[i] = gpxTrkPt{Lat: formatCoord(c[1]), Lon: formatCoord(c[0])}
	}

	doc := gpxDoc{
		Version:  "1.1",
		Creator:  "Ride Atlas",
		Xmlns:    "http://www.topografix.com/GPX/1/1",
		XmlnsTrp: "http://www.garmin.com/xmlschemas/TripExtensions/v1",
		Metadata: gpxMetadata(obj.Title),
		Waypts:   buildGPXWaypoints(stops),
		Route: &gpxRoute{
			Name:   obj.Title,
			Points: rtePts,
		},
		Track: &gpxTrack{
			Name:     obj.Title + " (Track)",
			Segments: []gpxTrkSeg{{Points: trkPts}},
		},
	}
	return marshalGPX(doc)
}

// RenderRouteGeoJSON returns a standalone GeoJSON Feature download for a route.
func RenderRouteGeoJSON(coords []catalog.Coordinate) ([]byte, error) {
	feature := map[string]any{
		"type":       "Feature",
		"properties": map[string]any{},
		"geometry": map[string]any{
			"type":        "LineString",
			"coordinates": coords,
		},
	}
	return json.Marshal(feature)
}
