// Package site orchestrates parallel static-site generation with atomic staging swaps.
package site

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"math"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"slices"
	"strings"

	"golang.org/x/sync/errgroup"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/export"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/media"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/render"
)

// Config configures a complete static site build.
type Config struct {
	Root        string
	Out         string
	Environment string // "development" or "production"
	UIDir       string
	StateFilter string // optional: restrict to single state code
	GitSHA      string
}

// Report reports summary counts from a completed site build.
type Report struct {
	Out           string   `json:"out"`
	Environment   string   `json:"environment"`
	ActiveStates  []string `json:"active_states"`
	RouteCount    int      `json:"route_count"`
	PlaceCount    int      `json:"place_count"`
	RoadCount     int      `json:"road_count"`
	PostCount     int      `json:"post_count"`
	AdvisoryCount int      `json:"advisory_count"`
	SiteVersion   string   `json:"site_version,omitempty"`
}

// StateOutput collects deterministic outputs produced by BuildState for MergeGlobal.
type StateOutput struct {
	StateCode      string
	StateConfig    catalog.StateConfig
	Objects        []catalog.Object
	Summaries      []catalog.Summary
	RouteDetails   map[string]catalog.ObjectDetail
	PlaceDetails   map[string]catalog.ObjectDetail
	RoutePreviews  map[string]media.Preview
	PlacePreviews  map[string]media.Preview
	OverviewFeats  []map[string]any
	FuelFeatures   []map[string]any
	RepairFeatures []map[string]any
	Advisories     []catalog.ResolvedRoadAdvisory
	SitemapEntries []render.SitemapEntry
	MaxLastMod     string
	MetricsUpdated string
	RouteCount     int
	PlaceCount     int
	RoadCount      int
}

// Build runs the two-stage parallel static site build (BuildState + MergeGlobal)
// and atomically swaps the staged output into cfg.Out.
func Build(ctx context.Context, cfg Config) (Report, error) {
	if cfg.Environment == "" {
		cfg.Environment = "development"
	}
	if cfg.Environment != "development" && cfg.Environment != "production" {
		return Report{}, fmt.Errorf("invalid environment %q (expected development or production)", cfg.Environment)
	}
	isProd := cfg.Environment == "production"

	canonRoot, resolvedOut, err := ValidatePaths(cfg.Root, cfg.Out)
	if err != nil {
		return Report{}, err
	}

	siteCfg, err := catalog.LoadSiteConfig(canonRoot)
	if err != nil {
		return Report{}, err
	}
	branding := render.BrandingFromSiteConfig(siteCfg)
	baseURL := strings.TrimRight(siteCfg.ProductionURL, "/")

	registry, regDiags := catalog.LoadStateRegistry(canonRoot)
	if err := firstErrorDiag("state registry", regDiags); err != nil {
		return Report{}, err
	}

	activeStates := registry.ActiveStates()
	if strings.TrimSpace(cfg.StateFilter) != "" {
		code := strings.ToLower(strings.TrimSpace(cfg.StateFilter))
		st, ok := registry.ByCode(code)
		if !ok {
			return Report{}, fmt.Errorf("unknown state code %q", cfg.StateFilter)
		}
		activeStates = []catalog.StateConfig{*st}
	}
	slices.SortFunc(activeStates, func(a, b catalog.StateConfig) int {
		return strings.Compare(a.Code, b.Code)
	})

	cat, loadDiags := catalog.LoadForStates(canonRoot, registry, cfg.StateFilter)
	if err := firstErrorDiag("catalog load", loadDiags); err != nil {
		return Report{}, err
	}
	if err := firstErrorDiag("catalog validation", catalog.ValidateWithOptions(cat, false)); err != nil {
		return Report{}, err
	}

	posts, postLoadDiags := catalog.LoadPosts(canonRoot)
	if err := firstErrorDiag("posts load", postLoadDiags); err != nil {
		return Report{}, err
	}
	if err := firstErrorDiag("posts validation", catalog.ValidatePosts(posts, cat, canonRoot)); err != nil {
		return Report{}, err
	}
	visiblePosts := make([]catalog.BlogPost, 0, len(posts))
	for _, p := range posts {
		if isProd && p.Draft {
			continue
		}
		visiblePosts = append(visiblePosts, p)
	}

	renderer, err := render.New()
	if err != nil {
		return Report{}, err
	}

	staging, err := NewStagingDir(resolvedOut)
	if err != nil {
		return Report{}, err
	}
	defer staging.Cleanup()

	for _, rel := range []string{
		"data/routes", "data/roads", "data/places",
		"data/overview/routes", "data/overview/roads",
		"data/geometry/routes", "data/geometry/roads",
		"downloads/routes", "social/routes", "social/places",
	} {
		if err := os.MkdirAll(filepath.Join(staging.StagingPath, filepath.FromSlash(rel)), 0o755); err != nil {
			return Report{}, err
		}
	}

	mapCacheDir := filepath.Join(canonRoot, ".cache", "social-maps")

	// Stage 1: Build each active state in parallel (Phase 1).
	stateOutputs := make([]*StateOutput, len(activeStates))
	sg, sctx := errgroup.WithContext(ctx)
	for i, st := range activeStates {
		sg.Go(func() error {
			out, err := BuildState(sctx, canonRoot, staging, siteCfg, branding, registry, st, cat, renderer, mapCacheDir)
			if err != nil {
				return fmt.Errorf("build state %s: %w", st.Code, err)
			}
			stateOutputs[i] = out
			return nil
		})
	}
	if err := sg.Wait(); err != nil {
		return Report{}, err
	}

	// Stage 2: Merge all state outputs into global indexes, pages, overlays, UI, and PWA.
	report, err := MergeGlobal(ctx, canonRoot, staging, cfg, siteCfg, branding, registry, activeStates, stateOutputs, cat, visiblePosts, renderer, mapCacheDir, baseURL, isProd)
	if err != nil {
		return Report{}, err
	}

	if err := staging.Commit(); err != nil {
		return Report{}, err
	}
	report.Out = resolvedOut
	return report, nil
}

