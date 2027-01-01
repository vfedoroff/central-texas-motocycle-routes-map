package export

import (
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/paulmach/orb"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	// DefaultNearbyRadiusM is the default route-to-place corridor radius in meters.
	DefaultNearbyRadiusM = 2000.0
	// DefaultNearbyLimit is the maximum number of auto-discovered nearby places per route.
	DefaultNearbyLimit = 20
	routeEarthRadiusM  = 6371008.8
)

// HaversineDistanceM computes the great-circle distance in meters between two [lon, lat] coords.
func HaversineDistanceM(a, b catalog.Coordinate) float64 {
	lat1 := a[1] * math.Pi / 180.0
	lat2 := b[1] * math.Pi / 180.0
	dLat := (b[1] - a[1]) * math.Pi / 180.0
	dLon := (b[0] - a[0]) * math.Pi / 180.0
	sLat := math.Sin(dLat / 2.0)
	sLon := math.Sin(dLon / 2.0)
	h := sLat*sLat + math.Cos(lat1)*math.Cos(lat2)*sLon*sLon
	return 2.0 * routeEarthRadiusM * math.Asin(math.Min(1.0, math.Sqrt(h)))
}

// PointToSegmentDistanceM projects point p onto segment [a, b] in local metric frame.
func PointToSegmentDistanceM(p, a, b catalog.Coordinate) float64 {
	latMid := ((a[1] + b[1]) * 0.5) * math.Pi / 180.0
	kx := math.Cos(latMid) * 111320.0
	ky := 110540.0
	abx := (b[0] - a[0]) * kx
	aby := (b[1] - a[1]) * ky
	segLenSq := abx*abx + aby*aby
	if segLenSq <= 1e-6 {
		return HaversineDistanceM(p, a)
	}
	apx := (p[0] - a[0]) * kx
	apy := (p[1] - a[1]) * ky
	t := math.Max(0, math.Min(1, (apx*abx+apy*aby)/segLenSq))
	proj := catalog.Coordinate{a[0] + t*(b[0]-a[0]), a[1] + t*(b[1]-a[1])}
	return HaversineDistanceM(p, proj)
}

// PointToPolylineDistanceM returns the minimum distance in meters from p to polyline coords.
func PointToPolylineDistanceM(p catalog.Coordinate, coords []catalog.Coordinate) float64 {
	if len(coords) == 0 {
		return math.Inf(1)
	}
	if len(coords) == 1 {
		return HaversineDistanceM(p, coords[0])
	}
	best := math.Inf(1)
	for i := 0; i < len(coords)-1; i++ {
		if d := PointToSegmentDistanceM(p, coords[i], coords[i+1]); d < best {
			best = d
		}
	}
	return best
}

// ExpandedRouteBound returns an orb.Bound covering coords padded by radiusM * 1.05 in degrees (Phase 0.3).
func ExpandedRouteBound(coords []catalog.Coordinate, radiusM float64) orb.Bound {
	if len(coords) == 0 {
		return orb.Bound{}
	}
	b := orb.Bound{
		Min: orb.Point{coords[0][0], coords[0][1]},
		Max: orb.Point{coords[0][0], coords[0][1]},
	}
	for _, c := range coords[1:] {
		b = b.Extend(orb.Point{c[0], c[1]})
	}
	expanded := radiusM * 1.05
	midLat := ((b.Min[1] + b.Max[1]) * 0.5) * math.Pi / 180.0
	cosLat := math.Max(math.Cos(midLat), 0.1)
	dLat := expanded / 110540.0
	dLon := expanded / (111320.0 * cosLat)
	return orb.Bound{
		Min: orb.Point{b.Min[0] - dLon, b.Min[1] - dLat},
		Max: orb.Point{b.Max[0] + dLon, b.Max[1] + dLat},
	}
}

// RoutePlaces resolves authored stops and auto-discovered nearby places along a route.
// Uses an expanded orb.Bound bbox prefilter (Phase 0.3) before polyline distance checks.
func RoutePlaces(route *catalog.Object, cat *catalog.Collection, radiusM float64, limit int) (stops []catalog.StopDetail, nearby []catalog.NearbyPlace) {
	if route == nil || cat == nil {
		return []catalog.StopDetail{}, []catalog.NearbyPlace{}
	}
	if radiusM <= 0 {
		radiusM = DefaultNearbyRadiusM
	}
	if limit <= 0 {
		limit = DefaultNearbyLimit
	}

	placesByID := make(map[string]*catalog.Object)
	var allPlaces []*catalog.Object
	for i := range cat.Objects {
		obj := &cat.Objects[i]
		if obj.Key.Kind == catalog.ObjectKindPlace && obj.Place != nil {
			placesByID[obj.Key.ID] = obj
			allPlaces = append(allPlaces, obj)
		}
	}

	stopIDs := make(map[string]struct{})
	stops = []catalog.StopDetail{}
	if route.Route != nil {
		for _, authored := range route.Route.Stops {
			pl, ok := placesByID[authored.PlaceID]
			if !ok {
				continue
			}
			stopIDs[authored.PlaceID] = struct{}{}
			stops = append(stops, catalog.StopDetail{
				Key:         pl.Key,
				Title:       pl.Title,
				PageURL:     fmt.Sprintf("/places/%s/", pl.Key.ID),
				Coordinates: pl.Place.Coordinates,
				Note:        authored.Note,
			})
		}
	}

	nearby = []catalog.NearbyPlace{}
	if len(route.Geometry) > 0 {
		bbox := ExpandedRouteBound(route.Geometry, radiusM)
		for _, pl := range allPlaces {
			if _, isStop := stopIDs[pl.Key.ID]; isStop {
				continue
			}
			pt := orb.Point{pl.Place.Coordinates[0], pl.Place.Coordinates[1]}
			if !bbox.Contains(pt) {
				continue
			}
			dist := PointToPolylineDistanceM(pl.Place.Coordinates, route.Geometry)
			if dist <= radiusM {
				nearby = append(nearby, catalog.NearbyPlace{
					Key:         pl.Key,
					Title:       pl.Title,
					PageURL:     fmt.Sprintf("/places/%s/", pl.Key.ID),
					Coordinates: pl.Place.Coordinates,
					DistanceM:   math.Round(dist*10.0) / 10.0,
				})
			}
		}
		slices.SortFunc(nearby, func(a, b catalog.NearbyPlace) int {
			if a.DistanceM != b.DistanceM {
				if a.DistanceM < b.DistanceM {
					return -1
				}
				return 1
			}
			if c := strings.Compare(strings.ToLower(a.Title), strings.ToLower(b.Title)); c != 0 {
				return c
			}
			return strings.Compare(a.Key.ID, b.Key.ID)
		})
		if len(nearby) > limit {
			nearby = nearby[:limit]
		}
	}
	return stops, nearby
}
