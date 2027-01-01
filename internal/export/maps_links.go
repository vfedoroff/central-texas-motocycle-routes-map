package export

import (
	"fmt"
	"net/url"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const maxMapsURLLength = 2048

// NavigationLinksForObject generates Google Maps navigation links matching maps_links.rs.
func NavigationLinksForObject(obj *catalog.Object) []catalog.NavigationLink {
	if obj == nil {
		return []catalog.NavigationLink{}
	}
	switch obj.Key.Kind {
	case catalog.ObjectKindPlace:
		if obj.Place == nil {
			return []catalog.NavigationLink{}
		}
		dest := fmt.Sprintf("%g,%g", obj.Place.Coordinates[1], obj.Place.Coordinates[0])
		u := fmt.Sprintf("https://www.google.com/maps/dir/?api=1&destination=%s&travelmode=driving", url.QueryEscape(dest))
		if obj.Place.GooglePlaceID != nil && strings.TrimSpace(*obj.Place.GooglePlaceID) != "" {
			u += "&destination_place_id=" + url.QueryEscape(strings.TrimSpace(*obj.Place.GooglePlaceID))
		}
		if len(u) > maxMapsURLLength {
			return []catalog.NavigationLink{}
		}
		return []catalog.NavigationLink{{
			Label: "Directions to " + obj.Title,
			URL:   u,
			Mode:  catalog.NavigationModeDestination,
		}}

	case catalog.ObjectKindRoad:
		if len(obj.Geometry) == 0 {
			return []catalog.NavigationLink{}
		}
		c := obj.Geometry[0]
		dest := fmt.Sprintf("%g,%g", c[1], c[0])
		u := fmt.Sprintf("https://www.google.com/maps/dir/?api=1&destination=%s&travelmode=driving", url.QueryEscape(dest))
		if len(u) > maxMapsURLLength {
			return []catalog.NavigationLink{}
		}
		return []catalog.NavigationLink{{
			Label: "Directions to start of " + obj.Title,
			URL:   u,
			Mode:  catalog.NavigationModeStart,
		}}

	case catalog.ObjectKindRoute:
		for _, src := range obj.Sources {
			parsed, err := url.Parse(strings.TrimSpace(src.URL))
			if err != nil {
				continue
			}
			host := strings.ToLower(parsed.Hostname())
			if parsed.Scheme == "https" && (host == "www.google.com" || host == "google.com") &&
				strings.HasPrefix(parsed.Path, "/maps/dir/") && len(src.URL) <= maxMapsURLLength {
				return []catalog.NavigationLink{{
					Label: "Open ride in Google Maps",
					URL:   strings.TrimSpace(src.URL),
					Mode:  catalog.NavigationModeStage,
				}}
			}
		}

		var pts []catalog.Coordinate
		if obj.Route != nil {
			for _, j := range obj.Route.NavigationJunctions {
				if j.Coordinates != nil {
					pts = append(pts, *j.Coordinates)
				}
			}
		}
		if len(pts) < 2 {
			pts = simplifyNavigationPoints(obj.Geometry, 0.005*0.005)
		}
		if len(pts) < 2 {
			return []catalog.NavigationLink{}
		}

		// Downsample to at most 5 evenly-spaced points for the primary route link.
		if len(pts) > 5 {
			sampled := make([]catalog.Coordinate, 5)
			for i := range 5 {
				sampled[i] = pts[(i*(len(pts)-1))/4]
			}
			pts = sampled
		}
		links := buildStageLinks(pts)
		if len(links) > 0 {
			links[0].Label = "Open ride in Google Maps"
		}
		return links
	}
	return []catalog.NavigationLink{}
}

func buildStageLinks(pts []catalog.Coordinate) []catalog.NavigationLink {
	if len(pts) < 2 {
		return []catalog.NavigationLink{}
	}
	var links []catalog.NavigationLink
	stage := 1
	for start := 0; start < len(pts)-1; start += 4 {
		end := min(start+4, len(pts)-1)
		orig := pts[start]
		dest := pts[end]
		u := fmt.Sprintf("https://www.google.com/maps/dir/?api=1&origin=%s&destination=%s&travelmode=driving",
			url.QueryEscape(fmt.Sprintf("%g,%g", orig[1], orig[0])),
			url.QueryEscape(fmt.Sprintf("%g,%g", dest[1], dest[0])),
		)
		if end-start > 1 {
			wps := make([]string, 0, end-start-1)
			for i := start + 1; i < end; i++ {
				wps = append(wps, fmt.Sprintf("%g,%g", pts[i][1], pts[i][0]))
			}
			u += "&waypoints=" + url.QueryEscape(strings.Join(wps, "|"))
		}
		if len(u) <= maxMapsURLLength {
			links = append(links, catalog.NavigationLink{
				Label: fmt.Sprintf("Stage %d", stage),
				URL:   u,
				Mode:  catalog.NavigationModeStage,
			})
			stage++
		}
	}
	return links
}

func simplifyNavigationPoints(coords []catalog.Coordinate, tolSq float64) []catalog.Coordinate {
	if len(coords) <= 2 {
		out := make([]catalog.Coordinate, len(coords))
		copy(out, coords)
		return out
	}
	keep := make([]bool, len(coords))
	keep[0] = true
	keep[len(coords)-1] = true
	dpDegree(coords, 0, len(coords)-1, tolSq, keep)
	out := make([]catalog.Coordinate, 0, len(coords))
	for i, c := range coords {
		if keep[i] {
			out = append(out, c)
		}
	}
	return out
}

func dpDegree(pts []catalog.Coordinate, start, end int, tolSq float64, keep []bool) {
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
			dx, dy := pts[i][0]-(ax+t*abx), pts[i][1]-(ay+t*aby)
			d2 = dx*dx + dy*dy
		}
		if d2 > maxDistSq {
			maxDistSq = d2
			maxIdx = i
		}
	}
	if maxDistSq > tolSq && maxIdx > start && maxIdx < end {
		keep[maxIdx] = true
		dpDegree(pts, start, maxIdx, tolSq, keep)
		dpDegree(pts, maxIdx, end, tolSq, keep)
	}
}