// BuildState generates per-state assets (routes, roads, places, GPX, social JPEGs, overlays, sitemap-{code}.xml).
func BuildState(
	ctx context.Context,
	canonRoot string,
	staging *StagingDir,
	siteCfg catalog.SiteConfig,
	branding render.SiteBranding,
	registry *catalog.StateRegistry,
	stateCfg catalog.StateConfig,
	fullCatalog *catalog.Collection,
	renderer *render.Renderer,
	mapCacheDir string,
) (*StateOutput, error) {
	baseURL := strings.TrimRight(siteCfg.ProductionURL, "/")

	// Filter objects belonging to this state.
	var stateObjs []catalog.Object
	for _, obj := range fullCatalog.Objects {
		if obj.PrimaryState() == stateCfg.Code || slices.Contains(obj.States, stateCfg.Code) {
			stateObjs = append(stateObjs, obj)
		}
	}
	slices.SortFunc(stateObjs, func(a, b catalog.Object) int {
		if a.Key.Kind != b.Key.Kind {
			return strings.Compare(string(a.Key.Kind), string(b.Key.Kind))
		}
		return strings.Compare(a.Key.ID, b.Key.ID)
	})
	stateCatalog := &catalog.Collection{Objects: stateObjs}

	metrics, err := catalog.LoadRouteMetricsForState(canonRoot, stateCfg.Code)
	if err != nil {
		return nil, fmt.Errorf("load route metrics: %w", err)
	}
	advFile, advLoadDiags := catalog.LoadRoadAdvisoriesForState(canonRoot, stateCfg.Code)
	if err := firstErrorDiag("road advisories load", advLoadDiags); err != nil {
		return nil, err
	}
	advisories, advValDiags := catalog.ValidateRoadAdvisoriesAt(advFile, fullCatalog, registry, catalog.CurrentUTCDateOnly())
	if err := firstErrorDiag("road advisories validation", advValDiags); err != nil {
		return nil, err
	}
	slices.SortFunc(advisories, func(a, b catalog.ResolvedRoadAdvisory) int {
		return strings.Compare(a.ID, b.ID)
	})

	// Build summary index for this state (used for cards and global catalog-index.json).
	stateIdx := export.BuildCatalogIndex(stateCatalog, metrics, registry)
	summaryByKey := make(map[catalog.ObjectKey]catalog.Summary, len(stateIdx.Objects))
	for _, s := range stateIdx.Objects {
		summaryByKey[s.Key] = s
	}

	// Collect routes, places, roads.
	var routes, places, roads []*catalog.Object
	for i := range stateObjs {
		switch stateObjs[i].Key.Kind {
		case catalog.ObjectKindRoute:
			routes = append(routes, &stateObjs[i])
		case catalog.ObjectKindPlace:
			places = append(places, &stateObjs[i])
		case catalog.ObjectKindRoad:
			roads = append(roads, &stateObjs[i])
		}
	}

	// Precompute route <-> place links concurrently into pre-allocated slots.
	type routePlaceRes struct {
		stops  []catalog.StopDetail
		nearby []catalog.NearbyPlace
	}
	routePlaceResults := make([]routePlaceRes, len(routes))
	workers := max(runtime.GOMAXPROCS(0), 2)
	rpGroup, _ := errgroup.WithContext(ctx)
	rpGroup.SetLimit(workers)
	for i, r := range routes {
		rpGroup.Go(func() error {
			stops, nearby := export.RoutePlaces(r, fullCatalog, float64(siteCfg.NearbyRadiusM), siteCfg.NearbyLimit)
			routePlaceResults[i] = routePlaceRes{stops: stops, nearby: nearby}
			return nil
		})
	}
	if err := rpGroup.Wait(); err != nil {
		return nil, err
	}

	routePlacesByID := make(map[string]routePlaceRes, len(routes))
	routesByPlace := make(map[string][]placeBacklinkCand)
	for i, r := range routes {
		res := routePlaceResults[i]
		routePlacesByID[r.Key.ID] = res
		dist := 0.0
		col := "#334155"
		rt := catalog.RouteTypeLoop
		if r.Route != nil {
			dist = r.Route.DistanceMi
			col = r.Route.Color
			rt = r.Route.RouteType
		}
		for _, st := range res.stops {
			routesByPlace[st.Key.ID] = append(routesByPlace[st.Key.ID], placeBacklinkCand{
				key: r.Key, title: r.Title, pageURL: fmt.Sprintf("/routes/%s/", r.Key.ID),
				color: col, distLabel: fmt.Sprintf("%.1f mi", dist), routeType: rt,
				relation: "Route stop", isStop: true, distanceM: 0,
			})
		}
		for _, nb := range res.nearby {
			routesByPlace[nb.Key.ID] = append(routesByPlace[nb.Key.ID], placeBacklinkCand{
				key: r.Key, title: r.Title, pageURL: fmt.Sprintf("/routes/%s/", r.Key.ID),
				color: col, distLabel: fmt.Sprintf("%.1f mi", dist), routeType: rt,
				relation: fmt.Sprintf("%.1f mi away", nb.DistanceM/1609.344), isStop: false, distanceM: nb.DistanceM,
			})
		}
	}

	// Render route social JPEGs in parallel (CPU-bound, Phase 0.1).
	routePreviews := make([]media.Preview, len(routes))
	routeOutDir := filepath.Join(staging.StagingPath, "social", "routes")
	mg, mctx := errgroup.WithContext(ctx)
	mg.SetLimit(workers)
	for i, r := range routes {
		mg.Go(func() error {
			col, dist := "#3c5064", 0.0
			if r.Route != nil {
				col, dist = r.Route.Color, r.Route.DistanceMi
			}
			prev, err := media.RenderRouteImage(mctx, r.Geometry, col, render.StripMarkdownInline(r.Title), dist, branding.RegionShort, routeOutDir, r.Key.ID, mapCacheDir, stateCfg.Code)
			if err != nil {
				return fmt.Errorf("social preview route %s: %w", r.Key.ID, err)
			}
			routePreviews[i] = prev
			return nil
		})
	}
	// Render place social JPEGs in the same bounded pool.
	placePreviews := make([]media.Preview, len(places))
	placeOutDir := filepath.Join(staging.StagingPath, "social", "places")
	for i, p := range places {
		mg.Go(func() error {
			if p.Place == nil {
				return nil
			}
			town := ""
			if s, ok := summaryByKey[p.Key]; ok && s.Town != nil {
				town = *s.Town
			}
			prev, err := media.RenderPlaceImage(mctx, p.Place.Coordinates, render.StripMarkdownInline(p.Title), render.PlaceCategoryLabel(p.Place.PlaceCategory), town, stateCfg.Name, placeOutDir, p.Key.ID, mapCacheDir, stateCfg.Code)
			if err != nil {
				return fmt.Errorf("social preview place %s: %w", p.Key.ID, err)
			}
			placePreviews[i] = prev
			return nil
		})
	}
	if err := mg.Wait(); err != nil {
		return nil, err
	}

	routePrevMap := make(map[string]media.Preview, len(routes))
	for i, r := range routes {
		routePrevMap[r.Key.ID] = routePreviews[i]
	}
	placePrevMap := make(map[string]media.Preview, len(places))
	for i, p := range places {
		placePrevMap[p.Key.ID] = placePreviews[i]
	}

	// Enrich state summaries with card/thumb/GPX URLs and plain titles so
	// /routes/ and /places/ hydrate directly from /catalog-index.json.
	for i := range stateIdx.Objects {
		s := &stateIdx.Objects[i]
		s.Title = render.StripMarkdownInline(s.Title)
		s.SearchText = render.StripMarkdownInline(s.SearchText)
		switch s.Key.Kind {
		case catalog.ObjectKindRoute:
			if prev := routePrevMap[s.Key.ID]; prev.CardFilename != "" {
				u := "/social/routes/" + prev.CardFilename
				s.CardImageURL = &u
			}
			gpx := fmt.Sprintf("/downloads/routes/%s.gpx", s.Key.ID)
			s.GPXURL = &gpx
		case catalog.ObjectKindPlace:
			if prev := placePrevMap[s.Key.ID]; prev.CardFilename != "" {
				u := "/social/places/" + prev.CardFilename
				s.ThumbURL = &u
			}
		}
		summaryByKey[s.Key] = *s
	}

	objByKey := make(map[catalog.ObjectKey]*catalog.Object, len(fullCatalog.Objects))
	for i := range fullCatalog.Objects {
		objByKey[fullCatalog.Objects[i].Key] = &fullCatalog.Objects[i]
	}
	mediaOutDir := filepath.Join(staging.StagingPath, "media")

	// Emit routes (JSON, GPX, GeoJSON, HTML) concurrently into pre-allocated slots.
	type routeEmit struct {
		detail   catalog.ObjectDetail
		overview map[string]any
		sitemap  render.SitemapEntry
	}
	routeEmits := make([]routeEmit, len(routes))
	rg, _ := errgroup.WithContext(ctx)
	rg.SetLimit(workers)
	for i, r := range routes {
		rg.Go(func() error {
			sum := summaryByKey[r.Key]
			res := routePlacesByID[r.Key.ID]
			photos, err := processObjectPhotos(canonRoot, r.Photos, mediaOutDir)
			if err != nil {
				return err
			}
			isDirt := false
			cat, col, via := "", "", ""
			var dist float64
			var wps []string
			var rtype catalog.RouteType
			if r.Route != nil {
				cat, col, via, dist, wps, rtype = r.Route.Category, r.Route.Color, r.Route.Via, r.Route.DistanceMi, r.Route.Waypoints, r.Route.RouteType
				isDirt = cat == "Dirt Roads" || (r.Route.Surface != nil && *r.Route.Surface == catalog.RouteSurfaceDirt)
			}
			geomURL := fmt.Sprintf("/data/geometry/routes/%s.geojson", r.Key.ID)
			gpxURL := fmt.Sprintf("/downloads/routes/%s.gpx", r.Key.ID)
			gpxRouteURL := fmt.Sprintf("/downloads/routes/%s-route.gpx", r.Key.ID)

			props := map[string]any{"color": col, "title": r.Title, "category": cat, "is_dirt": isDirt}
			geomFeat := map[string]any{"type": "Feature", "properties": props, "geometry": map[string]any{"type": "LineString", "coordinates": r.Geometry}}
			if err := writeJSON(staging, strings.TrimPrefix(geomURL, "/"), geomFeat, false); err != nil {
				return err
			}
			ovCoords := export.SimplifyOverview(r.Geometry, export.DefaultOverviewToleranceM)
			ovFeat := map[string]any{"type": "Feature", "properties": props, "geometry": map[string]any{"type": "LineString", "coordinates": ovCoords}}
			if err := writeJSON(staging, fmt.Sprintf("data/overview/routes/%s.geojson", r.Key.ID), ovFeat, false); err != nil {
				return err
			}
			ovBundle := map[string]any{
				"type":       "Feature",
				"properties": map[string]any{"id": r.Key.ID, "color": col, "title": r.Title, "category": cat, "is_dirt": isDirt},
				"geometry":   map[string]any{"type": "LineString", "coordinates": ovCoords},
			}

			gpxTrack, err := export.RenderGPXTrack(r, res.stops)
			if err != nil {
				return err
			}
			if err := staging.writeFile(strings.TrimPrefix(gpxURL, "/"), gpxTrack); err != nil {
				return err
			}
			gpxRoute, err := export.RenderGPXRoute(r, res.stops)
			if err != nil {
				return err
			}
			if err := staging.writeFile(strings.TrimPrefix(gpxRouteURL, "/"), gpxRoute); err != nil {
				return err
			}
			dlGeo, err := export.RenderRouteGeoJSON(r.Geometry)
			if err != nil {
				return err
			}
			if err := staging.writeFile(fmt.Sprintf("downloads/routes/%s.geojson", r.Key.ID), dlGeo); err != nil {
				return err
			}

			var viaPtr *string
			if via != "" {
				viaPtr = &via
			}
			detail := catalog.ObjectDetail{
				SchemaVersion:        1,
				Key:                  r.Key,
				Title:                r.Title,
				Summary:              r.Summary,
				BodyHTML:             render.Markdown(r.BodyMarkdown),
				BodyMarkdown:         r.BodyMarkdown,
				Tags:                 nonNilStrings(r.Tags),
				Sources:              nonNilSources(r.Sources),
				Photos:               photos,
				Related:              resolveRelated(r.Related, objByKey),
				Stops:                res.stops,
				NearbyPlaces:         res.nearby,
				Bounds:               sum.Bounds,
				NearbyRoutes:         []catalog.PlaceRouteBacklink{},
				NavigationLinks:      export.NavigationLinksForObject(r),
				Category:             &cat,
				Color:                &col,
				DistanceMi:           &dist,
				Curviness:            sum.Curviness,
				Waypoints:            wps,
				Via:                  viaPtr,
				RouteType:            &rtype,
				StartLabel:           sum.StartLabel,
				SurfaceKind:          sum.SurfaceKind,
				EstimatedRideTimeMin: sum.EstimatedRideTimeMin,
				AuthorNote:           r.AuthorNote,
				GeometryURL:          &geomURL,
				GPXURL:               &gpxURL,
				GPXRouteURL:          &gpxRouteURL,
				States:               r.States,
				State:                r.PrimaryState(),
				Region:               r.Region,
				Season:               r.Season,
			}
			if mEntry, ok := metrics.Routes[r.Key.ID]; ok {
				detail.Elevation = mEntry.Elevation
				detail.Fuel = mEntry.Fuel
				detail.Surface = mEntry.Surface
				detail.WaterCrossings = mEntry.WaterCrossings
				detail.Coverage = mEntry.Coverage
			}
			if err := writeJSON(staging, fmt.Sprintf("data/routes/%s.json", r.Key.ID), detail, false); err != nil {
				return err
			}

			prev := routePrevMap[r.Key.ID]
			moreObjs := render.RelatedRoutes(r, fullCatalog.Objects, 4)
			moreCards := make([]render.FeaturedRouteCard, 0, len(moreObjs))
			for _, mo := range moreObjs {
				mc := routeCardFromObject(mo, summaryByKey[mo.Key], routePrevMap[mo.Key.ID], false, false)
				moreCards = append(moreCards, mc)
			}
			htmlBytes, err := renderer.RenderRoutePage(
				branding,
				baseURL,
				&detail,
				fmt.Sprintf("%s/social/routes/%s", baseURL, prev.OGFilename),
				fmt.Sprintf("/social/routes/%s", prev.FullFilename),
				stateCfg.Glossary,
				moreCards,
			)
			if err != nil {
				return err
			}
			if err := staging.writeFile(fmt.Sprintf("routes/%s/index.html", r.Key.ID), htmlBytes); err != nil {
				return err
			}
			lm := ""
			if r.UpdatedOn != nil {
				lm = *r.UpdatedOn
			}
			routeEmits[i] = routeEmit{
				detail:   detail,
				overview: ovBundle,
				sitemap:  render.SitemapEntry{Loc: fmt.Sprintf("%s/routes/%s/", baseURL, r.Key.ID), LastMod: lm},
			}
			return nil
		})
	}
	if err := rg.Wait(); err != nil {
		return nil, err
	}

	// Emit places concurrently.
	type placeEmit struct {
		detail  catalog.ObjectDetail
		sitemap render.SitemapEntry
	}
	placeEmits := make([]placeEmit, len(places))
	pg, _ := errgroup.WithContext(ctx)
	pg.SetLimit(workers)
	for i, p := range places {
		pg.Go(func() error {
			sum := summaryByKey[p.Key]
			photos, err := processObjectPhotos(canonRoot, p.Photos, mediaOutDir)
			if err != nil {
				return err
			}
			var backlinks []catalog.PlaceRouteBacklink
			var routeLinks []render.PlaceRouteLink
			cands := routesByPlace[p.Key.ID]
			slices.SortFunc(cands, func(a, b placeBacklinkCand) int {
				if a.isStop != b.isStop {
					if a.isStop {
						return -1
					}
					return 1
				}
				if a.distanceM != b.distanceM {
					if a.distanceM < b.distanceM {
						return -1
					}
					return 1
				}
				if c := strings.Compare(strings.ToLower(a.title), strings.ToLower(b.title)); c != 0 {
					return c
				}
				return strings.Compare(a.pageURL, b.pageURL)
			})
			seenURL := make(map[string]struct{}, len(cands))
			for _, c := range cands {
				if _, dup := seenURL[c.pageURL]; dup {
					continue
				}
				seenURL[c.pageURL] = struct{}{}
				backlinks = append(backlinks, catalog.PlaceRouteBacklink{
					Key: c.key, Title: c.title, PageURL: c.pageURL, Color: c.color, DistanceLabel: c.distLabel, RelationLabel: c.relation,
				})
				rtLabel := "Corridor"
				if c.routeType == catalog.RouteTypeLoop {
					rtLabel = "Loop"
				}
				routeLinks = append(routeLinks, render.PlaceRouteLink{
					RouteID: c.key.ID, Title: c.title, PageURL: c.pageURL, Color: c.color,
					DistanceLabel: c.distLabel, RouteTypeLabel: rtLabel, RelationLabel: c.relation,
				})
			}

			var coordPtr *catalog.Coordinate
			var pcatPtr *catalog.PlaceCategory
			var addr, hours, phone, website, photosURL *string
			if p.Place != nil {
				c := p.Place.Coordinates
				coordPtr = &c
				pc := p.Place.PlaceCategory
				pcatPtr = &pc
				addr, hours, phone, website, photosURL = p.Place.Address, p.Place.Hours, p.Place.Phone, p.Place.Website, p.Place.PhotosURL
			}
			var nearLinks []render.NearbyPlaceLink
			if p.Place != nil {
				type npCand struct {
					id    string
					title string
					cat   catalog.PlaceCategory
					dist  float64
				}
				var ncs []npCand
				for _, other := range places {
					if other.Key.ID == p.Key.ID || other.Place == nil {
						continue
					}
					d := export.HaversineDistanceM(p.Place.Coordinates, other.Place.Coordinates)
					if d <= 80467.2 {
						ncs = append(ncs, npCand{id: other.Key.ID, title: render.StripMarkdownInline(other.Title), cat: other.Place.PlaceCategory, dist: d})
					}
				}
				slices.SortFunc(ncs, func(a, b npCand) int {
					if a.dist < b.dist {
						return -1
					}
					if a.dist > b.dist {
						return 1
					}
					return strings.Compare(a.id, b.id)
				})
				if len(ncs) > 4 {
					ncs = ncs[:4]
				}
				for _, nc := range ncs {
					nearLinks = append(nearLinks, render.NearbyPlaceLink{
						Title: nc.title, PageURL: fmt.Sprintf("/places/%s/", nc.id),
						CategoryLabel: render.PlaceCategoryLabel(nc.cat),
						DistanceLabel: fmt.Sprintf("%.1f mi", nc.dist/1609.344),
					})
				}
			}

			detail := catalog.ObjectDetail{
				SchemaVersion:   1,
				Key:             p.Key,
				Title:           p.Title,
				Summary:         p.Summary,
				BodyHTML:        render.Markdown(p.BodyMarkdown),
				BodyMarkdown:    p.BodyMarkdown,
				Tags:            nonNilStrings(p.Tags),
				Sources:         nonNilSources(p.Sources),
				Photos:          photos,
				Related:         resolveRelated(p.Related, objByKey),
				Stops:           []catalog.StopDetail{},
				NearbyPlaces:    []catalog.NearbyPlace{},
				Bounds:          sum.Bounds,
				NearbyRoutes:    nonNilBacklinks(backlinks),
				NavigationLinks: export.NavigationLinksForObject(p),
				Coordinates:     coordPtr,
				PlaceCategory:   pcatPtr,
				Address:         addr,
				Town:            sum.Town,
				Hours:           hours,
				Phone:           phone,
				Website:         website,
				PhotosURL:       photosURL,
				AuthorNote:      p.AuthorNote,
				States:          p.States,
				State:           p.PrimaryState(),
				Region:          p.Region,
			}
			if err := writeJSON(staging, fmt.Sprintf("data/places/%s.json", p.Key.ID), detail, false); err != nil {
				return err
			}

			prev := placePrevMap[p.Key.ID]
			socialURL := ""
			previewURL := ""
			if prev.OGFilename != "" {
				previewURL = fmt.Sprintf("/social/places/%s", prev.FullFilename)
				if len(detail.Photos) > 0 && len(detail.Photos[0].Variants) > 0 {
					socialURL = baseURL + detail.Photos[0].Variants[len(detail.Photos[0].Variants)-1].URL
				} else {
					socialURL = fmt.Sprintf("%s/social/places/%s", baseURL, prev.OGFilename)
				}
			}
			htmlBytes, err := renderer.RenderPlacePage(branding, baseURL, &detail, stateCfg.Name, strings.ToUpper(stateCfg.Code), socialURL, previewURL, routeLinks, nearLinks)
			if err != nil {
				return err
			}
			if err := staging.writeFile(fmt.Sprintf("places/%s/index.html", p.Key.ID), htmlBytes); err != nil {
				return err
			}
			lm := ""
			if p.UpdatedOn != nil {
				lm = *p.UpdatedOn
			}
			placeEmits[i] = placeEmit{
				detail:  detail,
				sitemap: render.SitemapEntry{Loc: fmt.Sprintf("%s/places/%s/", baseURL, p.Key.ID), LastMod: lm},
			}
			return nil
		})
	}
	if err := pg.Wait(); err != nil {
		return nil, err
	}

	// Emit roads.
	var roadSitemap []render.SitemapEntry
	for _, rd := range roads {
		sum := summaryByKey[rd.Key]
		photos, err := processObjectPhotos(canonRoot, rd.Photos, mediaOutDir)
		if err != nil {
			return nil, err
		}
		geomURL := fmt.Sprintf("/data/geometry/roads/%s.geojson", rd.Key.ID)
		feat := map[string]any{"type": "Feature", "properties": map[string]any{"title": rd.Title}, "geometry": map[string]any{"type": "LineString", "coordinates": rd.Geometry}}
		if err := writeJSON(staging, strings.TrimPrefix(geomURL, "/"), feat, false); err != nil {
			return nil, err
		}
		ovFeat := map[string]any{"type": "Feature", "properties": map[string]any{"title": rd.Title}, "geometry": map[string]any{"type": "LineString", "coordinates": export.SimplifyOverview(rd.Geometry, export.DefaultOverviewToleranceM)}}
		if err := writeJSON(staging, fmt.Sprintf("data/overview/roads/%s.geojson", rd.Key.ID), ovFeat, false); err != nil {
			return nil, err
		}
		detail := catalog.ObjectDetail{
			SchemaVersion:   1,
			Key:             rd.Key,
			Title:           rd.Title,
			Summary:         rd.Summary,
			BodyHTML:        render.Markdown(rd.BodyMarkdown),
			BodyMarkdown:    rd.BodyMarkdown,
			Tags:            nonNilStrings(rd.Tags),
			Sources:         nonNilSources(rd.Sources),
			Photos:          photos,
			Related:         resolveRelated(rd.Related, objByKey),
			Stops:           []catalog.StopDetail{},
			NearbyPlaces:    []catalog.NearbyPlace{},
			Bounds:          sum.Bounds,
			NearbyRoutes:    []catalog.PlaceRouteBacklink{},
			NavigationLinks: export.NavigationLinksForObject(rd),
			AuthorNote:      rd.AuthorNote,
			GeometryURL:     &geomURL,
			States:          rd.States,
			State:           rd.PrimaryState(),
		}
		if err := writeJSON(staging, fmt.Sprintf("data/roads/%s.json", rd.Key.ID), detail, false); err != nil {
			return nil, err
		}
		htmlBytes, err := renderer.RenderRoadPage(branding, baseURL, &detail)
		if err != nil {
			return nil, err
		}
		if err := staging.writeFile(fmt.Sprintf("roads/%s/index.html", rd.Key.ID), htmlBytes); err != nil {
			return nil, err
		}
		lm := ""
		if rd.UpdatedOn != nil {
			lm = *rd.UpdatedOn
		}
		roadSitemap = append(roadSitemap, render.SitemapEntry{Loc: fmt.Sprintf("%s/roads/%s/", baseURL, rd.Key.ID), LastMod: lm})
	}

	// Copy state overlays to dist/data/overlays/{code}/{id}.geojson.
	for _, ov := range stateCfg.Overlays {
		if catalog.HasPathEscape(ov.Path) {
			continue
		}
		raw, err := os.ReadFile(filepath.Join(canonRoot, filepath.FromSlash(ov.Path)))
		if err != nil {
			return nil, fmt.Errorf("read overlay %s: %w", ov.Path, err)
		}
		if err := staging.writeFile(fmt.Sprintf("data/overlays/%s/%s.geojson", stateCfg.Code, ov.ID), raw); err != nil {
			return nil, err
		}
	}

	// Aggregate fuel stops & repair shops for this state.
	fuelFeats, metricsUpdated := buildFuelStopFeatures(routes, metrics)
	repairFeats, err := loadRepairShopFeatures(canonRoot, stateCfg.Code)
	if err != nil {
		return nil, err
	}

	routeDetails := make(map[string]catalog.ObjectDetail, len(routes))
	ovFeats := make([]map[string]any, 0, len(routeEmits))
	var sitemapEntries []render.SitemapEntry
	maxLastMod := ""
	for i, re := range routeEmits {
		routeDetails[routes[i].Key.ID] = re.detail
		ovFeats = append(ovFeats, re.overview)
		sitemapEntries = append(sitemapEntries, re.sitemap)
		if re.sitemap.LastMod > maxLastMod {
			maxLastMod = re.sitemap.LastMod
		}
	}
	placeDetails := make(map[string]catalog.ObjectDetail, len(places))
	for i, pe := range placeEmits {
		placeDetails[places[i].Key.ID] = pe.detail
		sitemapEntries = append(sitemapEntries, pe.sitemap)
		if pe.sitemap.LastMod > maxLastMod {
			maxLastMod = pe.sitemap.LastMod
		}
	}
	for _, se := range roadSitemap {
		sitemapEntries = append(sitemapEntries, se)
		if se.LastMod > maxLastMod {
			maxLastMod = se.LastMod
		}
	}
	slices.SortFunc(sitemapEntries, func(a, b render.SitemapEntry) int {
		return strings.Compare(a.Loc, b.Loc)
	})
	if err := staging.writeFile(fmt.Sprintf("sitemap-%s.xml", stateCfg.Code), []byte(render.StateSitemap(sitemapEntries))); err != nil {
		return nil, err
	}

	return &StateOutput{
		StateCode:      stateCfg.Code,
		StateConfig:    stateCfg,
		Objects:        stateObjs,
		Summaries:      stateIdx.Objects,
		RouteDetails:   routeDetails,
		PlaceDetails:   placeDetails,
		RoutePreviews:  routePrevMap,
		PlacePreviews:  placePrevMap,
		OverviewFeats:  ovFeats,
		FuelFeatures:   fuelFeats,
		RepairFeatures: repairFeats,
		Advisories:     advisories,
		SitemapEntries: sitemapEntries,
		MaxLastMod:     maxLastMod,
		MetricsUpdated: metricsUpdated,
		RouteCount:     len(routes),
		PlaceCount:     len(places),
		RoadCount:      len(roads),
	}, nil
}

