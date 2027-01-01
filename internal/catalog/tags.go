package catalog

import (
	"slices"
	"strings"
)

// TagDef describes a canonical coarse tag used for filtering, badges, and map styling.
type TagDef struct {
	ID    string
	Label string
	Color string
}

// RouteTags defines the canonical coarse route tags in display order.
var RouteTags = []TagDef{
	{ID: "paved", Label: "Paved", Color: "#1e3a8a"},
	{ID: "dirt", Label: "Dirt", Color: "#92400e"},
}

// PlaceTags defines the canonical coarse place tags in display order.
var PlaceTags = []TagDef{
	{ID: "landmarks", Label: "Landmarks & History", Color: "#7c3aed"},
	{ID: "views", Label: "Views & Nature", Color: "#16a34a"},
	{ID: "stops", Label: "Fuel & Stops", Color: "#d97706"},
	{ID: "food", Label: "Food & Drink", Color: "#ea580c"},
}

func findTag(defs []TagDef, id string) (TagDef, bool) {
	norm := strings.ToLower(strings.TrimSpace(id))
	for _, d := range defs {
		if d.ID == norm {
			return d, true
		}
	}
	return TagDef{}, false
}

// IsCanonicalRouteTag reports whether id is a canonical route surface tag.
func IsCanonicalRouteTag(id string) bool {
	_, ok := findTag(RouteTags, id)
	return ok
}

// IsCanonicalPlaceTag reports whether id is a canonical place tag.
func IsCanonicalPlaceTag(id string) bool {
	_, ok := findTag(PlaceTags, id)
	return ok
}

// RouteCanonicalTags returns the deduplicated canonical route tags present in tags, preserving order.
func RouteCanonicalTags(tags []string) []string {
	var out []string
	for _, raw := range tags {
		id := strings.ToLower(strings.TrimSpace(raw))
		if IsCanonicalRouteTag(id) && !slices.Contains(out, id) {
			out = append(out, id)
		}
	}
	return out
}

// PlaceCanonicalTags returns the deduplicated canonical place tags present in tags, preserving order.
func PlaceCanonicalTags(tags []string) []string {
	var out []string
	for _, raw := range tags {
		id := strings.ToLower(strings.TrimSpace(raw))
		if IsCanonicalPlaceTag(id) && !slices.Contains(out, id) {
			out = append(out, id)
		}
	}
	return out
}

// PrimaryRouteTag returns the primary canonical route tag ("dirt" or "paved").
func PrimaryRouteTag(tags []string) string {
	for _, t := range RouteCanonicalTags(tags) {
		return t
	}
	return "paved"
}

// PrimaryPlaceTag returns the primary canonical place tag, defaulting to "stops".
func PrimaryPlaceTag(tags []string) string {
	for _, t := range PlaceCanonicalTags(tags) {
		return t
	}
	return "stops"
}

// RouteTagLabel returns the display label for a canonical route tag.
func RouteTagLabel(id string) string {
	if d, ok := findTag(RouteTags, id); ok {
		return d.Label
	}
	return strings.TrimSpace(id)
}

// PlaceTagLabel returns the display label for a canonical place tag.
func PlaceTagLabel(id string) string {
	if d, ok := findTag(PlaceTags, id); ok {
		return d.Label
	}
	return strings.TrimSpace(id)
}

// RouteTagColor returns the badge color hex for a canonical route tag.
func RouteTagColor(id string) string {
	if d, ok := findTag(RouteTags, id); ok {
		return d.Color
	}
	return "#1e3a8a"
}

// PlaceTagColor returns the map pin color hex for a canonical place tag.
func PlaceTagColor(id string) string {
	if d, ok := findTag(PlaceTags, id); ok {
		return d.Color
	}
	return "#2563eb"
}

// IsDirtTags reports whether tags marks a route as dirt/unpaved.
func IsDirtTags(tags []string) bool {
	return slices.Contains(RouteCanonicalTags(tags), "dirt")
}

// FormatPlaceTagLabels joins canonical place tag labels with " · ".
func FormatPlaceTagLabels(tags []string) string {
	canon := PlaceCanonicalTags(tags)
	if len(canon) == 0 {
		return ""
	}
	labels := make([]string, 0, len(canon))
	for _, id := range canon {
		labels = append(labels, PlaceTagLabel(id))
	}
	return strings.Join(labels, " · ")
}
