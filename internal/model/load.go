package model

import (
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"os"
	"path"
	"runtime"
	"slices"
	"strings"
	"unicode/utf8"

	"golang.org/x/sync/errgroup"
)

type loadJob struct {
	relPath    string
	kind       ObjectKind
	directory  string
	stateCode  string // "" when loaded from legacy flat content/
	geomPrefix string // e.g. "content/geometry" or "content/states/tx/geometry"
}

type loadJobResult struct {
	object *CatalogObject
	geom   string
	diags  []Diagnostic
}

func (r *RoutePayload) validateRequired(file string, key *ObjectKey) []Diagnostic {
	var diags []Diagnostic
	if len(r.Waypoints) == 0 {
		diags = append(diags, errDiag("invalid_record", file, key, "waypoints must be nonempty"))
	} else {
		for _, wp := range r.Waypoints {
			if strings.TrimSpace(wp) == "" {
				diags = append(diags, errDiag("invalid_record", file, key, "waypoints must contain nonempty values"))
				break
			}
		}
	}
	if strings.TrimSpace(r.Via) == "" {
		diags = append(diags, errDiag("invalid_record", file, key, "via must be nonempty"))
	}
	return diags
}

func (r *RoadPayload) validateRequired(file string, key *ObjectKey) []Diagnostic {
	if len(r.SurfaceEvidence) == 0 {
		return []Diagnostic{errDiag("invalid_record", file, key, "surface_evidence must be nonempty")}
	}
	return nil
}

func routeToObject(r AuthoredRoute, relPath, stateOwner string) CatalogObject {
	states := slices.Clone(r.States)
	if len(states) == 0 && stateOwner != "" {
		states = []string{stateOwner}
	}
	key := ObjectKey{Kind: ObjectKindRoute, ID: r.ID}
	return CatalogObject{
		SchemaVersion: r.SchemaVersion,
		SourcePath:    relPath,
		Key:           key,
		Title:         r.Title,
		Summary:       r.Summary,
		BodyMarkdown:  r.BodyMarkdown,
		Tags:          r.Tags,
		Sources:       r.Sources,
		Photos:        r.Photos,
		Related:       r.Related,
		UpdatedOn:     r.UpdatedOn,
		AuthorNote:    r.AuthorNote,
		States:        states,
		Region:        r.Region,
		Season:        r.Season,
		Route: &RoutePayload{
			Category:            r.Category,
			Color:               r.Color,
			DistanceMi:          r.DistanceMi,
			Waypoints:           r.Waypoints,
			Via:                 r.Via,
			GeometryPath:        r.GeometryPath,
			RouteType:           r.RouteType,
			Surface:             r.Surface,
			NavigationJunctions: r.NavigationJunctions,
			Stops:               r.Stops,
			States:              states,
			Region:              r.Region,
			Season:              r.Season,
		},
	}
}

func roadToObject(r AuthoredRoad, relPath, stateOwner string) CatalogObject {
	states := slices.Clone(r.States)
	if len(states) == 0 && stateOwner != "" {
		states = []string{stateOwner}
	}
	return CatalogObject{
		SchemaVersion: r.SchemaVersion,
		SourcePath:    relPath,
		Key:           ObjectKey{Kind: ObjectKindRoad, ID: r.ID},
		Title:         r.Title,
		Summary:       r.Summary,
		BodyMarkdown:  r.BodyMarkdown,
		Tags:          r.Tags,
		Sources:       r.Sources,
		Photos:        r.Photos,
		Related:       r.Related,
		UpdatedOn:     r.UpdatedOn,
		AuthorNote:    r.AuthorNote,
		States:        states,
		Road: &RoadPayload{
			GeometryPath:    r.GeometryPath,
			Surface:         r.Surface,
			SurfaceEvidence: r.SurfaceEvidence,
			States:          states,
		},
	}
}

func placeToObject(p AuthoredPlace, relPath, stateOwner string) CatalogObject {
	state := p.State
	if state == "" {
		state = stateOwner
	}
	var states []string
	if state != "" {
		states = []string{state}
	}
	return CatalogObject{
		SchemaVersion: p.SchemaVersion,
		SourcePath:    relPath,
		Key:           ObjectKey{Kind: ObjectKindPlace, ID: p.ID},
		Title:         p.Title,
		Summary:       p.Summary,
		BodyMarkdown:  p.BodyMarkdown,
		Tags:          p.Tags,
		Sources:       p.Sources,
		Photos:        p.Photos,
		Related:       p.Related,
		UpdatedOn:     p.UpdatedOn,
		AuthorNote:    p.AuthorNote,
		States:        states,
		State:         state,
		Place: &PlacePayload{
			PlaceCategory:  p.PlaceCategory,
			Coordinates:    p.Coordinates,
			Address:        p.Address,
			GooglePlaceID:  p.GooglePlaceID,
			PhotosURL:      p.PhotosURL,
			Hours:          p.Hours,
			Phone:          p.Phone,
			Website:        p.Website,
			State:          state,
			County:         p.County,
			JurisdictionID: p.JurisdictionID,
		},
	}
}

