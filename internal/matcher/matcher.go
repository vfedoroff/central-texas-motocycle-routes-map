// Package matcher indexes route geometry in an R-tree for fast road-alert matching.
package matcher

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math"
	"slices"

	"github.com/tidwall/rtree"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	metersPerDegLat          = 110_540.0
	metersPerDegLonEquator   = 111_320.0
	DefaultDownsampleSpacing = 50.0
	defaultSharpTurnDeg      = 20.0
)

type BootstrapCounts struct {
	Routes int `json:"routes"`
	Places int `json:"places"`
	Posts  int `json:"posts"`
}

type NamedRoute struct {
	ID     string
	Coords []catalog.Coordinate
}

type routeSegment struct {
	routeID string
	p0      catalog.Coordinate
	p1      catalog.Coordinate
}

// Matcher indexes route polyline segments in an R-tree for fast proximity queries.
type Matcher struct {
	tree         rtree.RTreeG[routeSegment]
	routeCount   int
	segmentCount int
}

func haversineM(a, b catalog.Coordinate) float64 {
	lon1 := a[0] * math.Pi / 180.0
	lat1 := a[1] * math.Pi / 180.0
	lon2 := b[0] * math.Pi / 180.0
	lat2 := b[1] * math.Pi / 180.0
	dLat := lat2 - lat1
	dLon := lon2 - lon1
	sinLat := math.Sin(dLat / 2.0)
	sinLon := math.Sin(dLon / 2.0)
	h := sinLat*sinLat + math.Cos(lat1)*math.Cos(lat2)*sinLon*sinLon
	if h > 1.0 {
		h = 1.0
	}
	return 2.0 * 6_371_000.0 * math.Asin(math.Sqrt(h))
}

func initialBearingDeg(a, b catalog.Coordinate) float64 {
	lon1 := a[0] * math.Pi / 180.0
	lat1 := a[1] * math.Pi / 180.0
	lon2 := b[0] * math.Pi / 180.0
	lat2 := b[1] * math.Pi / 180.0
	dLon := lon2 - lon1
	x := math.Sin(dLon) * math.Cos(lat2)
	y := math.Cos(lat1)*math.Sin(lat2) - math.Sin(lat1)*math.Cos(lat2)*math.Cos(dLon)
	deg := math.Atan2(x, y) * 180.0 / math.Pi
	return math.Mod(math.Mod(deg, 360.0)+360.0, 360.0)
}

func turnAngleDeg(b1, b2 float64) float64 {
	diff := math.Mod(math.Abs(b1-b2), 360.0)
	return min(diff, 360.0-diff)
}

// DownsamplePolyline keeps endpoints, vertices spaced at least minSpacingM apart,
// and vertices with a turn angle >= 20 degrees so sharp loops and hairpins are preserved.
func DownsamplePolyline(coords []catalog.Coordinate, minSpacingM float64) []catalog.Coordinate {
	if minSpacingM <= 0 || len(coords) <= 2 {
		return coords
	}
	out := make([]catalog.Coordinate, 0, len(coords)/2+2)
	out = append(out, coords[0])
	lastKept := coords[0]

	for i := 1; i < len(coords)-1; i++ {
		curr := coords[i]
		if haversineM(lastKept, curr) >= minSpacingM {
			out = append(out, curr)
			lastKept = curr
			continue
		}
		prev := coords[i-1]
		next := coords[i+1]
		if haversineM(prev, curr) >= 0.5 && haversineM(curr, next) >= 0.5 {
			if turnAngleDeg(initialBearingDeg(prev, curr), initialBearingDeg(curr, next)) >= defaultSharpTurnDeg {
				out = append(out, curr)
				lastKept = curr
			}
		}
	}

	out = append(out, coords[len(coords)-1])
	return out
}

func New(routes []NamedRoute) *Matcher {
	return NewWithSpacing(routes, DefaultDownsampleSpacing)
}

func NewWithSpacing(routes []NamedRoute, minSpacingM float64) *Matcher {
	var tr rtree.RTreeG[routeSegment]
	segCount := 0
	for _, r := range routes {
		pts := DownsamplePolyline(r.Coords, minSpacingM)
		for i := range len(pts) - 1 {
			p0, p1 := pts[i], pts[i+1]
			minPt := [2]float64{min(p0[0], p1[0]), min(p0[1], p1[1])}
			maxPt := [2]float64{max(p0[0], p1[0]), max(p0[1], p1[1])}
			tr.Insert(minPt, maxPt, routeSegment{routeID: r.ID, p0: p0, p1: p1})
			segCount++
		}
	}
	return &Matcher{
		tree:         tr,
		routeCount:   len(routes),
		segmentCount: segCount,
	}
}

