// Package scaffold creates starter files for routes, places, posts, advisories, and states.
package scaffold

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

// Report summarizes files created (or planned under DryRun) by scaffold operations.
type Report struct {
	Kind         string   `json:"kind"`
	ID           string   `json:"id"`
	DryRun       bool     `json:"dry_run"`
	CreatedFiles []string `json:"created_files"`
	NextSteps    []string `json:"next_steps"`
}

// RouteOptions configures CreateRoute.
type RouteOptions struct {
	Root      string
	State     string
	ID        string
	Title     string
	Tags      []string
	RouteType string // "loop" or "corridor"
	Date      string
	DryRun    bool
}

// PlaceOptions configures CreatePlace.
type PlaceOptions struct {
	Root   string
	State  string
	ID     string
	Title  string
	Lat    float64
	Lon    float64
	Tags   []string
	Date   string
	DryRun bool
}

// PostOptions configures CreatePost.
type PostOptions struct {
	Root   string
	Slug   string
	Title  string
	Kind   string // "story" or "announcement"
	Draft  bool
	Date   string
	DryRun bool
}

// AdvisoryOptions configures CreateAdvisory.
type AdvisoryOptions struct {
	Root         string
	State        string
	ID           string
	Road         string
	Kind         string // "Z" or "C"
	ValidForDays uint32
	Date         string
	DryRun       bool
}

// StateOptions configures CreateState (Phase 1).
type StateOptions struct {
	Root     string
	Code     string
	Name     string
	Slug     string
	Timezone string
	DryRun   bool
}

// IsValidKebabID enforces 1..=120 lowercase [a-z0-9-] with no leading/trailing '-' or '--'.
func IsValidKebabID(id string) bool {
	if len(id) == 0 || len(id) > 120 {
		return false
	}
	if id[0] == '-' || id[len(id)-1] == '-' || strings.Contains(id, "--") {
		return false
	}
	for i := range len(id) {
		c := id[i]
		if (c < 'a' || c > 'z') && (c < '0' || c > '9') && c != '-' {
			return false
		}
	}
	return true
}

func resolveDate(date string) (string, error) {
	if strings.TrimSpace(date) == "" {
		return catalog.CurrentUTCDateOnly(), nil
	}
	if _, ok := catalog.ParseDateOnly(date); !ok {
		return "", fmt.Errorf("invalid date %q (expected YYYY-MM-DD)", date)
	}
	return strings.TrimSpace(date), nil
}

func stateContentDir(root, state string) string {
	st := strings.ToLower(strings.TrimSpace(state))
	if st != "" {
		return filepath.Join(root, "content", "states", st)
	}
	txDir := filepath.Join(root, "content", "states", "tx")
	if _, err := os.Stat(txDir); err == nil {
		return txDir
	}
	if entries, err := os.ReadDir(filepath.Join(root, "content", "states")); err == nil {
		for _, e := range entries {
			if e.IsDir() {
				return filepath.Join(root, "content", "states", e.Name())
			}
		}
	}
	return txDir
}

func writeExclusive(path string, data []byte, dryRun bool) error {
	if dryRun {
		if _, err := os.Stat(path); err == nil {
			return fmt.Errorf("file already exists: %s", path)
		}
		return nil
	}
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		return err
	}
	f, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o644)
	if err != nil {
		return err
	}
	if _, err := f.Write(data); err != nil {
		_ = f.Close()
		return err
	}
	return f.Close()
}