// MergeGlobal merges all state outputs into global indexes, shared pages, Sitemap Index, UI, and PWA.
func MergeGlobal(
	ctx context.Context,
	canonRoot string,
	staging *StagingDir,
	cfg Config,
	siteCfg catalog.SiteConfig,
	branding render.SiteBranding,
	registry *catalog.StateRegistry,
	activeStates []catalog.StateConfig,
	stateOutputs []*StateOutput,
	cat *catalog.Collection,
	visiblePosts []catalog.BlogPost,
	renderer *render.Renderer,
	mapCacheDir, baseURL string,
	isProd bool,
) (Report, error) {
	var allObjects []catalog.Object
	var allSummaries []catalog.Summary
	allRouteDetails := make(map[string]catalog.ObjectDetail)
	allPlaceDetails := make(map[string]catalog.ObjectDetail)
	allRoutePreviews := make(map[string]media.Preview)
	allPlacePreviews := make(map[string]media.Preview)
	var allOverviewFeats []map[string]any
	var allFuelFeats []map[string]any
	var allRepairFeats []map[string]any
	var allAdvisories []catalog.ResolvedRoadAdvisory
	metricsUpdated := ""
	totalRoutes, totalPlaces, totalRoads := 0, 0, 0

	for _, so := range stateOutputs {
		allObjects = append(allObjects, so.Objects...)
		allSummaries = append(allSummaries, so.Summaries...)
		for k, v := range so.RouteDetails {
			allRouteDetails[k] = v
		}
		for k, v := range so.PlaceDetails {
			allPlaceDetails[k] = v
		}
		for k, v := range so.RoutePreviews {
			allRoutePreviews[k] = v
		}
		for k, v := range so.PlacePreviews {
			allPlacePreviews[k] = v
		}
		allOverviewFeats = append(allOverviewFeats, so.OverviewFeats...)
		allFuelFeats = append(allFuelFeats, so.FuelFeatures...)
		allRepairFeats = append(allRepairFeats, so.RepairFeatures...)
		allAdvisories = append(allAdvisories, so.Advisories...)
		if so.MetricsUpdated > metricsUpdated {
			metricsUpdated = so.MetricsUpdated
		}
		totalRoutes += so.RouteCount
		totalPlaces += so.PlaceCount
		totalRoads += so.RoadCount
	}

	slices.SortFunc(allSummaries, func(a, b catalog.Summary) int {
		if oa, ob := kindOrder(a.Key.Kind), kindOrder(b.Key.Kind); oa != ob {
			return oa - ob
		}
		return strings.Compare(a.Key.ID, b.Key.ID)
	})
	slices.SortFunc(allAdvisories, func(a, b catalog.ResolvedRoadAdvisory) int {
		return strings.Compare(a.ID, b.ID)
	})

	catalogIndex := catalog.Index{SchemaVersion: 1, Objects: nonNilSummaries(allSummaries)}
	if err := writeJSON(staging, "catalog-index.json", catalogIndex, false); err != nil {
		return Report{}, err
	}

	// manual-conditions.json + advisories_version hash.
	advPayload := catalog.ManualConditionsPayload{SchemaVersion: 1, Advisories: nonNilAdvisories(allAdvisories)}
	advBytes, err := json.Marshal(advPayload)
	if err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("data/manual-conditions.json", advBytes); err != nil {
		return Report{}, err
	}
	advSum := sha256.Sum256(advBytes)
	advisoriesVersion := hex.EncodeToString(advSum[:8])

	// data/overview/routes.geojson
	if err := writeJSON(staging, "data/overview/routes.geojson", map[string]any{"type": "FeatureCollection", "features": nonNilMaps(allOverviewFeats)}, false); err != nil {
		return Report{}, err
	}
	// data/fuel-stops.geojson
	if err := writeJSON(staging, "data/fuel-stops.geojson", map[string]any{"type": "FeatureCollection", "features": nonNilMaps(allFuelFeats)}, false); err != nil {
		return Report{}, err
	}
	// data/repair-shops.geojson
	if err := writeJSON(staging, "data/repair-shops.geojson", map[string]any{"type": "FeatureCollection", "features": nonNilMaps(allRepairFeats)}, false); err != nil {
		return Report{}, err
	}
	// data/states.json (Phase 1).
	statesManifest := export.BuildStatesManifest(registry)
	if err := writeJSON(staging, "data/states.json", statesManifest, false); err != nil {
		return Report{}, err
	}

	// Static assets in dist/static/.
	if err := staging.writeFile("static/"+render.SiteCSSFilename(), render.MinifiedSiteCSS()); err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("static/404-road-glide.avif", render.NotFoundImageAVIF); err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("static/404-road-glide.jpg", render.NotFoundImageJPG); err != nil {
		return Report{}, err
	}
	if siteCfg.StaticOverridesDir != nil && *siteCfg.StaticOverridesDir != "" {
		if err := copyStaticOverrides(canonRoot, staging.StagingPath, *siteCfg.StaticOverridesDir); err != nil {
			return Report{}, err
		}
	}

	// Overview and Alerts social JPEG previews (Phase 0.1).
	var previewRoutes []media.RoutePreviewInput
	for _, obj := range allObjects {
		if obj.Key.Kind != catalog.ObjectKindRoute || len(obj.Geometry) == 0 {
			continue
		}
		col := "#3c5064"
		if obj.Route != nil {
			col = obj.Route.Color
		}
		pts := make([][2]float64, len(obj.Geometry))
		for i, c := range obj.Geometry {
			pts[i] = [2]float64{c[0], c[1]}
		}
		previewRoutes = append(previewRoutes, media.RoutePreviewInput{Coords: pts, Color: col})
	}
	var filterBounds *catalog.StateBounds
	if len(activeStates) == 1 {
		b := activeStates[0].DefaultBounds
		filterBounds = &b
	}
	socialDir := filepath.Join(staging.StagingPath, "social")
	overviewPrev, err := media.RenderOverviewImage(ctx, previewRoutes, branding.RegionShort, filterBounds, socialDir, "overview", mapCacheDir, "global")
	if err != nil {
		return Report{}, fmt.Errorf("overview preview: %w", err)
	}
	var alertPins []media.AlertPin
	for _, a := range allAdvisories {
		if a.Lat != nil && a.Lon != nil {
			alertPins = append(alertPins, media.AlertPin{Coord: [2]float64{*a.Lon, *a.Lat}, IsClosure: a.Kind == "Z"})
		}
	}
	feedInfo := render.BuildStateFeedInfo(branding, activeStates)
	alertsPrev, err := media.RenderAlertsImage(ctx, previewRoutes, alertPins, branding.RegionShort+" Road Alerts", fmt.Sprintf("Live %s & County Closures · %s", feedInfo.LiveFeedShort, branding.RegionShort), socialDir, "alerts", mapCacheDir, "global")
	if err != nil {
		return Report{}, fmt.Errorf("alerts preview: %w", err)
	}

	// FCC cell dead zones & Census ZIPs (reusing caches offline-first).
	fccBytes, fccMeta, err := export.EnsureFCCZonesCache(ctx, filepath.Join(canonRoot, ".cache", "fcc-coverage"), cat.Objects)
	if err != nil {
		return Report{}, fmt.Errorf("fcc dead zones: %w", err)
	}
	if err := staging.writeFile("data/cell-dead-zones.geojson", fccBytes); err != nil {
		return Report{}, err
	}
	zipsBytes, zipsMeta, err := export.EnsureZIPCache(ctx, filepath.Join(canonRoot, ".cache", "census-zips"), activeStates)
	if err != nil {
		return Report{}, fmt.Errorf("census zips: %w", err)
	}
	if err := staging.writeFile("data/zips.json", zipsBytes); err != nil {
		return Report{}, err
	}

	// Site config JSON (disables analytics outside production).
	pubAnalytics := siteCfg.Analytics
	if !isProd {
		pubAnalytics.Enabled = false
		pubAnalytics.MeasurementID = nil
	}
	var apiBase any
	if siteCfg.APIBaseURL != nil {
		apiBase = *siteCfg.APIBaseURL
	}
	pubCfgObj := map[string]any{
		"environment":        cfg.Environment,
		"analytics":          pubAnalytics,
		"api_base_url":       apiBase,
		"advisories_version": advisoriesVersion,
	}
	configJSONBytes, err := json.Marshal(pubCfgObj)
	if err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("data/site-config.json", configJSONBytes); err != nil {
		return Report{}, err
	}

	// Search index.
	searchIdx := export.BuildSearchIndex(catalogIndex, allAdvisories, visiblePosts, registry)
	if err := writeJSON(staging, "search-index.json", searchIdx, false); err != nil {
		return Report{}, err
	}

	// Blog pages, RSS, JSON.
	defaultAuthor := "Ride Atlas"
	if siteCfg.DefaultAuthor != nil && strings.TrimSpace(*siteCfg.DefaultAuthor) != "" {
		defaultAuthor = strings.TrimSpace(*siteCfg.DefaultAuthor)
	}
	postSummaries := make([]catalog.BlogPostSummary, 0, len(visiblePosts))
	postCards := make([]render.PostCardView, 0, len(visiblePosts))
	objByKey := make(map[catalog.ObjectKey]*catalog.Object, len(allObjects))
	for i := range allObjects {
		objByKey[allObjects[i].Key] = &allObjects[i]
	}
	sumByKey := make(map[catalog.ObjectKey]catalog.Summary, len(allSummaries))
	for _, s := range allSummaries {
		sumByKey[s.Key] = s
	}
	mediaOutDir := filepath.Join(staging.StagingPath, "media")
	var blogSitemap []render.SitemapEntry
	blogLastMod := ""
	for _, post := range visiblePosts {
		author := defaultAuthor
		if post.Author != nil && strings.TrimSpace(*post.Author) != "" {
			author = strings.TrimSpace(*post.Author)
		}
		var coverOut *catalog.OutputPhoto
		var coverView *render.CoverPhotoView
		ogCoverURL := fmt.Sprintf("%s/social/%s", baseURL, overviewPrev.OGFilename)
		if post.CoverPhoto != nil {
			processed, err := media.ProcessImage(canonRoot, *post.CoverPhoto, mediaOutDir)
			if err != nil {
				return Report{}, err
			}
			coverOut = &processed
			if len(processed.Variants) > 0 {
				last := processed.Variants[len(processed.Variants)-1]
				caption := processed.Credit
				if processed.Rights != "" {
					if caption != "" {
						caption += " (" + processed.Rights + ")"
					} else {
						caption = processed.Rights
					}
				}
				coverView = &render.CoverPhotoView{Src: last.URL, Alt: processed.Alt, Caption: caption}
				ogCoverURL = baseURL + last.URL
			}
		} else if len(post.RelatedRoutes) > 0 {
			if prev, ok := allRoutePreviews[post.RelatedRoutes[0]]; ok && prev.OGFilename != "" {
				ogCoverURL = fmt.Sprintf("%s/social/routes/%s", baseURL, prev.OGFilename)
			}
		}

		bodyHTML := render.Markdown(post.BodyMarkdown)
		pSum := catalog.BlogPostSummary{
			ID: post.ID, Kind: post.Kind, Title: post.Title, Summary: post.Summary,
			Author: &author, PublishedOn: post.PublishedOn, UpdatedOn: post.UpdatedOn,
			ExpiresOn: post.ExpiresOn, Pinned: post.Pinned, Draft: post.Draft,
			URL: fmt.Sprintf("/blog/%s/", post.ID), RelatedRoutes: nonNilStrings(post.RelatedRoutes),
			RelatedPlaces: nonNilStrings(post.RelatedPlaces), Tags: nonNilStrings(post.Tags),
		}
		postSummaries = append(postSummaries, pSum)
		pDetail := catalog.BlogPostDetail{
			SchemaVersion: 1, ID: post.ID, Kind: post.Kind, Title: post.Title, Summary: post.Summary,
			Author: &author, PublishedOn: post.PublishedOn, UpdatedOn: post.UpdatedOn,
			ExpiresOn: post.ExpiresOn, Pinned: post.Pinned, Draft: post.Draft,
			URL: fmt.Sprintf("/blog/%s/", post.ID), RelatedRoutes: nonNilStrings(post.RelatedRoutes),
			RelatedPlaces: nonNilStrings(post.RelatedPlaces), Tags: nonNilStrings(post.Tags),
			CoverPhoto: coverOut, BodyMarkdown: post.BodyMarkdown, BodyHTML: bodyHTML,
		}
		if err := writeJSON(staging, fmt.Sprintf("data/posts/%s.json", post.ID), pDetail, false); err != nil {
			return Report{}, err
		}

		var relRoutes []render.BlogRelatedRoute
		for _, rid := range post.RelatedRoutes {
			if o, ok := objByKey[catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: rid}]; ok {
				dist, col := 0.0, "#334155"
				if o.Route != nil {
					dist, col = o.Route.DistanceMi, o.Route.Color
				}
				relRoutes = append(relRoutes, render.BlogRelatedRoute{
					ID: rid, Title: render.StripMarkdownInline(o.Title), Color: col,
					DistanceLabel: fmt.Sprintf("%.1f mi", dist), PageURL: fmt.Sprintf("/routes/%s/", rid),
					MapURL: fmt.Sprintf("/map/?kind=route&id=%s", rid),
				})
			}
		}
		var relPlaces []render.BlogRelatedPlace
		for _, pid := range post.RelatedPlaces {
			if o, ok := objByKey[catalog.ObjectKey{Kind: catalog.ObjectKindPlace, ID: pid}]; ok {
				relPlaces = append(relPlaces, render.BlogRelatedPlace{
					Title: render.StripMarkdownInline(o.Title), PageURL: fmt.Sprintf("/places/%s/", pid),
					MapURL: fmt.Sprintf("/map/?kind=place&id=%s", pid),
				})
			}
		}
		postHTML, err := renderer.RenderBlogPost(branding, baseURL, post, bodyHTML, author, ogCoverURL, coverView, relRoutes, relPlaces)
		if err != nil {
			return Report{}, err
		}
		if err := staging.writeFile(fmt.Sprintf("blog/%s/index.html", post.ID), postHTML); err != nil {
			return Report{}, err
		}
		postCards = append(postCards, render.PostCardView{
			ID: post.ID, Title: post.Title, Summary: post.Summary, Author: author,
			KindLabel: post.Kind.Label(), KindSlug: string(post.Kind),
			IsAnnouncement: post.Kind == catalog.PostKindAnnouncement,
			Pinned:         post.Pinned, Draft: post.Draft,
			PublishedOn: post.PublishedOn, PublishedHuman: render.FormatHumanDate(post.PublishedOn),
			ReadingTimeMin: render.ComputeReadingTimeMin(post.BodyMarkdown),
			URL:            fmt.Sprintf("/blog/%s/", post.ID),
		})
		lm := post.PublishedOn
		if post.UpdatedOn != nil && *post.UpdatedOn > lm {
			lm = *post.UpdatedOn
		}
		if lm > blogLastMod {
			blogLastMod = lm
		}
		blogSitemap = append(blogSitemap, render.SitemapEntry{Loc: fmt.Sprintf("%s/blog/%s/", baseURL, post.ID), LastMod: lm})
	}
	if err := writeJSON(staging, "data/posts-index.json", postSummaries, false); err != nil {
		return Report{}, err
	}
	blogIdxHTML, err := renderer.RenderBlogIndex(branding, baseURL, postCards)
	if err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("blog/index.html", blogIdxHTML); err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("blog/feed.xml", []byte(render.BlogRSS(baseURL, branding, visiblePosts))); err != nil {
		return Report{}, err
	}

	// Build route directory cards & featured cards.
	var routeCards []render.FeaturedRouteCard
	routeThumbs := make(map[string]string)
	for _, s := range allSummaries {
		if s.Key.Kind != catalog.ObjectKindRoute {
			continue
		}
		o := objByKey[s.Key]
		prev := allRoutePreviews[s.Key.ID]
		idx := len(routeCards)
		card := routeCardFromObject(*o, s, prev, idx >= 2, idx == 0)
		routeCards = append(routeCards, card)
		routeThumbs[s.Key.ID] = card.CardImageURL
	}
	firstRouteOG := ""
	if len(routeCards) > 0 {
		firstRouteOG = fmt.Sprintf("%s/social/routes/%s", baseURL, allRoutePreviews[routeCards[0].ID].OGFilename)
	}
	totalRoutePages := max(1, (len(routeCards)+render.RoutesPerPage-1)/render.RoutesPerPage)
	var routePageSitemap []render.SitemapEntry
	for p := 1; p <= totalRoutePages; p++ {
		start := (p - 1) * render.RoutesPerPage
		end := min(start+render.RoutesPerPage, len(routeCards))
		routesIdxHTML, err := renderer.RenderRoutesIndex(branding, baseURL, firstRouteOG, p, totalRoutePages, len(routeCards), routeCards[start:end])
		if err != nil {
			return Report{}, err
		}
		outPath := "routes/index.html"
		if p > 1 {
			outPath = fmt.Sprintf("routes/page/%d/index.html", p)
			routePageSitemap = append(routePageSitemap, render.SitemapEntry{Loc: fmt.Sprintf("%s/routes/page/%d/", baseURL, p)})
		}
		if err := staging.writeFile(outPath, routesIdxHTML); err != nil {
			return Report{}, err
		}
	}

	// Build places directory pagination (24 per page).
	var allPlaceCards []render.PlaceDirectoryCard
	placeThumbs := make(map[string]string)
	catCounts := make(map[catalog.PlaceCategory]int)
	catThumb := make(map[catalog.PlaceCategory]string)
	for _, s := range allSummaries {
		if s.Key.Kind != catalog.ObjectKindPlace {
			continue
		}
		prev := allPlacePreviews[s.Key.ID]
		thumb := ""
		if prev.CardFilename != "" {
			thumb = "/social/places/" + prev.CardFilename
			placeThumbs[s.Key.ID] = thumb
		}
		catLabel := "Other"
		if s.PlaceCategory != nil {
			catLabel = render.PlaceCategoryLabel(*s.PlaceCategory)
			catCounts[*s.PlaceCategory]++
			if catThumb[*s.PlaceCategory] == "" && thumb != "" {
				catThumb[*s.PlaceCategory] = thumb
			}
		}
		town := ""
		if s.Town != nil {
			town = *s.Town
		}
		allPlaceCards = append(allPlaceCards, render.PlaceDirectoryCard{
			ID: s.Key.ID, Title: render.StripMarkdownInline(s.Title), Summary: s.Summary,
			CategoryLabel: catLabel, Town: town, PageURL: s.PageURL,
			MapURL: fmt.Sprintf("/map/?kind=place&id=%s", s.Key.ID), ThumbURL: thumb,
		})
	}
	totalPages := max(1, (len(allPlaceCards)+render.PlacesPerPage-1)/render.PlacesPerPage)
	var placePageSitemap []render.SitemapEntry
	for p := 1; p <= totalPages; p++ {
		start := (p - 1) * render.PlacesPerPage
		end := min(start+render.PlacesPerPage, len(allPlaceCards))
		htmlBytes, err := renderer.RenderPlacesIndex(branding, baseURL, p, totalPages, len(allPlaceCards), allPlaceCards[start:end])
		if err != nil {
			return Report{}, err
		}
		outPath := "places/index.html"
		if p > 1 {
			outPath = fmt.Sprintf("places/page/%d/index.html", p)
			placePageSitemap = append(placePageSitemap, render.SitemapEntry{Loc: fmt.Sprintf("%s/places/page/%d/", baseURL, p)})
		}
		if err := staging.writeFile(outPath, htmlBytes); err != nil {
			return Report{}, err
		}
	}

	// Featured routes for home page.
	featuredIDs := siteCfg.FeaturedRoutes
	if len(featuredIDs) == 0 && len(activeStates) == 1 {
		featuredIDs = activeStates[0].FeaturedRoutes
	}
	var featuredCards []render.FeaturedRouteCard
	for _, fid := range featuredIDs {
		for _, c := range routeCards {
			if c.ID == fid {
				featuredCards = append(featuredCards, c)
				break
			}
		}
	}
	if len(featuredCards) == 0 && len(routeCards) > 0 {
		featuredCards = routeCards[:min(4, len(routeCards))]
	}
	var highlights []render.PlaceCategoryHighlight
	for cat, cnt := range catCounts {
		if cnt == 0 {
			continue
		}
		desc := ""
		if cat == catalog.PlaceCategoryFilm {
			desc = "Movie & TV filming sites"
		}
		highlights = append(highlights, render.PlaceCategoryHighlight{
			Label:       render.PlaceCategoryLabel(cat),
			Description: desc,
			Count:       cnt,
			MapURL:      fmt.Sprintf("/map/?tab=places&pcat=%s", cat),
			ThumbURL:    catThumb[cat],
		})
	}
	slices.SortFunc(highlights, func(a, b render.PlaceCategoryHighlight) int {
		return strings.Compare(a.Label, b.Label)
	})
	recentPosts := postCards[:min(3, len(postCards))]

	// Alerts page.
	alertsHTML, err := renderer.RenderAlertsPage(
		branding, feedInfo, baseURL,
		fmt.Sprintf("%s/social/%s", baseURL, alertsPrev.OGFilename),
		fmt.Sprintf("/social/%s", alertsPrev.FullFilename),
		allAdvisories,
	)
	if err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("alerts/index.html", alertsHTML); err != nil {
		return Report{}, err
	}

	// Utility pages.
	thumbsJSON := render.SerializeInlineJSON(map[string]any{"routes": routeThumbs, "places": placeThumbs})
	utilPages := []struct {
		path string
		fn   func() ([]byte, error)
	}{
		{"404.html", func() ([]byte, error) { return renderer.RenderNotFound(branding) }},
		{"about/index.html", func() ([]byte, error) { return renderer.RenderAbout(branding, feedInfo, baseURL) }},
		{"sources/index.html", func() ([]byte, error) { return renderer.RenderSources(branding, feedInfo, baseURL) }},
		{"how-to-use-gpx/index.html", func() ([]byte, error) { return renderer.RenderHowToUseGPX(branding, feedInfo, baseURL) }},
		{"links/index.html", func() ([]byte, error) { return renderer.RenderLinks(branding, feedInfo, baseURL) }},
		{"privacy/index.html", func() ([]byte, error) { return renderer.RenderPrivacy(branding, baseURL) }},
		{"bookmarks/index.html", func() ([]byte, error) { return renderer.RenderBookmarks(branding, baseURL, thumbsJSON) }},
	}
	for _, up := range utilPages {
		data, err := up.fn()
		if err != nil {
			return Report{}, err
		}
		if err := staging.writeFile(up.path, data); err != nil {
			return Report{}, err
		}
	}

	// Compose UI (optional uiDir).
	var ui UIAssets
	if cfg.UIDir != "" {
		ui, err = ComposeUI(canonRoot, cfg.UIDir, staging)
		if err != nil {
			return Report{}, err
		}
		var rLinks, rdLinks, pLinks []render.RootCatalogLink
		for _, s := range allSummaries {
			link := render.RootCatalogLink{Title: render.StripMarkdownInline(s.Title), Summary: s.Summary, URL: s.PageURL}
			switch s.Key.Kind {
			case catalog.ObjectKindRoute:
				rLinks = append(rLinks, link)
			case catalog.ObjectKindRoad:
				rdLinks = append(rdLinks, link)
			case catalog.ObjectKindPlace:
				pLinks = append(pLinks, link)
			}
		}
		rootMapHTML, err := renderer.RenderRootMap(branding, feedInfo, baseURL, ui.HeadAssets, string(configJSONBytes), rLinks, rdLinks, pLinks)
		if err != nil {
			return Report{}, err
		}
		if err := staging.writeFile("map/index.html", rootMapHTML); err != nil {
			return Report{}, err
		}
	}

	// Home page (with non-blocking /app/*.css).
	homeHTML, err := renderer.RenderHome(
		branding, feedInfo, baseURL,
		fmt.Sprintf("%s/social/%s", baseURL, overviewPrev.OGFilename),
		fmt.Sprintf("/social/%s", overviewPrev.FullFilename),
		string(configJSONBytes), ui.NonBlockingHead,
		totalRoutes, totalPlaces, len(allAdvisories),
		featuredCards, highlights, recentPosts,
	)
	if err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("index.html", homeHTML); err != nil {
		return Report{}, err
	}

	// Rewrite unhashed script URLs to fingerprinted URLs across all HTML pages.
	if err := RewriteHTMLScriptURLs(staging.StagingPath, ui); err != nil {
		return Report{}, err
	}

	// Sitemap Index (Phase 1): sitemap-global.xml + sitemap-{code}.xml + sitemap.xml.
	globalEntries := []render.SitemapEntry{
		{Loc: baseURL + "/"},
		{Loc: baseURL + "/map/"},
		{Loc: baseURL + "/routes/"},
	}
	globalEntries = append(globalEntries, routePageSitemap...)
	globalEntries = append(globalEntries, render.SitemapEntry{Loc: baseURL + "/places/"})
	globalEntries = append(globalEntries, placePageSitemap...)
	globalEntries = append(globalEntries,
		render.SitemapEntry{Loc: baseURL + "/alerts/"},
		render.SitemapEntry{Loc: baseURL + "/blog/", LastMod: blogLastMod},
		render.SitemapEntry{Loc: baseURL + "/about/"},
		render.SitemapEntry{Loc: baseURL + "/how-to-use-gpx/"},
		render.SitemapEntry{Loc: baseURL + "/links/"},
		render.SitemapEntry{Loc: baseURL + "/sources/"},
		render.SitemapEntry{Loc: baseURL + "/privacy/"},
	)
	globalEntries = append(globalEntries, blogSitemap...)
	if err := staging.writeFile("sitemap-global.xml", []byte(render.GlobalSitemap(globalEntries))); err != nil {
		return Report{}, err
	}
	indexEntries := []render.SitemapIndexEntry{{Loc: baseURL + "/sitemap-global.xml", LastMod: blogLastMod}}
	for _, so := range stateOutputs {
		indexEntries = append(indexEntries, render.SitemapIndexEntry{
			Loc:     fmt.Sprintf("%s/sitemap-%s.xml", baseURL, so.StateCode),
			LastMod: so.MaxLastMod,
		})
	}
	if err := staging.writeFile("sitemap.xml", []byte(render.SitemapIndex(indexEntries))); err != nil {
		return Report{}, err
	}
	if err := staging.writeFile("robots.txt", []byte(render.RobotsTxt(baseURL, isProd))); err != nil {
		return Report{}, err
	}

	// build-info.json.
	var metricsUpdPtr *string
	if metricsUpdated != "" {
		metricsUpdPtr = &metricsUpdated
	}
	var gitSHAPtr *string
	if cfg.GitSHA != "" {
		gitSHAPtr = &cfg.GitSHA
	}
	buildInfo := map[string]any{
		"route_count":    totalRoutes,
		"place_count":    totalPlaces,
		"post_count":     len(visiblePosts),
		"advisory_count": len(allAdvisories),
		"environment":    cfg.Environment,
		"git_sha":        gitSHAPtr,
		"datasets": map[string]any{
			"fcc_h3_zones":             fccMeta,
			"census_tx_zips":           zipsMeta,
			"route_metrics_updated_on": metricsUpdPtr,
		},
	}
	if err := writeJSON(staging, "build-info.json", buildInfo, true); err != nil {
		return Report{}, err
	}

	// PWA (Phase 0.3: ComputeSiteVersion excludes /social/* and /downloads/*).
	siteVersion := ""
	if siteCfg.PWA.Enabled {
		for _, spec := range []struct {
			name     string
			size     int
			maskable bool
		}{
			{"icons/icon-192.png", 192, false},
			{"icons/icon-512.png", 512, false},
			{"icons/icon-maskable-192.png", 192, true},
			{"icons/icon-maskable-512.png", 512, true},
		} {
			iconBytes, err := export.GenerateBrandIcon(spec.size, spec.maskable)
			if err != nil {
				return Report{}, err
			}
			if err := staging.writeFile(spec.name, iconBytes); err != nil {
				return Report{}, err
			}
		}
		manifestBytes, err := export.RenderManifestWebmanifest(branding.SiteTitle)
		if err != nil {
			return Report{}, err
		}
		if err := staging.writeFile("manifest.webmanifest", append(manifestBytes, '\n')); err != nil {
			return Report{}, err
		}

		// Per-route offline packs.
		routeIDs := make([]string, 0, len(allRouteDetails))
		for id := range allRouteDetails {
			routeIDs = append(routeIDs, id)
		}
		slices.Sort(routeIDs)
		packs := make([]export.OfflinePackRef, 0, len(routeIDs))
		for _, id := range routeIDs {
			pack := export.BuildRouteOfflinePack(staging.StagingPath, allRouteDetails[id], allPlaceDetails)
			rel := fmt.Sprintf("data/offline/routes/%s.json", id)
			if err := writeJSON(staging, rel, pack, true); err != nil {
				return Report{}, err
			}
			packs = append(packs, export.OfflinePackRef{Key: pack.Key, ManifestURL: "/" + rel})
		}

		siteVersion, err = export.ComputeSiteVersion(staging.StagingPath)
		if err != nil {
			return Report{}, err
		}
		shellURLs := []string{
			"/", "/map/", "/routes/", "/places/", "/blog/", "/about/", "/sources/",
			"/links/", "/bookmarks/", "/alerts/", render.SiteCSSURL(), "/data/posts-index.json",
			"/catalog-index.json", "/manifest.webmanifest", "/data/site-config.json", "/privacy/",
			"/icons/icon-192.png", "/icons/icon-512.png", "/icons/icon-maskable-192.png", "/icons/icon-maskable-512.png",
		}
		shellURLs = append(shellURLs, ui.AppURLs...)
		slices.Sort(shellURLs)
		shellURLs = slices.Compact(shellURLs)
		shellRes := make([]export.OfflineResource, 0, len(shellURLs))
		for _, u := range shellURLs {
			if r, ok := export.HashStagingFile(staging.StagingPath, u); ok {
				shellRes = append(shellRes, r)
			}
		}
		offlineManifest := export.GlobalOfflineManifest{
			SchemaVersion: 1,
			SiteVersion:   siteVersion,
			Shell:         shellRes,
			Packs:         packs,
		}
		if err := writeJSON(staging, "offline-manifest.json", offlineManifest, true); err != nil {
			return Report{}, err
		}
		swBytes, err := export.RenderServiceWorkerJS(siteVersion, shellURLs)
		if err != nil {
			return Report{}, err
		}
		if err := staging.writeFile("service-worker.js", swBytes); err != nil {
			return Report{}, err
		}
	}

	codes := make([]string, len(activeStates))
	for i, s := range activeStates {
		codes[i] = s.Code
	}
	return Report{
		Environment:   cfg.Environment,
		ActiveStates:  codes,
		RouteCount:    totalRoutes,
		PlaceCount:    totalPlaces,
		RoadCount:     totalRoads,
		PostCount:     len(visiblePosts),
		AdvisoryCount: len(allAdvisories),
		SiteVersion:   siteVersion,
	}, nil
}

