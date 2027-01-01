package export

import (
	"fmt"
	"math"
	"slices"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/enrich"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

var defaultRoadPrefixes = []string{"fm", "rm", "rr", "sh", "tx", "us", "cr", "pr"}

// SearchIndexPayload mirrors dist/search-index.json.
type SearchIndexPayload struct {
	SchemaVersion uint32            `json:"schema_version"`
	Items         []SearchIndexItem `json:"items"`
}

// SearchIndexItem is a single entry in search-index.json.
type SearchIndexItem struct {
	Kind       string `json:"kind"`
	ID         string `json:"id"`
	Title      string `json:"title"`
	Subtitle   string `json:"subtitle"`
	SearchText string `json:"search_text"`
	URL        string `json:"url"`
	PageURL    string `json:"page_url,omitempty"`
}

// ExpandRoadTokens emits compact/stripped variants for state road prefixes,
// including alphanumeric route numbers such as "SR A1A" (Phase 1).
func ExpandRoadTokens(text string, roadPrefixes []string) string {
	prefixes := defaultRoadPrefixes
	if len(roadPrefixes) > 0 {
		prefixes = make([]string, 0, len(roadPrefixes))
		for _, p := range roadPrefixes {
			if low := strings.ToLower(strings.TrimSpace(p)); low != "" {
				prefixes = append(prefixes, low)
			}
		}
	}
	isPrefix := func(tok string) bool {
		return slices.Contains(prefixes, tok)
	}

	rawTokens := strings.FieldsFunc(text, func(r rune) bool {
		return (r < 'a' || r > 'z') && (r < 'A' || r > 'Z') && (r < '0' || r > '9')
	})
	var extras []string
	for i := 0; i < len(rawTokens); i++ {
		low := strings.ToLower(rawTokens[i])
		if isPrefix(low) && i+1 < len(rawTokens) && hasASCIIDigit(rawTokens[i+1]) {
			num := strings.ToLower(rawTokens[i+1])
			extras = append(extras, low+num, num)
			i++
			continue
		}
		for _, p := range prefixes {
			if len(low) > len(p) && strings.HasPrefix(low, p) {
				rest := low[len(p):]
				if hasASCIIDigit(rest) && isAlphaNumLower(rest) {
					extras = append(extras, p+" "+rest, rest)
					break
				}
			}
		}
	}
	return strings.Join(extras, " ")
}

func hasASCIIDigit(s string) bool {
	for i := range len(s) {
		if s[i] >= '0' && s[i] <= '9' {
			return true
		}
	}
	return false
}

func isAlphaNumLower(s string) bool {
	for i := range len(s) {
		c := s[i]
		if (c < 'a' || c > 'z') && (c < '0' || c > '9') {
			return false
		}
	}
	return len(s) > 0
}

// NormalizePlaceTown extracts a town label from an address.
// For Texas (or empty state), keeps Rust parity (e.g. "Fredericksburg");
// for other states, preserves ", ST" when available so homonymous towns stay distinct.
func NormalizePlaceTown(address *string, stateCode string) *string {
	if address == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*address)
	if trimmed == "" {
		return nil
	}
	if strings.HasPrefix(trimmed, "Near ") || strings.HasPrefix(trimmed, "near ") {
		trimmed = strings.TrimSpace(trimmed[5:])
	}
	rawParts := strings.Split(trimmed, ",")
	parts := make([]string, 0, len(rawParts))
	for _, p := range rawParts {
		if t := strings.TrimSpace(p); t != "" {
			parts = append(parts, t)
		}
	}
	if len(parts) == 0 {
		return nil
	}

	var town string
	if len(parts) >= 2 {
		candIdx := 0
		if len(parts) >= 3 {
			candIdx = len(parts) - 2
		}
		cand := dropZipTail(parts[candIdx])
		if cand != "" && !startsWithDigit(cand) && !isTwoLetterUpper(cand) {
			town = cand
		} else if !startsWithDigit(parts[0]) {
			town = dropZipTail(parts[0])
		}
	}
	if town == "" {
		base := dropZipTail(parts[0])
		base = strings.TrimSpace(strings.TrimSuffix(base, " TX"))
		town = base
	}
	if town == "" {
		return nil
	}

	st := strings.ToLower(strings.TrimSpace(stateCode))
	if st != "" && st != "tx" && !strings.Contains(town, ",") {
		town = town + ", " + strings.ToUpper(st)
	}
	return new(town)
}