// CreateRoute scaffolds a new route JSON metadata file and starter GeoJSON geometry.
func CreateRoute(opts RouteOptions) (Report, error) {
	if !IsValidKebabID(opts.ID) {
		return Report{}, fmt.Errorf("invalid route id %q (use lowercase kebab-case)", opts.ID)
	}
	if strings.TrimSpace(opts.Title) == "" {
		return Report{}, fmt.Errorf("route title is required")
	}
	date, err := resolveDate(opts.Date)
	if err != nil {
		return Report{}, err
	}
	tags := make([]string, 0, len(opts.Tags))
	for _, t := range opts.Tags {
		if norm := strings.ToLower(strings.TrimSpace(t)); norm != "" {
			tags = append(tags, norm)
		}
	}
	if len(tags) == 0 {
		tags = []string{"paved"}
	}
	rtype := strings.ToLower(strings.TrimSpace(opts.RouteType))
	if rtype == "" {
		rtype = "loop"
	}
	if rtype != "loop" && rtype != "corridor" {
		return Report{}, fmt.Errorf("invalid route type %q (expected loop or corridor)", rtype)
	}

	baseDir := stateContentDir(opts.Root, opts.State)
	routeRel := filepath.Join("routes", opts.ID+".json")
	geomRel := filepath.Join("geometry", "routes", opts.ID+".geojson")
	routePath := filepath.Join(baseDir, routeRel)
	geomPath := filepath.Join(baseDir, geomRel)

	geomRelForJSON, err := filepath.Rel(opts.Root, geomPath)
	if err != nil {
		geomRelForJSON = filepath.ToSlash(filepath.Join("content", geomRel))
	}
	meta := map[string]any{
		"schema_version":       1,
		"id":                   opts.ID,
		"title":                strings.TrimSpace(opts.Title),
		"summary":              "TODO: one short factual sentence describing this route.",
		"body_markdown":        "",
		"color":                "#377eb8",
		"distance_mi":          10.0,
		"route_type":           rtype,
		"waypoints":            []string{"Start", "Finish"},
		"via":                  "TODO: main roads",
		"geometry_path":        filepath.ToSlash(geomRelForJSON),
		"tags":                 tags,
		"sources":              []map[string]string{{"title": "TODO source", "url": "https://www.openstreetmap.org/", "accessed_on": date}},
		"photos":               []any{},
		"related":              []any{},
		"navigation_junctions": []any{},
		"stops":                []any{},
		"updated_on":           date,
	}
	coords := [][]float64{{-98.0, 30.25}, {-98.1, 30.3}}
	if rtype == "loop" {
		coords = [][]float64{{-98.0, 30.25}, {-98.05, 30.3}, {-98.0, 30.25}}
	}
	geo := map[string]any{
		"type":       "Feature",
		"properties": map[string]any{},
		"geometry": map[string]any{
			"type":        "LineString",
			"coordinates": coords,
		},
	}

	metaBytes, err := json.MarshalIndent(meta, "", "  ")
	if err != nil {
		return Report{}, err
	}
	metaBytes = append(metaBytes, '\n')
	geoBytes, err := json.MarshalIndent(geo, "", "  ")
	if err != nil {
		return Report{}, err
	}
	geoBytes = append(geoBytes, '\n')

	if err := writeExclusive(routePath, metaBytes, opts.DryRun); err != nil {
		return Report{}, err
	}
	if err := writeExclusive(geomPath, geoBytes, opts.DryRun); err != nil {
		return Report{}, err
	}
	return Report{
		Kind:         "route",
		ID:           opts.ID,
		DryRun:       opts.DryRun,
		CreatedFiles: []string{routePath, geomPath},
		NextSteps:    []string{"Replace placeholder geometry and summary", "Run `atlas validate`"},
	}, nil
}

// CreatePlace scaffolds a new place JSON record.
func CreatePlace(opts PlaceOptions) (Report, error) {
	if !IsValidKebabID(opts.ID) {
		return Report{}, fmt.Errorf("invalid place id %q (use lowercase kebab-case)", opts.ID)
	}
	if strings.TrimSpace(opts.Title) == "" {
		return Report{}, fmt.Errorf("place title is required")
	}
	if math.IsNaN(opts.Lat) || math.IsInf(opts.Lat, 0) || opts.Lat < -90 || opts.Lat > 90 {
		return Report{}, fmt.Errorf("invalid latitude %v (expected -90..90)", opts.Lat)
	}
	if math.IsNaN(opts.Lon) || math.IsInf(opts.Lon, 0) || opts.Lon < -180 || opts.Lon > 180 {
		return Report{}, fmt.Errorf("invalid longitude %v (expected -180..180)", opts.Lon)
	}
	date, err := resolveDate(opts.Date)
	if err != nil {
		return Report{}, err
	}
	tags := make([]string, 0, len(opts.Tags))
	for _, t := range opts.Tags {
		if norm := strings.ToLower(strings.TrimSpace(t)); norm != "" {
			tags = append(tags, norm)
		}
	}
	if len(tags) == 0 {
		tags = []string{"stops"}
	}
	baseDir := stateContentDir(opts.Root, opts.State)
	placePath := filepath.Join(baseDir, "places", opts.ID+".json")
	data := map[string]any{
		"schema_version":  1,
		"id":              opts.ID,
		"title":           strings.TrimSpace(opts.Title),
		"summary":         "TODO: one short factual sentence describing this place.",
		"body_markdown":   "",
		"coordinates":     []float64{opts.Lon, opts.Lat},
		"address":         nil,
		"google_place_id": nil,
		"tags":            tags,
		"sources":         []map[string]string{{"title": "TODO source", "url": "https://www.openstreetmap.org/", "accessed_on": date}},
		"photos":          []any{},
		"related":         []any{},
		"updated_on":      date,
	}
	raw, err := json.MarshalIndent(data, "", "  ")
	if err != nil {
		return Report{}, err
	}
	raw = append(raw, '\n')
	if err := writeExclusive(placePath, raw, opts.DryRun); err != nil {
		return Report{}, err
	}
	return Report{
		Kind:         "place",
		ID:           opts.ID,
		DryRun:       opts.DryRun,
		CreatedFiles: []string{placePath},
		NextSteps:    []string{"Add address and factual sources", "Run `atlas validate`"},
	}, nil
}