type placeBacklinkCand struct {
	key       catalog.ObjectKey
	title     string
	pageURL   string
	color     string
	distLabel string
	routeType catalog.RouteType
	relation  string
	isStop    bool
	distanceM float64
}

func routeCardFromObject(obj catalog.Object, sum catalog.Summary, prev media.Preview, lazy, eagerHigh bool) render.FeaturedRouteCard {
	cat, col, dist, rtLabel := "", "#334155", 0.0, "Corridor"
	if obj.Route != nil {
		cat, col, dist = obj.Route.Category, obj.Route.Color, obj.Route.DistanceMi
		if obj.Route.RouteType == catalog.RouteTypeLoop {
			rtLabel = "Loop"
		}
	}
	startLabel := ""
	if sum.StartLabel != nil {
		startLabel = *sum.StartLabel
	}
	return render.FeaturedRouteCard{
		ID:                obj.Key.ID,
		Title:             render.StripMarkdownInline(obj.Title),
		Summary:           obj.Summary,
		Category:          cat,
		Color:             col,
		DistanceLabel:     fmt.Sprintf("%.1f mi", dist),
		EstimatedRideTime: render.FormatRideTime(sum.EstimatedRideTimeMin),
		RouteTypeLabel:    rtLabel,
		StartLabel:        startLabel,
		PageURL:           fmt.Sprintf("/routes/%s/", obj.Key.ID),
		MapURL:            fmt.Sprintf("/map/?kind=route&id=%s", obj.Key.ID),
		GPXURL:            fmt.Sprintf("/downloads/routes/%s.gpx", obj.Key.ID),
		CardImageURL:      "/social/routes/" + prev.CardFilename,
		FullImageURL:      "/social/routes/" + prev.FullFilename,
		LazyImage:         lazy,
		EagerHighPriority: eagerHigh,
	}
}

