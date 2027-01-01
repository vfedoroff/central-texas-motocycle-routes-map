package catalog

import (
	"fmt"
	"math"
	"path"
	"slices"
	"strings"
)

func haversineM(a, b Coordinate) float64 {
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
	return 2.0 * 6371000.0 * math.Asin(math.Sqrt(h))
}

func initialBearingDeg(a, b Coordinate) float64 {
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

func checkSparseGeometry(coords []Coordinate, file string, key ObjectKey) *Diagnostic {
	if len(coords) < 20 {
		return nil
	}
	segCount := len(coords) - 1
	dists := make([]float64, segCount)
	bearings := make([]*float64, segCount)
	totalM := 0.0

	for i := range segCount {
		d := haversineM(coords[i], coords[i+1])
		totalM += d
		dists[i] = d
		if d > 0.5 {
			b := initialBearingDeg(coords[i], coords[i+1])
			bearings[i] = &b
		}
	}

	sharpLong500m := 0
	for i, d := range dists {
		if d <= 500.0 {
			continue
		}
		turnIn := 0.0
		if i > 0 && bearings[i-1] != nil && bearings[i] != nil {
			turnIn = turnAngleDeg(*bearings[i-1], *bearings[i])
		}
		turnOut := 0.0
		if i+1 < len(bearings) && bearings[i] != nil && bearings[i+1] != nil {
			turnOut = turnAngleDeg(*bearings[i], *bearings[i+1])
		}
		if turnIn > 10.0 || turnOut > 10.0 {
			sharpLong500m++
		}
	}

	avgM := totalM / float64(segCount)
	sharpRatio := float64(sharpLong500m) / float64(segCount)
	if (sharpLong500m >= 15 && sharpRatio >= 0.05) || (totalM > 10000.0 && avgM > 250.0) {
		k := key
		d := diag(
			"sparse_geometry",
			SeverityWarning,
			file,
			&k,
			nil,
			nil,
			fmt.Sprintf(
				"route geometry appears simplified or sparse (%d points, avg %.0f m spacing, %d segments >500 m with >10 deg turn); export full road-node geometry (e.g. OSRM overview=full)",
				len(coords), avgM, sharpLong500m,
			),
		)
		return &d
	}
	return nil
}

func IsValidHTTPURL(raw string) bool {
	trimmed := strings.TrimSpace(raw)
	var rest string
	switch {
	case strings.HasPrefix(trimmed, "https://"):
		rest = strings.TrimPrefix(trimmed, "https://")
	case strings.HasPrefix(trimmed, "http://"):
		rest = strings.TrimPrefix(trimmed, "http://")
	default:
		return false
	}
	host, _, _ := strings.Cut(rest, "/")
	return host != "" && !strings.Contains(host, " ")
}

func HasPathEscape(pathStr string) bool {
	if pathStr == "" || strings.HasPrefix(pathStr, "/") || strings.Contains(pathStr, "\\") {
		return true
	}
	if strings.Contains(pathStr, "..") {
		return true
	}
	for seg := range strings.SplitSeq(pathStr, "/") {
		if seg == "" || seg == "." || seg == ".." {
			return true
		}
	}
	return false
}

func Validate(catalog *Collection) []Diagnostic {
	return ValidateWithOptions(catalog, false)
}

func ValidateWithOptions(catalog *Collection, auditSpurs bool) []Diagnostic {
	var diags []Diagnostic
	knownKeys := make(map[ObjectKey]struct{}, len(catalog.Objects))

	for i := range catalog.Objects {
		obj := &catalog.Objects[i]
		keyCopy := obj.Key
		if _, dup := knownKeys[obj.Key]; dup {
			diags = append(diags, errDiag("duplicate_key", obj.SourcePath, &keyCopy, fmt.Sprintf("duplicate key %s:%s", obj.Key.Kind, obj.Key.ID)))
		} else {
			knownKeys[obj.Key] = struct{}{}
		}

		if obj.SourcePath != "" {
			base := path.Base(strings.ReplaceAll(obj.SourcePath, "\\", "/"))
			stem := strings.TrimSuffix(base, path.Ext(base))
			if stem != obj.Key.ID {
				diags = append(diags, errDiag("filename_id_mismatch", obj.SourcePath, &keyCopy, fmt.Sprintf("filename stem %q does not match id %q", stem, obj.Key.ID)))
			}
		}

		seenTags := make(map[string]struct{}, len(obj.Tags))
		for _, tag := range obj.Tags {
			if _, dup := seenTags[tag]; dup {
				diags = append(diags, errDiag("duplicate_tag", obj.SourcePath, &keyCopy, fmt.Sprintf("duplicate tag %q", tag)))
			}
			seenTags[tag] = struct{}{}
		}

		if obj.AuthorNote != nil && obj.AuthorNote.Recommendation != nil && obj.AuthorNote.VisitStatus != VisitStatusVisited {
			diags = append(diags, errDiag("recommendation_without_visit", obj.SourcePath, &keyCopy, "recommendation requires visit_status to be 'visited'"))
		}

		for _, src := range obj.Sources {
			if !IsValidHTTPURL(src.URL) {
				diags = append(diags, errDiag("invalid_source_url", obj.SourcePath, &keyCopy, fmt.Sprintf("invalid source URL: %q", src.URL)))
			}
		}

		for _, ph := range obj.Photos {
			if HasPathEscape(ph.Path) {
				diags = append(diags, errDiag("path_traversal", obj.SourcePath, &keyCopy, fmt.Sprintf("photo path escapes permitted directory: %q", ph.Path)))
			}
		}

		switch {
		case obj.Place != nil:
			if len(PlaceCanonicalTags(obj.Tags)) == 0 {
				diags = append(diags, errDiag("missing_place_tag", obj.SourcePath, &keyCopy, "place must include at least one canonical tag (landmarks, views, stops, food)"))
			}
			validateCoordinate(obj.Place.Coordinates, obj.SourcePath, keyCopy, &diags)
		case obj.Route != nil:
			if len(RouteCanonicalTags(obj.Tags)) == 0 {
				diags = append(diags, errDiag("missing_route_tag", obj.SourcePath, &keyCopy, "route must include at least one canonical tag (paved, dirt)"))
			}
			if HasPathEscape(obj.Route.GeometryPath) {
				diags = append(diags, errDiag("path_traversal", obj.SourcePath, &keyCopy, fmt.Sprintf("geometry path escapes permitted directory: %q", obj.Route.GeometryPath)))
			}
			if obj.Geometry != nil {
				coords := obj.Geometry
				if len(coords) < 2 {
					diags = append(diags, errDiag("invalid_geometry", obj.SourcePath, &keyCopy, "route geometry must contain at least 2 coordinates"))
				} else {
					for _, c := range coords {
						validateCoordinate(c, obj.SourcePath, keyCopy, &diags)
					}
					if obj.Route.RouteType == RouteTypeLoop && coords[0] != coords[len(coords)-1] {
						cr := [2]int{0, len(coords) - 1}
						diags = append(diags, diag("loop_not_closed", SeverityError, obj.SourcePath, &keyCopy, &cr, nil,
							fmt.Sprintf("loop route first coordinate %v does not match last coordinate %v", coords[0], coords[len(coords)-1])))
					}
					if warn := checkSparseGeometry(coords, obj.SourcePath, keyCopy); warn != nil {
						diags = append(diags, *warn)
					}
					if auditSpurs {
						for _, spur := range DetectSpurs(coords) {
							cr := [2]int{spur.StartIndex, spur.EndIndex}
							diags = append(diags, errDiag("spur_detected", obj.SourcePath, &keyCopy,
								fmt.Sprintf("detected spur from index %d to %d (length %.1fm, gap %.1fm)", spur.StartIndex, spur.EndIndex, spur.LengthM, spur.GapM)))
							diags[len(diags)-1].CoordinateRange = &cr
						}
					}
				}
			}
		case obj.Road != nil:
			if HasPathEscape(obj.Road.GeometryPath) {
				diags = append(diags, errDiag("path_traversal", obj.SourcePath, &keyCopy, fmt.Sprintf("geometry path escapes permitted directory: %q", obj.Road.GeometryPath)))
			}
			for _, src := range obj.Road.SurfaceEvidence {
				if !IsValidHTTPURL(src.URL) {
					diags = append(diags, errDiag("invalid_source_url", obj.SourcePath, &keyCopy, fmt.Sprintf("invalid surface evidence URL: %q", src.URL)))
				}
			}
		}
	}

	// Second pass: cross-object relational checks.
	for i := range catalog.Objects {
		obj := &catalog.Objects[i]
		keyCopy := obj.Key
		for _, rel := range obj.Related {
			if _, ok := knownKeys[rel]; !ok {
				diags = append(diags, errDiag("broken_relation", obj.SourcePath, &keyCopy, fmt.Sprintf("related object %s:%s does not exist", rel.Kind, rel.ID)))
			}
		}
		if obj.Route != nil {
			for _, stop := range obj.Route.Stops {
				placeKey := ObjectKey{Kind: ObjectKindPlace, ID: stop.PlaceID}
				if _, ok := knownKeys[placeKey]; !ok {
					diags = append(diags, errDiag("invalid_stop_target", obj.SourcePath, &keyCopy, fmt.Sprintf("stop place_id %q not found in places", stop.PlaceID)))
				}
			}
		}
	}

	slices.SortFunc(diags, func(a, b Diagnostic) int {
		return strings.Compare(formatDiagSortKey(a), formatDiagSortKey(b))
	})
	return diags
}

func validateCoordinate(coord Coordinate, file string, key ObjectKey, diags *[]Diagnostic) {
	lon, lat := coord[0], coord[1]
	if math.IsNaN(lon) || math.IsNaN(lat) || math.IsInf(lon, 0) || math.IsInf(lat, 0) ||
		lon < -180.0 || lon > 180.0 || lat < -90.0 || lat > 90.0 {
		k := key
		*diags = append(*diags, errDiag("invalid_coordinate", file, &k, fmt.Sprintf("coordinate [%v, %v] is invalid or out of range", lon, lat)))
	}
}
