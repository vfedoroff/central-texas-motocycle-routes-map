package catalog

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"os"
	"path"
	"slices"
	"strings"
)

const (
	RouteMetricsSchemaVersion uint32 = 1
	RouteMetricsFilename             = "route-metrics.json"
	RouteOverridesFilename           = "route-overrides.json"
	RouteMetricsRelPath              = "content/states/tx/route-metrics.json"
	RouteOverridesRelPath            = "content/states/tx/route-overrides.json"
)

type RouteMetricsFile struct {
	SchemaVersion uint32                       `json:"schema_version"`
	Routes        map[string]RouteMetricsEntry `json:"routes"`
}

func DefaultRouteMetricsFile() RouteMetricsFile {
	return RouteMetricsFile{
		SchemaVersion: RouteMetricsSchemaVersion,
		Routes:        make(map[string]RouteMetricsEntry),
	}
}

type RouteMetricsEntry struct {
	GeometrySHA256 string               `json:"geometry_sha256"`
	Elevation      *RouteElevation      `json:"elevation,omitempty"`
	Fuel           *RouteFuel           `json:"fuel,omitempty"`
	Surface        *RouteSurface        `json:"surface,omitempty"`
	WaterCrossings *RouteWaterCrossings `json:"water_crossings,omitempty"`
	Coverage       *RouteCoverage       `json:"coverage,omitempty"`
}

func (e RouteMetricsEntry) SafetySummary() *RouteSafetySummary {
	if e.Fuel == nil && e.Surface == nil && e.WaterCrossings == nil && e.Coverage == nil {
		return nil
	}
	s := &RouteSafetySummary{}
	if e.Fuel != nil {
		s.MaxFuelGapMi = new(e.Fuel.MaxGapMi)
		s.FuelStopCount = new(e.Fuel.StopCount)
	}
	if e.Surface != nil {
		s.UnpavedMi = new(e.Surface.UnpavedMi)
	}
	if e.WaterCrossings != nil {
		s.LowWaterCrossingCount = new(e.WaterCrossings.Count)
	}
	if e.Coverage != nil {
		s.NoServiceMi = new(e.Coverage.NoServiceMi)
		s.LongestDeadZoneMi = new(e.Coverage.LongestDeadZoneMi)
	}
	return s
}

type CuratedFuelStop struct {
	Name        string     `json:"name"`
	Brand       *string    `json:"brand,omitempty"`
	Address     *string    `json:"address,omitempty"`
	Coordinates Coordinate `json:"coordinates"`
	Description *string    `json:"description,omitempty"`
	Note        *string    `json:"note,omitempty"`
	MapsURL     *string    `json:"maps_url,omitempty"`
}

type CuratedWaterCrossing struct {
	Coordinates Coordinate `json:"coordinates"`
	Name        *string    `json:"name,omitempty"`
	Note        *string    `json:"note,omitempty"`
}

type RouteOverrideEntry struct {
	ExcludeFuelOSMIds  []string               `json:"exclude_fuel_osm_ids"`
	AddFuelStops       []CuratedFuelStop      `json:"add_fuel_stops"`
	FuelNotes          map[string]string      `json:"fuel_notes"`
	ExcludeWaterOSMIds []string               `json:"exclude_water_osm_ids"`
	AddWaterCrossings  []CuratedWaterCrossing `json:"add_water_crossings"`
}

type RouteOverridesFile struct {
	SchemaVersion     uint32                        `json:"schema_version"`
	FavoriteFuelStops []CuratedFuelStop             `json:"favorite_fuel_stops"`
	Routes            map[string]RouteOverrideEntry `json:"routes"`
}

func DefaultRouteOverridesFile() RouteOverridesFile {
	return RouteOverridesFile{
		SchemaVersion:     RouteMetricsSchemaVersion,
		FavoriteFuelStops: []CuratedFuelStop{},
		Routes:            make(map[string]RouteOverrideEntry),
	}
}

func discoverStateCodes(root *os.Root, stateFilter string) []string {
	stateFilter = strings.ToLower(strings.TrimSpace(stateFilter))
	if stateFilter != "" {
		return []string{stateFilter}
	}
	entries, err := fs.ReadDir(root.FS(), StatesDirRelPath)
	if err != nil {
		return nil
	}
	codes := make([]string, 0, len(entries))
	for _, e := range entries {
		if e.IsDir() {
			codes = append(codes, e.Name())
		}
	}
	slices.Sort(codes)
	return codes
}

func stateFilePath(stateCode, filename string) string {
	return path.Join(StatesDirRelPath, stateCode, filename)
}

func LoadRouteOverrides(rootPath string) (RouteOverridesFile, error) {
	return LoadRouteOverridesForState(rootPath, "")
}