func processObjectPhotos(canonRoot string, photos []catalog.Photo, mediaOutDir string) ([]catalog.OutputPhoto, error) {
	if len(photos) == 0 {
		return []catalog.OutputPhoto{}, nil
	}
	out := make([]catalog.OutputPhoto, 0, len(photos))
	for _, ph := range photos {
		processed, err := media.ProcessImage(canonRoot, ph, mediaOutDir)
		if err != nil {
			return nil, err
		}
		out = append(out, processed)
	}
	return out, nil
}

func resolveRelated(keys []catalog.ObjectKey, byKey map[catalog.ObjectKey]*catalog.Object) []catalog.RelatedObject {
	out := make([]catalog.RelatedObject, 0, len(keys))
	for _, k := range keys {
		o, ok := byKey[k]
		if !ok {
			continue
		}
		plural := string(k.Kind) + "s"
		out = append(out, catalog.RelatedObject{
			Key:     k,
			Title:   o.Title,
			PageURL: fmt.Sprintf("/%s/%s/", plural, k.ID),
		})
	}
	return out
}

func buildFuelStopFeatures(routes []*catalog.Object, metrics catalog.RouteMetricsFile) ([]map[string]any, string) {
	type agg struct {
		stop    catalog.FuelStop
		routes  []string
		updated string
	}
	var kept []agg
	maxUpdated := ""
	for _, r := range routes {
		entry, ok := metrics.Routes[r.Key.ID]
		if !ok {
			continue
		}
		for _, d := range []string{
			updatedStrElev(entry.Elevation),
			updatedStrFuel(entry.Fuel),
			updatedStrSurf(entry.Surface),
			updatedStrWater(entry.WaterCrossings),
			updatedStrCov(entry.Coverage),
		} {
			if d > maxUpdated {
				maxUpdated = d
			}
		}
		if entry.Fuel == nil {
			continue
		}
		for _, stop := range entry.Fuel.Stops {
			label := fmt.Sprintf("%s (mi %.1f)", r.Title, stop.Mile)
			matched := false
			for i := range kept {
				dx := (stop.Coordinates[0] - kept[i].stop.Coordinates[0]) * 96000.0
				dy := (stop.Coordinates[1] - kept[i].stop.Coordinates[1]) * 110540.0
				if math.Hypot(dx, dy) <= 90.0 {
					kept[i].routes = append(kept[i].routes, label)
					matched = true
					break
				}
			}
			if !matched {
				kept = append(kept, agg{stop: stop, routes: []string{label}, updated: entry.Fuel.UpdatedOn})
			}
		}
	}
	feats := make([]map[string]any, 0, len(kept))
	for _, a := range kept {
		s := a.stop
		summary := strings.Join(a.routes, " · ")
		if len(a.routes) > 3 {
			summary = fmt.Sprintf("%s · %s +%d more", a.routes[0], a.routes[1], len(a.routes)-2)
		}
		var osmURL any
		if s.OSMID != nil && *s.OSMID != "" {
			osmURL = "https://www.openstreetmap.org/" + *s.OSMID
		}
		feats = append(feats, map[string]any{
			"type": "Feature",
			"geometry": map[string]any{
				"type":        "Point",
				"coordinates": s.Coordinates,
			},
			"properties": map[string]any{
				"id":             catalog.FuelStopSlugID(s),
				"name":           s.Name,
				"brand":          s.Brand,
				"address":        s.Address,
				"description":    s.Description,
				"note":           s.Note,
				"routes_summary": summary,
				"maps_url":       s.MapsURL,
				"place_url":      s.PlaceURL,
				"osm_url":        osmURL,
				"source":         s.Source,
				"updated_on":     a.updated,
			},
		})
	}
	return feats, maxUpdated
}