func (m *Matcher) RouteCount() int   { return m.routeCount }
func (m *Matcher) SegmentCount() int { return m.segmentCount }

// MatchGeometry returns sorted, deduplicated route IDs within thresholdM meters of the GeoJSON geometry.
func (m *Matcher) MatchGeometry(raw json.RawMessage, thresholdM float64) []string {
	if len(raw) == 0 {
		return []string{}
	}
	var g struct {
		Type        string          `json:"type"`
		Coordinates json.RawMessage `json:"coordinates"`
	}
	if err := json.Unmarshal(raw, &g); err != nil || len(g.Coordinates) == 0 {
		return []string{}
	}

	padDeg := (thresholdM / metersPerDegLat) * 1.5
	matched := make(map[string]struct{})

	switch g.Type {
	case "Point":
		if pt, ok := parsePoint(g.Coordinates); ok {
			m.matchPoint(pt, padDeg, thresholdM, matched)
		}
	case "LineString":
		if line, ok := parseLine(g.Coordinates); ok {
			m.matchPolyline(line, padDeg, thresholdM, matched)
		}
	case "MultiLineString":
		var lines []json.RawMessage
		if err := json.Unmarshal(g.Coordinates, &lines); err == nil {
			for _, rawLine := range lines {
				if line, ok := parseLine(rawLine); ok {
					m.matchPolyline(line, padDeg, thresholdM, matched)
				}
			}
		}
	}

	out := make([]string, 0, len(matched))
	for id := range matched {
		out = append(out, id)
	}
	slices.Sort(out)
	return out
}

func (m *Matcher) matchPoint(pt catalog.Coordinate, padDeg, thresholdM float64, matched map[string]struct{}) {
	minPt := [2]float64{pt[0] - padDeg, pt[1] - padDeg}
	maxPt := [2]float64{pt[0] + padDeg, pt[1] + padDeg}
	m.tree.Search(minPt, maxPt, func(_, _ [2]float64, seg routeSegment) bool {
		if _, exists := matched[seg.routeID]; exists {
			return true
		}
		if pointToSegmentDistanceM(pt, seg.p0, seg.p1) <= thresholdM {
			matched[seg.routeID] = struct{}{}
		}
		return true
	})
}

func (m *Matcher) matchPolyline(line []catalog.Coordinate, padDeg, thresholdM float64, matched map[string]struct{}) {
	if len(line) == 1 {
		m.matchPoint(line[0], padDeg, thresholdM, matched)
		return
	}
	for i := range len(line) - 1 {
		a, b := line[i], line[i+1]
		minPt := [2]float64{min(a[0], b[0]) - padDeg, min(a[1], b[1]) - padDeg}
		maxPt := [2]float64{max(a[0], b[0]) + padDeg, max(a[1], b[1]) + padDeg}
		m.tree.Search(minPt, maxPt, func(_, _ [2]float64, seg routeSegment) bool {
			if _, exists := matched[seg.routeID]; exists {
				return true
			}
			if segmentToSegmentDistanceM(a, b, seg.p0, seg.p1) <= thresholdM {
				matched[seg.routeID] = struct{}{}
			}
			return true
		})
	}
}

type CatalogIDs struct {
	Routes map[string]string
	Places map[string]string
	Posts  map[string]string
}

func NewCatalogIDs() *CatalogIDs {
	return &CatalogIDs{
		Routes: make(map[string]string),
		Places: make(map[string]string),
		Posts:  make(map[string]string),
	}
}

func (c *CatalogIDs) Contains(kind, id string) bool {
	_, ok := c.TitleFor(kind, id)
	return ok
}

func (c *CatalogIDs) TitleFor(kind, id string) (string, bool) {
	if c == nil {
		return "", false
	}
	switch kind {
	case "route":
		t, ok := c.Routes[id]
		return t, ok
	case "place":
		t, ok := c.Places[id]
		return t, ok
	case "post":
		t, ok := c.Posts[id]
		return t, ok
	default:
		return "", false
	}
}

type Snapshot struct {
	Registry         *catalog.StateRegistry
	Matcher          *Matcher
	Counts           BootstrapCounts
	CatalogVersion   string
	ManualAdvisories []catalog.ResolvedRoadAdvisory
	CatalogIDs       *CatalogIDs
}