func parseGeometryFile(root *os.Root, geomPrefix, kindDir string, obj *CatalogObject, geomPath string) ([]Coordinate, []Diagnostic) {
	expected := path.Join(geomPrefix, kindDir, obj.Key.ID+".geojson")
	keyCopy := obj.Key
	if geomPath != expected || HasPathEscape(geomPath) {
		return nil, []Diagnostic{errDiag("invalid_geometry_path", obj.SourcePath, &keyCopy, fmt.Sprintf("expected %s", expected))}
	}
	data, err := root.ReadFile(geomPath)
	if err != nil {
		if errors.Is(err, fs.ErrNotExist) {
			return nil, []Diagnostic{errDiag("missing_geometry", geomPath, &keyCopy, "geometry file is missing")}
		}
		return nil, []Diagnostic{errDiag("unreadable_geometry", geomPath, &keyCopy, err.Error())}
	}
	var raw struct {
		Type       string         `json:"type"`
		Properties map[string]any `json:"properties"`
		Geometry   struct {
			Type        string          `json:"type"`
			Coordinates json.RawMessage `json:"coordinates"`
		} `json:"geometry"`
	}
	if err := json.Unmarshal(data, &raw); err != nil {
		return nil, []Diagnostic{errDiag("invalid_record", geomPath, nil, err.Error())}
	}
	if raw.Type != "Feature" || raw.Properties == nil || len(raw.Properties) != 0 || raw.Geometry.Type != "LineString" {
		return nil, []Diagnostic{errDiag("invalid_geometry", geomPath, &keyCopy, "expected one LineString Feature with empty properties")}
	}
	var rawCoords []json.RawMessage
	if err := json.Unmarshal(raw.Geometry.Coordinates, &rawCoords); err != nil {
		return nil, []Diagnostic{errDiag("invalid_geometry", geomPath, &keyCopy, "coordinates must be an array")}
	}
	coords := make([]Coordinate, 0, len(rawCoords))
	for _, rc := range rawCoords {
		var pair []any
		if err := json.Unmarshal(rc, &pair); err != nil || len(pair) != 2 {
			return nil, []Diagnostic{errDiag("invalid_coordinate", geomPath, &keyCopy, "coordinate must have exactly two values")}
		}
		lon, ok1 := pair[0].(float64)
		lat, ok2 := pair[1].(float64)
		if !ok1 || !ok2 {
			return nil, []Diagnostic{errDiag("invalid_coordinate", geomPath, &keyCopy, "coordinate must be numeric")}
		}
		if math.IsNaN(lon) || math.IsNaN(lat) || math.IsInf(lon, 0) || math.IsInf(lat, 0) ||
			lon < -180.0 || lon > 180.0 || lat < -90.0 || lat > 90.0 {
			return nil, []Diagnostic{errDiag("invalid_coordinate", geomPath, &keyCopy, "coordinate out of range")}
		}
		pt := Coordinate{lon, lat}
		if len(coords) > 0 && coords[len(coords)-1] == pt {
			return nil, []Diagnostic{errDiag("adjacent_duplicate", geomPath, &keyCopy, "adjacent coordinate is duplicated")}
		}
		coords = append(coords, pt)
	}
	if len(coords) < 2 {
		return nil, []Diagnostic{errDiag("invalid_geometry", geomPath, &keyCopy, "at least two distinct coordinates required")}
	}
	allSame := true
	for _, pt := range coords[1:] {
		if pt != coords[0] {
			allSame = false
			break
		}
	}
	if allSame {
		return nil, []Diagnostic{errDiag("invalid_geometry", geomPath, &keyCopy, "at least two distinct coordinates required")}
	}
	return coords, nil
}