func LoadRouteOverridesForState(rootPath, stateCode string) (RouteOverridesFile, error) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return RouteOverridesFile{}, fmt.Errorf("open root %s: %w", rootPath, err)
	}
	defer func() { _ = root.Close() }()

	merged := DefaultRouteOverridesFile()
	for _, code := range discoverStateCodes(root, stateCode) {
		rel := stateFilePath(code, RouteOverridesFilename)
		data, err := root.ReadFile(rel)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			return RouteOverridesFile{}, fmt.Errorf("failed to read %s: %w", rel, err)
		}
		var parsed RouteOverridesFile
		if err := json.Unmarshal(data, &parsed); err != nil {
			return RouteOverridesFile{}, fmt.Errorf("failed to parse %s: %w", rel, err)
		}
		if parsed.SchemaVersion != RouteMetricsSchemaVersion {
			return RouteOverridesFile{}, fmt.Errorf("unsupported route-overrides schema_version %d in %s (expected %d)", parsed.SchemaVersion, rel, RouteMetricsSchemaVersion)
		}
		merged.FavoriteFuelStops = append(merged.FavoriteFuelStops, parsed.FavoriteFuelStops...)
		for k, v := range parsed.Routes {
			merged.Routes[k] = v
		}
	}
	return merged, nil
}

func LoadRouteMetrics(rootPath string) (RouteMetricsFile, error) {
	return LoadRouteMetricsForState(rootPath, "")
}

func LoadRouteMetricsForState(rootPath, stateCode string) (RouteMetricsFile, error) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return RouteMetricsFile{}, fmt.Errorf("open root %s: %w", rootPath, err)
	}
	defer func() { _ = root.Close() }()

	merged := DefaultRouteMetricsFile()
	for _, code := range discoverStateCodes(root, stateCode) {
		rel := stateFilePath(code, RouteMetricsFilename)
		data, err := root.ReadFile(rel)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			return RouteMetricsFile{}, fmt.Errorf("failed to read %s: %w", rel, err)
		}
		var parsed RouteMetricsFile
		if err := json.Unmarshal(data, &parsed); err != nil {
			return RouteMetricsFile{}, fmt.Errorf("failed to parse %s: %w", rel, err)
		}
		if parsed.SchemaVersion != RouteMetricsSchemaVersion {
			return RouteMetricsFile{}, fmt.Errorf("unsupported route-metrics schema_version %d in %s (expected %d)", parsed.SchemaVersion, rel, RouteMetricsSchemaVersion)
		}
		for k, v := range parsed.Routes {
			merged.Routes[k] = v
		}
	}
	return merged, nil
}

func SaveRouteMetrics(rootPath string, file RouteMetricsFile) error {
	return SaveRouteMetricsForState(rootPath, "", file)
}

func SaveRouteMetricsForState(rootPath, stateCode string, file RouteMetricsFile) error {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return fmt.Errorf("open root %s: %w", rootPath, err)
	}
	defer func() { _ = root.Close() }()

	code := strings.ToLower(strings.TrimSpace(stateCode))
	if code == "" {
		if _, err := root.Stat(path.Join(StatesDirRelPath, "tx")); err == nil {
			code = "tx"
		} else {
			return fmt.Errorf("state code is required to save %s", RouteMetricsFilename)
		}
	}
	rel := stateFilePath(code, RouteMetricsFilename)
	data, err := json.MarshalIndent(file, "", "  ")
	if err != nil {
		return fmt.Errorf("failed to serialize route metrics: %w", err)
	}
	data = append(data, '\n')
	if err := root.WriteFile(rel, data, 0o644); err != nil {
		return fmt.Errorf("failed to write %s: %w", rel, err)
	}
	return nil
}

func kebabSlug(raw string) string {
	var b strings.Builder
	prevDash := false
	for i := range len(raw) {
		ch := raw[i]
		if ch >= 'A' && ch <= 'Z' {
			ch += 'a' - 'A'
		}
		if (ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9') {
			b.WriteByte(ch)
			prevDash = false
		} else if b.Len() > 0 && !prevDash {
			b.WriteByte('-')
			prevDash = true
		}
		if b.Len() >= 64 {
			break
		}
	}
	return strings.TrimRight(b.String(), "-")
}

func isValidSlug(slug string) bool {
	if slug == "" || len(slug) > 96 {
		return false
	}
	for i := range len(slug) {
		c := slug[i]
		if (c < 'a' || c > 'z') && (c < '0' || c > '9') && c != '-' {
			return false
		}
	}
	return true
}

func FuelStopSlugID(stop FuelStop) string {
	if stop.Source == "curated" && stop.PlaceURL != nil {
		if rest, ok := strings.CutPrefix(*stop.PlaceURL, "/places/"); ok {
			slug := strings.TrimRight(rest, "/")
			if isValidSlug(slug) {
				return slug
			}
		}
	}
	if stop.OSMID != nil {
		if slug := kebabSlug(*stop.OSMID); slug != "" {
			return "fuel-osm-" + slug
		}
	}
	if nameSlug := kebabSlug(stop.Name); nameSlug != "" {
		return "fuel-curated-" + nameSlug
	}
	latE4 := int64(math.Round(stop.Coordinates[1] * 10000.0))
	lonE4 := int64(math.Round(stop.Coordinates[0] * 10000.0))
	return fmt.Sprintf("fuel-pt-%s-%s",
		strings.ReplaceAll(fmt.Sprintf("%d", latE4), "-", "m"),
		strings.ReplaceAll(fmt.Sprintf("%d", lonE4), "-", "m"),
	)
}