func LoadSnapshot(root string) (*Snapshot, error) {
	registry, regDiags := catalog.LoadStateRegistry(root)
	for _, d := range regDiags {
		if d.Severity == catalog.SeverityError {
			return nil, fmt.Errorf("failed to load state registry (%s): %s", d.File, d.Message)
		}
	}

	cat, loadDiags := catalog.LoadForStates(root, registry, "")
	if len(loadDiags) > 0 {
		first := loadDiags[0]
		return nil, fmt.Errorf("failed to load catalog (%d issues): %s: %s", len(loadDiags), first.File, first.Message)
	}

	posts, postDiags := catalog.LoadPosts(root)
	if len(postDiags) > 0 {
		first := postDiags[0]
		return nil, fmt.Errorf("failed to load posts (%d issues): %s: %s", len(postDiags), first.File, first.Message)
	}

	var (
		routesGeom       []NamedRoute
		placesCount      int
		fingerprintItems []string
		ids              = NewCatalogIDs()
	)

	for i := range cat.Objects {
		obj := &cat.Objects[i]
		stamp := ""
		if obj.UpdatedOn != nil {
			stamp = *obj.UpdatedOn
		}
		switch obj.Key.Kind {
		case catalog.ObjectKindRoute:
			fingerprintItems = append(fingerprintItems, fmt.Sprintf("route:%s:%s", obj.Key.ID, stamp))
			ids.Routes[obj.Key.ID] = obj.Title
			if len(obj.Geometry) > 0 {
				routesGeom = append(routesGeom, NamedRoute{ID: obj.Key.ID, Coords: obj.Geometry})
			}
		case catalog.ObjectKindPlace:
			placesCount++
			fingerprintItems = append(fingerprintItems, fmt.Sprintf("place:%s:%s", obj.Key.ID, stamp))
			ids.Places[obj.Key.ID] = obj.Title
		case catalog.ObjectKindRoad:
			fingerprintItems = append(fingerprintItems, fmt.Sprintf("road:%s:%s", obj.Key.ID, stamp))
		}
	}

	publishedPosts := 0
	for _, post := range posts {
		if post.Draft {
			continue
		}
		publishedPosts++
		ids.Posts[post.ID] = post.Title
		stamp := post.PublishedOn
		if post.UpdatedOn != nil && *post.UpdatedOn != "" {
			stamp = *post.UpdatedOn
		}
		fingerprintItems = append(fingerprintItems, fmt.Sprintf("post:%s:%s", post.ID, stamp))
	}

	slices.Sort(fingerprintItems)
	h := sha256.New()
	for _, item := range fingerprintItems {
		h.Write([]byte(item))
		h.Write([]byte("\n"))
	}
	catalogVersion := EncodeHexPrefix(h.Sum(nil), 8)

	m := New(routesGeom)
	counts := BootstrapCounts{
		Routes: m.RouteCount(),
		Places: placesCount,
		Posts:  publishedPosts,
	}

	metrics, err := catalog.LoadRouteMetrics(root)
	if err != nil {
		return nil, fmt.Errorf("failed to load route metrics: %w", err)
	}
	for _, entry := range metrics.Routes {
		if entry.Fuel == nil {
			continue
		}
		for _, stop := range entry.Fuel.Stops {
			slug := catalog.FuelStopSlugID(stop)
			if _, exists := ids.Places[slug]; !exists {
				ids.Places[slug] = stop.Name
			}
		}
	}

	advFile, advLoadDiags := catalog.LoadRoadAdvisories(root)
	if len(advLoadDiags) > 0 {
		first := advLoadDiags[0]
		return nil, fmt.Errorf("failed to load road advisories (%d issues): %s: %s", len(advLoadDiags), first.File, first.Message)
	}
	manualAdvisories, advDiags := catalog.ValidateRoadAdvisoriesAt(advFile, cat, registry, catalog.CurrentUTCDateOnly())
	for _, d := range advDiags {
		if d.Severity == catalog.SeverityError {
			return nil, fmt.Errorf("invalid road advisories in %s: %s", d.File, d.Message)
		}
	}

	return &Snapshot{
		Registry:         registry,
		Matcher:          m,
		Counts:           counts,
		CatalogVersion:   catalogVersion,
		ManualAdvisories: manualAdvisories,
		CatalogIDs:       ids,
	}, nil
}