func runLoadJob(root *os.Root, job loadJob) loadJobResult {
	var res loadJobResult
	data, err := root.ReadFile(job.relPath)
	if err != nil {
		res.diags = append(res.diags, errDiag("unreadable_record", job.relPath, nil, err.Error()))
		return res
	}

	var obj CatalogObject
	owner := job.stateCode
	if owner == "" {
		owner = "tx"
	}

	switch job.kind {
	case ObjectKindRoute:
		var r AuthoredRoute
		if err := decodeStrictJSON(data, &r); err != nil {
			res.diags = append(res.diags, errDiag("invalid_record", job.relPath, nil, err.Error()))
			return res
		}
		obj = routeToObject(r, job.relPath, owner)
		res.diags = append(res.diags, obj.Route.validateRequired(job.relPath, &obj.Key)...)
	case ObjectKindRoad:
		var r AuthoredRoad
		if err := decodeStrictJSON(data, &r); err != nil {
			res.diags = append(res.diags, errDiag("invalid_record", job.relPath, nil, err.Error()))
			return res
		}
		obj = roadToObject(r, job.relPath, owner)
		res.diags = append(res.diags, obj.Road.validateRequired(job.relPath, &obj.Key)...)
	case ObjectKindPlace:
		var p AuthoredPlace
		if err := decodeStrictJSON(data, &p); err != nil {
			res.diags = append(res.diags, errDiag("invalid_record", job.relPath, nil, err.Error()))
			return res
		}
		obj = placeToObject(p, job.relPath, owner)
	}

	keyCopy := obj.Key
	stem := strings.TrimSuffix(path.Base(job.relPath), path.Ext(job.relPath))
	if stem != obj.Key.ID || !isValidKebabID(obj.Key.ID, 0) {
		res.diags = append(res.diags, errDiag("invalid_id", job.relPath, &keyCopy, "id must be kebab-case and match filename"))
	}
	if obj.SchemaVersion != 1 {
		res.diags = append(res.diags, errDiag("unsupported_schema", job.relPath, &keyCopy, "schema_version must be 1"))
	}
	if strings.TrimSpace(obj.Title) == "" || strings.TrimSpace(obj.Summary) == "" || utf8.RuneCountInString(obj.Summary) > 280 {
		res.diags = append(res.diags, errDiag("invalid_text", job.relPath, &keyCopy, "title and summary must be nonempty; summary maximum is 280 characters"))
	}
	seenTags := make(map[string]struct{}, len(obj.Tags))
	for _, tag := range obj.Tags {
		if _, dup := seenTags[tag]; dup {
			res.diags = append(res.diags, errDiag("duplicate_tag", job.relPath, &keyCopy, "duplicate tags"))
			break
		}
		seenTags[tag] = struct{}{}
	}

	var geomPath string
	switch {
	case obj.Route != nil:
		geomPath = obj.Route.GeometryPath
	case obj.Road != nil:
		geomPath = obj.Road.GeometryPath
	}
	if geomPath != "" {
		res.geom = geomPath
		coords, gDiags := parseGeometryFile(root, job.geomPrefix, job.directory, &obj, geomPath)
		res.diags = append(res.diags, gDiags...)
		obj.Geometry = coords
	}

	res.object = &obj
	return res
}

func dirExists(fsys fs.FS, rel string) bool {
	info, err := fs.Stat(fsys, rel)
	return err == nil && info.IsDir()
}

func listContentDir(fsys fs.FS, dirRel string, diags *[]Diagnostic) []string {
	entries, err := fs.ReadDir(fsys, dirRel)
	if err != nil {
		if errors.Is(err, fs.ErrNotExist) {
			return nil
		}
		*diags = append(*diags, errDiag("unreadable_directory", dirRel, nil, err.Error()))
		return nil
	}
	var files []string
	for _, e := range entries {
		full := path.Join(dirRel, e.Name())
		if !e.IsDir() && strings.HasSuffix(e.Name(), ".json") {
			files = append(files, full)
		} else {
			*diags = append(*diags, errDiag("unknown_content_file", full, nil, "expected a JSON record"))
		}
	}
	slices.Sort(files)
	return files
}

func LoadCatalog(rootPath string) (*Catalog, []Diagnostic) {
	return LoadCatalogForStates(rootPath, nil, "")
}