func loadRepairShopFeatures(canonRoot, stateCode string) ([]map[string]any, error) {
	cand := filepath.Join(canonRoot, "content", "states", stateCode, "repair-shops.geojson")
	if !fileExists(cand) {
		return []map[string]any{}, nil
	}
	raw, err := os.ReadFile(cand)
	if err != nil {
		return nil, err
	}
	var fc struct {
		Features []map[string]any `json:"features"`
	}
	if err := json.Unmarshal(raw, &fc); err != nil {
		return nil, err
	}
	stUpper := strings.ToUpper(stateCode)
	for _, f := range fc.Features {
		props, _ := f["properties"].(map[string]any)
		if props == nil {
			continue
		}
		if mu, _ := props["maps_url"].(string); strings.TrimSpace(mu) != "" {
			continue
		}
		geom, _ := f["geometry"].(map[string]any)
		if geom == nil {
			continue
		}
		coords, _ := geom["coordinates"].([]any)
		if len(coords) < 2 {
			continue
		}
		lon, ok1 := coords[0].(float64)
		lat, ok2 := coords[1].(float64)
		if !ok1 || !ok2 {
			continue
		}
		name, _ := props["name"].(string)
		town, _ := props["town"].(string)
		q := fmt.Sprintf("%.6f,%.6f", lat, lon)
		if strings.TrimSpace(name) != "" && strings.TrimSpace(town) != "" {
			q = strings.TrimSpace(name) + " " + strings.TrimSpace(town) + " " + stUpper
		} else if strings.TrimSpace(name) != "" {
			q = strings.TrimSpace(name)
		}
		props["maps_url"] = fmt.Sprintf("https://www.google.com/maps/search/%s/@%.6f,%.6f,18z", url.PathEscape(q), lat, lon)
	}
	return fc.Features, nil
}