func EncodeHexPrefix(b []byte, numBytes int) string {
	n := min(len(b), numBytes)
	return hex.EncodeToString(b[:n])
}

func parsePoint(raw json.RawMessage) (catalog.Coordinate, bool) {
	var arr []float64
	if err := json.Unmarshal(raw, &arr); err != nil || len(arr) < 2 {
		return catalog.Coordinate{}, false
	}
	lon, lat := arr[0], arr[1]
	if math.IsNaN(lon) || math.IsNaN(lat) || math.IsInf(lon, 0) || math.IsInf(lat, 0) {
		return catalog.Coordinate{}, false
	}
	return catalog.Coordinate{lon, lat}, true
}

func parseLine(raw json.RawMessage) ([]catalog.Coordinate, bool) {
	var arr []json.RawMessage
	if err := json.Unmarshal(raw, &arr); err != nil {
		return nil, false
	}
	pts := make([]catalog.Coordinate, 0, len(arr))
	for _, item := range arr {
		if pt, ok := parsePoint(item); ok {
			pts = append(pts, pt)
		}
	}
	if len(pts) == 0 {
		return nil, false
	}
	return pts, true
}

type xy struct{ x, y float64 }

func project(pt catalog.Coordinate, originLon, originLat, scaleX float64) xy {
	return xy{
		x: (pt[0] - originLon) * scaleX,
		y: (pt[1] - originLat) * metersPerDegLat,
	}
}

func pointToSegment2D(p, a, b xy) float64 {
	dx := b.x - a.x
	dy := b.y - a.y
	lenSq := dx*dx + dy*dy
	if lenSq <= 1e-12 {
		return math.Hypot(p.x-a.x, p.y-a.y)
	}
	t := ((p.x-a.x)*dx + (p.y-a.y)*dy) / lenSq
	t = max(0.0, min(1.0, t))
	return math.Hypot(p.x-(a.x+t*dx), p.y-(a.y+t*dy))
}

func orient(a, b, c xy) float64 {
	return (b.x-a.x)*(c.y-a.y) - (b.y-a.y)*(c.x-a.x)
}

func onSegmentBbox(p, a, b xy) bool {
	return p.x >= min(a.x, b.x)-1e-9 &&
		p.x <= max(a.x, b.x)+1e-9 &&
		p.y >= min(a.y, b.y)-1e-9 &&
		p.y <= max(a.y, b.y)+1e-9
}

func segmentsIntersect(a, b, c, d xy) bool {
	o1 := orient(a, b, c)
	o2 := orient(a, b, d)
	o3 := orient(c, d, a)
	o4 := orient(c, d, b)
	if ((o1 > 0 && o2 < 0) || (o1 < 0 && o2 > 0)) && ((o3 > 0 && o4 < 0) || (o3 < 0 && o4 > 0)) {
		return true
	}
	return (math.Abs(o1) <= 1e-9 && onSegmentBbox(c, a, b)) ||
		(math.Abs(o2) <= 1e-9 && onSegmentBbox(d, a, b)) ||
		(math.Abs(o3) <= 1e-9 && onSegmentBbox(a, c, d)) ||
		(math.Abs(o4) <= 1e-9 && onSegmentBbox(b, c, d))
}

func pointToSegmentDistanceM(pt, a, b catalog.Coordinate) float64 {
	latMid := (pt[1] + a[1] + b[1]) / 3.0
	scaleX := metersPerDegLonEquator * math.Cos(latMid*math.Pi/180.0)
	pa := project(a, pt[0], pt[1], scaleX)
	pb := project(b, pt[0], pt[1], scaleX)
	return pointToSegment2D(xy{0, 0}, pa, pb)
}

func segmentToSegmentDistanceM(a, b, c, d catalog.Coordinate) float64 {
	latMid := 0.25 * (a[1] + b[1] + c[1] + d[1])
	scaleX := metersPerDegLonEquator * math.Cos(latMid*math.Pi/180.0)
	pa := xy{0, 0}
	pb := project(b, a[0], a[1], scaleX)
	pc := project(c, a[0], a[1], scaleX)
	pd := project(d, a[0], a[1], scaleX)
	if segmentsIntersect(pa, pb, pc, pd) {
		return 0.0
	}
	return min(
		pointToSegment2D(pa, pc, pd),
		pointToSegment2D(pb, pc, pd),
		pointToSegment2D(pc, pa, pb),
		pointToSegment2D(pd, pa, pb),
	)
}