func dropZipTail(s string) string {
	fields := strings.Fields(s)
	kept := make([]string, 0, len(fields))
	for _, f := range fields {
		if len(f) == 5 && isAllDigits(f) {
			break
		}
		kept = append(kept, f)
	}
	return strings.TrimSpace(strings.Join(kept, " "))
}

func isAllDigits(s string) bool {
	for i := range len(s) {
		if s[i] < '0' || s[i] > '9' {
			return false
		}
	}
	return len(s) > 0
}

func startsWithDigit(s string) bool {
	return len(s) > 0 && s[0] >= '0' && s[0] <= '9'
}

func isTwoLetterUpper(s string) bool {
	return len(s) == 2 && s[0] >= 'A' && s[0] <= 'Z' && s[1] >= 'A' && s[1] <= 'Z'
}

// DeriveSurfaceKind determines paved vs dirt surface classification for a route summary.
func DeriveSurfaceKind(explicit *model.RouteSurfaceKind, category string, distanceMi, unpavedMi float64) model.RouteSurfaceKind {
	if explicit != nil {
		return *explicit
	}
	if strings.Contains(strings.ToLower(category), "dirt") {
		return model.RouteSurfaceDirt
	}
	if distanceMi > 0 && unpavedMi/distanceMi >= 0.25 {
		return model.RouteSurfaceDirt
	}
	return model.RouteSurfacePaved
}

// EstimateRideTimeMin estimates ride time rounded to 5 minutes (minimum 15 minutes).
func EstimateRideTimeMin(distanceMi float64, curv *model.RouteCurviness, surface model.RouteSurfaceKind) *uint32 {
	if distanceMi <= 0 {
		return nil
	}
	avgMPH := 42.0
	if surface == model.RouteSurfaceDirt {
		avgMPH = 28.0
	} else if curv != nil {
		switch curv.Level {
		case model.CurvinessTechnical:
			avgMPH = 36.0
		case model.CurvinessTwisty:
			avgMPH = 40.0
		case model.CurvinessFlowing:
			avgMPH = 45.0
		case model.CurvinessCruising:
			avgMPH = 50.0
		}
	}
	mins := (distanceMi / avgMPH) * 60.0
	rounded := math.Round(mins/5.0) * 5.0
	if rounded < 15 {
		rounded = 15
	}
	return new(uint32(rounded))
}

func objectKindOrder(k model.ObjectKind) int {
	switch k {
	case model.ObjectKindRoute:
		return 0
	case model.ObjectKindRoad:
		return 1
	case model.ObjectKindPlace:
		return 2
	default:
		return 3
	}
}

func kindPlural(k model.ObjectKind) string {
	switch k {
	case model.ObjectKindRoute:
		return "routes"
	case model.ObjectKindRoad:
		return "roads"
	case model.ObjectKindPlace:
		return "places"
	default:
		return string(k) + "s"
	}
}