func copyStaticOverrides(canonRoot, stagingRoot, relDir string) error {
	if catalog.HasPathEscape(relDir) {
		return fmt.Errorf("static_overrides_dir escapes root: %q", relDir)
	}
	src := filepath.Join(canonRoot, filepath.FromSlash(relDir))
	if !dirExists(src) {
		return nil
	}
	dstBase := filepath.Join(stagingRoot, "static")
	return filepath.WalkDir(src, func(p string, d fs.DirEntry, err error) error {
		if err != nil || p == src {
			return err
		}
		if d.Type()&os.ModeSymlink != 0 {
			return fmt.Errorf("symlink rejected in static_overrides_dir: %s", p)
		}
		rel, err := filepath.Rel(src, p)
		if err != nil {
			return err
		}
		dst := filepath.Join(dstBase, rel)
		if d.IsDir() {
			return os.MkdirAll(dst, 0o755)
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
			return err
		}
		return os.WriteFile(dst, data, 0o644)
	})
}

func writeJSON(staging *StagingDir, relPath string, v any, pretty bool) error {
	var data []byte
	var err error
	if pretty {
		data, err = json.MarshalIndent(v, "", "  ")
		data = append(data, '\n')
	} else {
		data, err = json.Marshal(v)
	}
	if err != nil {
		return err
	}
	return staging.writeFile(relPath, data)
}