// LoadCatalogForStates loads content from content/states/{code}/... when present,
// falling back temporarily to legacy flat content/{routes,roads,places,geometry}/
// (synthesized as state "tx") until Stage 5 moves Texas content into content/states/tx/.
func LoadCatalogForStates(rootPath string, registry *StateRegistry, stateFilter string) (*Catalog, []Diagnostic) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return nil, []Diagnostic{errDiag("unreadable_root", rootPath, nil, err.Error())}
	}
	defer func() { _ = root.Close() }()

	fsys := root.FS()
	stateFilter = strings.ToLower(strings.TrimSpace(stateFilter))

	var (
		jobs        []loadJob
		geomDirs    []string
		diags       []Diagnostic
		hasStateDir = false
	)

	// Discover per-state content directories under content/states/{code}/
	if entries, err := fs.ReadDir(fsys, StatesDirRelPath); err == nil {
		for _, e := range entries {
			if !e.IsDir() {
				continue
			}
			code := e.Name()
			if stateFilter != "" && code != stateFilter {
				continue
			}
			base := path.Join(StatesDirRelPath, code)
			if !dirExists(fsys, path.Join(base, "routes")) &&
				!dirExists(fsys, path.Join(base, "roads")) &&
				!dirExists(fsys, path.Join(base, "places")) {
				continue
			}
			hasStateDir = true
			geomPrefix := path.Join(base, "geometry")
			for _, spec := range []struct {
				dir  string
				kind ObjectKind
			}{
				{"routes", ObjectKindRoute},
				{"roads", ObjectKindRoad},
				{"places", ObjectKindPlace},
			} {
				for _, f := range listContentDir(fsys, path.Join(base, spec.dir), &diags) {
					jobs = append(jobs, loadJob{
						relPath:    f,
						kind:       spec.kind,
						directory:  spec.dir,
						stateCode:  code,
						geomPrefix: geomPrefix,
					})
				}
			}
			geomDirs = append(geomDirs, path.Join(geomPrefix, "routes"), path.Join(geomPrefix, "roads"))
		}
	}

	// Temporary fallback to flat content/ layout for Texas during Stages 1–4.
	if !hasStateDir && (stateFilter == "" || stateFilter == "tx") {
		geomPrefix := "content/geometry"
		for _, spec := range []struct {
			dir  string
			kind ObjectKind
		}{
			{"routes", ObjectKindRoute},
			{"roads", ObjectKindRoad},
			{"places", ObjectKindPlace},
		} {
			for _, f := range listContentDir(fsys, path.Join("content", spec.dir), &diags) {
				jobs = append(jobs, loadJob{
					relPath:    f,
					kind:       spec.kind,
					directory:  spec.dir,
					stateCode:  "",
					geomPrefix: geomPrefix,
				})
			}
		}
		geomDirs = append(geomDirs, "content/geometry/routes", "content/geometry/roads")
	}

	results := make([]loadJobResult, len(jobs))
	var g errgroup.Group
	g.SetLimit(max(runtime.GOMAXPROCS(0), 1))
	for i, job := range jobs {
		g.Go(func() error {
			results[i] = runLoadJob(root, job)
			return nil
		})
	}
	_ = g.Wait()

	var (
		objects  []CatalogObject
		seenKeys = make(map[ObjectKey]struct{}, len(jobs))
		usedGeom = make(map[string]struct{}, len(jobs))
	)
	for _, r := range results {
		diags = append(diags, r.diags...)
		if r.geom != "" {
			usedGeom[r.geom] = struct{}{}
		}
		if r.object == nil {
			continue
		}
		if _, dup := seenKeys[r.object.Key]; dup {
			keyCopy := r.object.Key
			diags = append(diags, errDiag("duplicate_key", r.object.SourcePath, &keyCopy, "duplicate kind/id"))
			continue
		}
		seenKeys[r.object.Key] = struct{}{}
		// Validate declared states against registry when provided.
		if registry != nil && len(registry.States) > 0 {
			for _, stCode := range r.object.States {
				if _, ok := registry.ByCode(stCode); !ok {
					keyCopy := r.object.Key
					diags = append(diags, errDiag("unknown_state", r.object.SourcePath, &keyCopy, fmt.Sprintf("unknown state code %q", stCode)))
				}
			}
		}
		objects = append(objects, *r.object)
	}

	// Check for orphan geometry files.
	for _, gdir := range geomDirs {
		entries, err := fs.ReadDir(fsys, gdir)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			diags = append(diags, errDiag("unreadable_directory", gdir, nil, err.Error()))
			continue
		}
		for _, e := range entries {
			rel := path.Join(gdir, e.Name())
			if _, ok := usedGeom[rel]; !ok {
				diags = append(diags, errDiag("unknown_geometry_file", rel, nil, "geometry has no matching authored record"))
			}
		}
	}

	if len(objects) == 0 && len(diags) == 0 {
		diags = append(diags, errDiag("missing_content", "content", nil, "no new-schema content records found"))
	}

	slices.SortFunc(diags, func(a, b Diagnostic) int {
		return strings.Compare(formatDiagSortKey(a), formatDiagSortKey(b))
	})
	if len(diags) > 0 {
		return nil, diags
	}

	slices.SortFunc(objects, func(a, b CatalogObject) int {
		ka := string(a.Key.Kind) + "/" + a.Key.ID
		kb := string(b.Key.Kind) + "/" + b.Key.ID
		return strings.Compare(ka, kb)
	})
	return &Catalog{Objects: objects}, nil
}