// BuildCatalogIndex constructs catalog-index.json from the loaded catalog, metrics, and state registry.
func BuildCatalogIndex(catalog *model.Catalog, metrics model.RouteMetricsFile, registry *model.StateRegistry) model.CatalogIndex {
	summaries := make([]model.CatalogSummary, 0, len(catalog.Objects))
	for i := range catalog.Objects {
		obj := &catalog.Objects[i]
		plural := kindPlural(obj.Key.Kind)
		st := obj.PrimaryState()
		var prefixes []string
		if registry != nil {
			if cfg, ok := registry.ByCode(st); ok {
				prefixes = cfg.RoadPrefixes
			}
		}

		var bounds model.Bounds
		var point *model.Coordinate
		if obj.Place != nil {
			pt := obj.Place.Coordinates
			point = &pt
			bounds = model.Bounds{pt[0], pt[1], pt[0], pt[1]}
		} else {
			bounds = ComputeBounds(obj.Geometry)
		}

		searchParts := []string{obj.Title, obj.Summary, strings.Join(obj.Tags, " ")}
		if obj.Route != nil && obj.Route.Via != "" {
			searchParts = append(searchParts, obj.Route.Via)
		}
		if obj.Place != nil && obj.Place.Address != nil {
			searchParts = append(searchParts, *obj.Place.Address)
		}
		baseSearch := strings.ToLower(strings.Join(searchParts, " "))
		if extra := ExpandRoadTokens(baseSearch, prefixes); extra != "" {
			baseSearch += " " + extra
		}

		tags := obj.Tags
		if tags == nil {
			tags = []string{}
		}
		s := model.CatalogSummary{
			Key:        obj.Key,
			Title:      obj.Title,
			Summary:    obj.Summary,
			Tags:       tags,
			SearchText: baseSearch,
			Bounds:     bounds,
			Point:      point,
			States:     obj.States,
			State:      st,
			Region:     obj.Region,
			PageURL:    fmt.Sprintf("/%s/%s/", plural, obj.Key.ID),
			DetailURL:  fmt.Sprintf("/data/%s/%s.json", plural, obj.Key.ID),
		}

		switch obj.Key.Kind {
		case model.ObjectKindRoute:
			s.OverviewURL = new(fmt.Sprintf("/data/overview/routes/%s.geojson", obj.Key.ID))
			s.GeometryURL = new(fmt.Sprintf("/data/geometry/routes/%s.geojson", obj.Key.ID))
			if obj.Route != nil {
				s.Category = new(obj.Route.Category)
				s.Color = new(obj.Route.Color)
				s.DistanceMi = new(obj.Route.DistanceMi)
				s.RouteType = new(obj.Route.RouteType)
				s.Curviness = enrich.ComputeRouteCurviness(obj.Geometry, obj.Route.DistanceMi)

				unpavedMi := 0.0
				if entry, ok := metrics.Routes[obj.Key.ID]; ok {
					if entry.Elevation != nil {
						s.Elevation = new(entry.Elevation.Summary())
					}
					s.Safety = entry.SafetySummary()
					if entry.Surface != nil {
						unpavedMi = entry.Surface.UnpavedMi
					}
				}
				surf := DeriveSurfaceKind(obj.Route.Surface, obj.Route.Category, obj.Route.DistanceMi, unpavedMi)
				s.SurfaceKind = new(surf)
				s.EstimatedRideTimeMin = EstimateRideTimeMin(obj.Route.DistanceMi, s.Curviness, surf)

				for _, j := range obj.Route.NavigationJunctions {
					if j.Coordinates != nil && strings.TrimSpace(j.Label) != "" {
						s.StartLabel = new(strings.TrimSpace(j.Label))
						break
					}
				}
				if s.StartLabel == nil && len(obj.Route.Waypoints) > 0 && strings.TrimSpace(obj.Route.Waypoints[0]) != "" {
					s.StartLabel = new(strings.TrimSpace(obj.Route.Waypoints[0]))
				}
			}
		case model.ObjectKindRoad:
			s.OverviewURL = new(fmt.Sprintf("/data/overview/roads/%s.geojson", obj.Key.ID))
			s.GeometryURL = new(fmt.Sprintf("/data/geometry/roads/%s.geojson", obj.Key.ID))
		case model.ObjectKindPlace:
			if obj.Place != nil {
				s.PlaceCategory = new(obj.Place.PlaceCategory)
				s.Address = obj.Place.Address
				s.Town = NormalizePlaceTown(obj.Place.Address, st)
			}
		}

		summaries = append(summaries, s)
	}

	slices.SortFunc(summaries, func(a, b model.CatalogSummary) int {
		if oa, ob := objectKindOrder(a.Key.Kind), objectKindOrder(b.Key.Kind); oa != ob {
			return oa - ob
		}
		return strings.Compare(a.Key.ID, b.Key.ID)
	})
	return model.CatalogIndex{
		SchemaVersion: 1,
		Objects:       summaries,
	}
}