func firstErrorDiag(label string, diags []catalog.Diagnostic) error {
	for _, d := range diags {
		if d.Severity == catalog.SeverityError {
			return fmt.Errorf("%s: %s (%s): %s", label, d.Code, d.File, d.Message)
		}
	}
	return nil
}

func kindOrder(k catalog.ObjectKind) int {
	switch k {
	case catalog.ObjectKindRoute:
		return 0
	case catalog.ObjectKindRoad:
		return 1
	case catalog.ObjectKindPlace:
		return 2
	default:
		return 3
	}
}

func nonNilStrings(s []string) []string {
	if s == nil {
		return []string{}
	}
	return s
}

func nonNilSources(s []catalog.Source) []catalog.Source {
	if s == nil {
		return []catalog.Source{}
	}
	return s
}

func nonNilBacklinks(s []catalog.PlaceRouteBacklink) []catalog.PlaceRouteBacklink {
	if s == nil {
		return []catalog.PlaceRouteBacklink{}
	}
	return s
}

func nonNilSummaries(s []catalog.Summary) []catalog.Summary {
	if s == nil {
		return []catalog.Summary{}
	}
	return s
}

func nonNilAdvisories(s []catalog.ResolvedRoadAdvisory) []catalog.ResolvedRoadAdvisory {
	if s == nil {
		return []catalog.ResolvedRoadAdvisory{}
	}
	return s
}

func nonNilMaps(s []map[string]any) []map[string]any {
	if s == nil {
		return []map[string]any{}
	}
	return s
}

func updatedStrElev(e *catalog.RouteElevation) string {
	if e == nil {
		return ""
	}
	return e.UpdatedOn
}
func updatedStrFuel(f *catalog.RouteFuel) string {
	if f == nil {
		return ""
	}
	return f.UpdatedOn
}
func updatedStrSurf(s *catalog.RouteSurface) string {
	if s == nil {
		return ""
	}
	return s.UpdatedOn
}
func updatedStrWater(w *catalog.RouteWaterCrossings) string {
	if w == nil {
		return ""
	}
	return w.UpdatedOn
}
func updatedStrCov(c *catalog.RouteCoverage) string {
	if c == nil {
		return ""
	}
	return c.UpdatedOn
}
