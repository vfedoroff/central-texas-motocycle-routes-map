package export

import (
	"math"

	"github.com/paulmach/orb"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

// DefaultOverviewToleranceM is the Douglas-Peucker simplification tolerance for overview GeoJSON lines.
const DefaultOverviewToleranceM = 25.0

// SimplifyOverview simplifies a polyline in local equirectangular metric space.
// Closed loops split at the vertex farthest from the start and keep identical first/last coords.
func SimplifyOverview(coords []catalog.Coordinate, toleranceM float64) []catalog.Coordinate {
	if len(coords) <= 2 || toleranceM <= 0 {
		out := make([]catalog.Coordinate, len(coords))
		copy(out, coords)
		return out
	}

	meanLat := 0.0
	for _, c := range coords {
		meanLat += c[1]
	}
	meanLat /= float64(len(coords))
	kx := math.Cos(meanLat*math.Pi/180.0) * 111320.0
	ky := 110540.0

	pts := make([]orb.Point, len(coords))
	for i, c := range coords {
		pts[i] = orb.Point{c[0] * kx, c[1] * ky}
	}

	keep := make([]bool, len(coords))
	keep[0] = true
	keep[len(coords)-1] = true

	closed := coords[0] == coords[len(coords)-1] && len(coords) > 3
	if closed {
		mid := 1
		maxDistSq := -1.0
		for i := 1; i < len(pts)-1; i++ {
			dx := pts[i][0] - pts[0][0]
			dy := pts[i][1] - pts[0][1]
			if d2 := dx*dx + dy*dy; d2 > maxDistSq {
				maxDistSq = d2
				mid = i
			}
		}
		keep[mid] = true
		douglasPeucker(pts, 0, mid, toleranceM*toleranceM, keep)
		douglasPeucker(pts, mid, len(pts)-1, toleranceM*toleranceM, keep)
	} else {
		douglasPeucker(pts, 0, len(pts)-1, toleranceM*toleranceM, keep)
	}

	out := make([]catalog.Coordinate, 0, len(coords))
	for i, c := range coords {
		if keep[i] {
			out = append(out, c)
		}
	}
	if closed && len(out) >= 2 {
		out[len(out)-1] = out[0]
	}
	return out
}

func douglasPeucker(pts []orb.Point, start, end int, tolSq float64, keep []bool) {
	if end <= start+1 {
		return
	}
	ax, ay := pts[start][0], pts[start][1]
	bx, by := pts[end][0], pts[end][1]
	abx, aby := bx-ax, by-ay
	abLenSq := abx*abx + aby*aby

	maxIdx := start
	maxDistSq := -1.0
	for i := start + 1; i < end; i++ {
		var d2 float64
		if abLenSq <= 1e-12 {
			dx, dy := pts[i][0]-ax, pts[i][1]-ay
			d2 = dx*dx + dy*dy
		} else {
			t := ((pts[i][0]-ax)*abx + (pts[i][1]-ay)*aby) / abLenSq
			if t < 0 {
				t = 0
			} else if t > 1 {
				t = 1
			}
			px, py := ax+t*abx, ay+t*aby
			dx, dy := pts[i][0]-px, pts[i][1]-py
			d2 = dx*dx + dy*dy
		}
		if d2 > maxDistSq {
			maxDistSq = d2
			maxIdx = i
		}
	}
	if maxDistSq > tolSq && maxIdx > start && maxIdx < end {
		keep[maxIdx] = true
		douglasPeucker(pts, start, maxIdx, tolSq, keep)
		douglasPeucker(pts, maxIdx, end, tolSq, keep)
	}
}

// ComputeBounds returns [minLon, minLat, maxLon, maxLat] for coords.
func ComputeBounds(coords []catalog.Coordinate) catalog.Bounds {
	if len(coords) == 0 {
		return catalog.Bounds{}
	}
	b := orb.Bound{
		Min: orb.Point{coords[0][0], coords[0][1]},
		Max: orb.Point{coords[0][0], coords[0][1]},
	}
	for _, c := range coords[1:] {
		b = b.Extend(orb.Point{c[0], c[1]})
	}
	return catalog.Bounds{b.Min[0], b.Min[1], b.Max[0], b.Max[1]}
}