// BuildSearchIndex constructs search-index.json from catalog index, advisories, and visible blog posts.
func BuildSearchIndex(idx model.CatalogIndex, advisories []model.ResolvedRoadAdvisory, posts []model.BlogPost, registry *model.StateRegistry) SearchIndexPayload {
	items := make([]SearchIndexItem, 0, len(idx.Objects)+len(advisories)+len(posts))
	for _, s := range idx.Objects {
		switch s.Key.Kind {
		case model.ObjectKindRoute:
			dist := 0.0
			if s.DistanceMi != nil {
				dist = *s.DistanceMi
			}
			cat := ""
			if s.Category != nil {
				cat = *s.Category
			}
			items = append(items, SearchIndexItem{
				Kind:       "route",
				ID:         s.Key.ID,
				Title:      stripMarkdownStars(s.Title),
				Subtitle:   fmt.Sprintf("%.1f mi · %s", dist, cat),
				SearchText: s.SearchText,
				URL:        fmt.Sprintf("/map/?kind=route&id=%s", s.Key.ID),
				PageURL:    s.PageURL,
			})
		case model.ObjectKindPlace:
			catLabel := placeCatLabel(s.PlaceCategory)
			sub := catLabel
			if s.Town != nil && *s.Town != "" {
				sub = *s.Town + " · " + catLabel
			}
			items = append(items, SearchIndexItem{
				Kind:       "place",
				ID:         s.Key.ID,
				Title:      stripMarkdownStars(s.Title),
				Subtitle:   sub,
				SearchText: s.SearchText,
				URL:        fmt.Sprintf("/map/?kind=place&id=%s", s.Key.ID),
				PageURL:    s.PageURL,
			})
		}
	}

	sortedAdv := slices.Clone(advisories)
	slices.SortFunc(sortedAdv, func(a, b model.ResolvedRoadAdvisory) int {
		return strings.Compare(a.ID, b.ID)
	})
	for i, adv := range sortedAdv {
		kindText := "Road work"
		if adv.Kind == "Z" {
			kindText = "Closed"
		} else if adv.Seal {
			kindText = "Chip seal"
		}
		sub := kindText
		if strings.TrimSpace(adv.From) != "" {
			sub += " · " + strings.TrimSpace(adv.From)
			if strings.TrimSpace(adv.To) != "" {
				sub += " → " + strings.TrimSpace(adv.To)
			}
		}
		raw := strings.TrimSpace(strings.Join([]string{adv.Road, adv.From, adv.To, adv.Desc}, " "))
		var prefixes []string
		if registry != nil {
			if cfg, ok := registry.ByCode(adv.State); ok {
				prefixes = cfg.RoadPrefixes
			}
		}
		searchText := strings.ToLower(raw)
		if extra := ExpandRoadTokens(raw, prefixes); extra != "" {
			searchText += " " + extra
		}
		alertURL := "/map/?tab=alerts"
		if adv.Lat != nil && adv.Lon != nil {
			alertURL = fmt.Sprintf("/map/?tab=alerts&lat=%.4f&lng=%.4f&z=12", *adv.Lat, *adv.Lon)
		}
		items = append(items, SearchIndexItem{
			Kind:       "alert",
			ID:         fmt.Sprintf("advisory-%d", i),
			Title:      adv.Road,
			Subtitle:   sub,
			SearchText: searchText,
			URL:        alertURL,
			PageURL:    "/alerts/",
		})
	}

	for _, p := range posts {
		searchText := strings.ToLower(strings.TrimSpace(p.Title + " " + p.Summary + " " + strings.Join(p.Tags, " ")))
		items = append(items, SearchIndexItem{
			Kind:       "post",
			ID:         p.ID,
			Title:      p.Title,
			Subtitle:   fmt.Sprintf("%s · %s", p.Kind.Label(), humanDateShort(p.PublishedOn)),
			SearchText: searchText,
			URL:        fmt.Sprintf("/blog/%s/", p.ID),
			PageURL:    fmt.Sprintf("/blog/%s/", p.ID),
		})
	}

	return SearchIndexPayload{SchemaVersion: 1, Items: items}
}

func stripMarkdownStars(s string) string {
	cleaned := strings.ReplaceAll(s, "*", "")
	return strings.Join(strings.Fields(cleaned), " ")
}

func placeCatLabel(cat *model.PlaceCategory) string {
	if cat == nil {
		return "Other"
	}
	switch *cat {
	case model.PlaceCategoryViewpoint:
		return "Viewpoint"
	case model.PlaceCategoryFood:
		return "Food & Drink"
	case model.PlaceCategoryLandmark:
		return "Landmark"
	case model.PlaceCategoryStop:
		return "Stop"
	case model.PlaceCategoryNature:
		return "Nature"
	case model.PlaceCategoryHistory:
		return "History"
	case model.PlaceCategoryFilm:
		return "Film Locations"
	default:
		return "Other"
	}
}

func humanDateShort(iso string) string {
	parts := strings.Split(strings.TrimSpace(iso), "-")
	if len(parts) != 3 {
		return iso
	}
	months := [...]string{
		"January", "February", "March", "April", "May", "June",
		"July", "August", "September", "October", "November", "December",
	}
	var m, d int
	if _, err := fmt.Sscanf(parts[1], "%d", &m); err != nil || m < 1 || m > 12 {
		return iso
	}
	if _, err := fmt.Sscanf(parts[2], "%d", &d); err != nil || d < 1 || d > 31 {
		return iso
	}
	return fmt.Sprintf("%s %d, %s", months[m-1], d, parts[0])
}