// CreatePost scaffolds a new Markdown blog post with YAML frontmatter.
func CreatePost(opts PostOptions) (Report, error) {
	if !IsValidKebabID(opts.Slug) {
		return Report{}, fmt.Errorf("invalid post slug %q (use lowercase kebab-case)", opts.Slug)
	}
	if strings.TrimSpace(opts.Title) == "" {
		return Report{}, fmt.Errorf("post title is required")
	}
	date, err := resolveDate(opts.Date)
	if err != nil {
		return Report{}, err
	}
	kind := strings.ToLower(strings.TrimSpace(opts.Kind))
	if kind == "" {
		kind = "story"
	}
	if kind != "story" && kind != "announcement" {
		return Report{}, fmt.Errorf("invalid post kind %q (expected story or announcement)", kind)
	}
	id := date + "-" + opts.Slug
	escapedTitle := strings.ReplaceAll(strings.ReplaceAll(strings.TrimSpace(opts.Title), `\`, `\\`), `"`, `\"`)
	md := fmt.Sprintf("---\nschema_version: 1\nid: %s\nkind: %s\ntitle: \"%s\"\nsummary: \"TODO: one short sentence.\"\npublished_on: %s\npinned: false\ndraft: %t\nrelated_routes: []\nrelated_places: []\ntags:\n  - %s\n---\n\nWrite your post here.\n",
		id, kind, escapedTitle, date, opts.Draft, kind)
	postPath := filepath.Join(opts.Root, "content", "posts", id+".md")
	if err := writeExclusive(postPath, []byte(md), opts.DryRun); err != nil {
		return Report{}, err
	}
	return Report{
		Kind:         "post",
		ID:           id,
		DryRun:       opts.DryRun,
		CreatedFiles: []string{postPath},
		NextSteps:    []string{"Edit the summary and body markdown", "Run `atlas validate`"},
	}, nil
}

// CreateAdvisory appends a curated road advisory atomically to road-advisories.json.
func CreateAdvisory(opts AdvisoryOptions) (Report, error) {
	if !IsValidKebabID(opts.ID) {
		return Report{}, fmt.Errorf("invalid advisory id %q (use lowercase kebab-case)", opts.ID)
	}
	if strings.TrimSpace(opts.Road) == "" {
		return Report{}, fmt.Errorf("advisory road is required")
	}
	date, err := resolveDate(opts.Date)
	if err != nil {
		return Report{}, err
	}
	kind := strings.ToUpper(strings.TrimSpace(opts.Kind))
	if kind == "" {
		kind = "C"
	}
	if kind != "Z" && kind != "C" {
		return Report{}, fmt.Errorf("invalid advisory kind %q (expected Z or C)", kind)
	}
	days := opts.ValidForDays
	if days == 0 {
		days = 30
	}
	if days > catalog.MaxValidityDays {
		return Report{}, fmt.Errorf("valid-for-days must be 1..=%d", catalog.MaxValidityDays)
	}

	baseDir := stateContentDir(opts.Root, opts.State)
	advPath := filepath.Join(baseDir, "road-advisories.json")
	file := catalog.RoadAdvisoriesFile{SchemaVersion: 1, Advisories: []catalog.RoadAdvisoryInput{}}
	if raw, err := os.ReadFile(advPath); err == nil {
		if err := json.Unmarshal(raw, &file); err != nil {
			return Report{}, fmt.Errorf("parse %s: %w", advPath, err)
		}
	}
	for _, existing := range file.Advisories {
		if existing.ID == opts.ID {
			return Report{}, fmt.Errorf("advisory id %q already exists in %s", opts.ID, advPath)
		}
	}
	file.Advisories = append(file.Advisories, catalog.RoadAdvisoryInput{
		ID:           opts.ID,
		Road:         strings.TrimSpace(opts.Road),
		Kind:         kind,
		Seal:         false,
		From:         "",
		To:           "",
		Desc:         "TODO: factual closure or work description.",
		Detour:       false,
		RouteIDs:     []string{},
		SourceLabel:  "TODO: source label",
		VerifiedOn:   date,
		ValidForDays: &days,
		Comment:      new("TODO: internal editorial note."),
	})
	encoded, err := json.MarshalIndent(file, "", "  ")
	if err != nil {
		return Report{}, err
	}
	encoded = append(encoded, '\n')
	if !opts.DryRun {
		if err := os.MkdirAll(filepath.Dir(advPath), 0o755); err != nil {
			return Report{}, err
		}
		tmp := advPath + ".tmp"
		if err := os.WriteFile(tmp, encoded, 0o644); err != nil {
			return Report{}, err
		}
		if err := os.Rename(tmp, advPath); err != nil {
			return Report{}, err
		}
	}
	return Report{
		Kind:         "advisory",
		ID:           opts.ID,
		DryRun:       opts.DryRun,
		CreatedFiles: []string{advPath},
		NextSteps:    []string{"Fill in source_label, source_url, and description", "Run `atlas validate`"},
	}, nil
}

// CreateState scaffolds a new autonomous state directory under content/states/{code}/ (Phase 1).
func CreateState(opts StateOptions) (Report, error) {
	code := strings.ToLower(strings.TrimSpace(opts.Code))
	if len(code) != 2 || code[0] < 'a' || code[0] > 'z' || code[1] < 'a' || code[1] > 'z' {
		return Report{}, fmt.Errorf("invalid state code %q (expected 2 lowercase letters)", opts.Code)
	}
	if !IsValidKebabID(opts.Slug) {
		return Report{}, fmt.Errorf("invalid state slug %q (use lowercase kebab-case)", opts.Slug)
	}
	if strings.TrimSpace(opts.Name) == "" || strings.TrimSpace(opts.Timezone) == "" {
		return Report{}, fmt.Errorf("state name and IANA timezone are required")
	}

	dir := filepath.Join(opts.Root, "content", "states", code)
	statePath := filepath.Join(dir, "state.json")
	jurPath := filepath.Join(dir, "jurisdictions.json")
	overlaysDir := filepath.Join(dir, "overlays")

	cfg := catalog.StateConfig{
		SchemaVersion:  1,
		Code:           code,
		Slug:           opts.Slug,
		Name:           strings.TrimSpace(opts.Name),
		Status:         catalog.StateStatusDraft,
		Timezone:       strings.TrimSpace(opts.Timezone),
		DefaultBounds:  catalog.StateBounds{{-99.0, 29.0}, {-97.0, 31.0}},
		ValidBounds:    catalog.StateBounds{{-100.0, 28.0}, {-96.0, 32.0}},
		ZipPrefixes:    []string{},
		RoadPrefixes:   []string{"sr", "cr", "us"},
		Glossary:       []catalog.GlossaryEntry{},
		Subregions:     []catalog.SubregionConfig{},
		Overlays:       []catalog.OverlayConfig{},
		FuelHints:      catalog.FuelHints{},
		FeaturedRoutes: []string{},
		Links:          []catalog.StateLink{},
		Capabilities:   catalog.StateCapabilities{},
		Providers:      []string{},
	}
	jur := catalog.JurisdictionsFile{
		SchemaVersion: 1,
		Jurisdictions: []catalog.Jurisdiction{},
	}

	cfgBytes, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return Report{}, err
	}
	cfgBytes = append(cfgBytes, '\n')
	jurBytes, err := json.MarshalIndent(jur, "", "  ")
	if err != nil {
		return Report{}, err
	}
	jurBytes = append(jurBytes, '\n')

	if err := writeExclusive(statePath, cfgBytes, opts.DryRun); err != nil {
		return Report{}, err
	}
	if err := writeExclusive(jurPath, jurBytes, opts.DryRun); err != nil {
		return Report{}, err
	}
	if !opts.DryRun {
		if err := os.MkdirAll(overlaysDir, 0o755); err != nil {
			return Report{}, err
		}
	}
	return Report{
		Kind:         "state",
		ID:           code,
		DryRun:       opts.DryRun,
		CreatedFiles: []string{statePath, jurPath, overlaysDir},
		NextSteps:    []string{"Set default_bounds, valid_bounds, zip_prefixes, and jurisdictions", "Change status to active when ready", "Run `atlas validate`"},
	}, nil
}
