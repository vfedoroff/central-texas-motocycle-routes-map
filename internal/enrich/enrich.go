package enrich

import (
	"context"
	"fmt"
	"net/http"
	"slices"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

// Options controls which routes and telemetry layers are refreshed by EnrichRoutes.
type Options struct {
	Routes []string
	Force  bool
	Only   string // "", "all", "elevation", "osm", "coverage"
	State  string
}

// Report summarizes an EnrichRoutes run.
type Report struct {
	Updated     int `json:"updated"`
	Skipped     int `json:"skipped"`
	TotalRoutes int `json:"total_routes"`
}

// StateEnricher is the extension point for future state-specific offline enrichment datasets.
type StateEnricher interface {
	StateCode() string
	Enrich(ctx context.Context, route *model.CatalogObject, entry *model.RouteMetricsEntry) error
}

// EnrichRoutes incrementally refreshes route-metrics.json for selected routes and layers.
func EnrichRoutes(ctx context.Context, rootPath string, opts Options, extra ...StateEnricher) (Report, error) {
	only := strings.ToLower(strings.TrimSpace(opts.Only))
	if only == "" {
		only = "all"
	}
	wantElev := only == "all" || only == "elevation"
	wantOSM := only == "all" || only == "osm"
	wantCov := only == "all" || only == "coverage"
	if !wantElev && !wantOSM && !wantCov {
		return Report{}, fmt.Errorf("invalid --only value %q (expected elevation, osm, coverage, or all)", opts.Only)
	}

	reg, regDiags := model.LoadStateRegistry(rootPath)
	for _, d := range regDiags {
		if d.Severity == model.SeverityError {
			return Report{}, fmt.Errorf("load state registry: %s", d.Message)
		}
	}
	catalog, loadDiags := model.LoadCatalogForStates(rootPath, reg, opts.State)
	for _, d := range loadDiags {
		if d.Severity == model.SeverityError {
			return Report{}, fmt.Errorf("load catalog: %s", d.Message)
		}
	}

	stateCode := strings.ToLower(strings.TrimSpace(opts.State))
	var stateCfg *model.StateConfig
	if stateCode != "" {
		if cfg, ok := reg.ByCode(stateCode); ok {
			stateCfg = cfg
		}
	} else if active := reg.ActiveStates(); len(active) == 1 {
		stateCfg = &active[0]
		stateCode = stateCfg.Code
	}

	metricsFile, err := model.LoadRouteMetricsForState(rootPath, stateCode)
	if err != nil {
		return Report{}, fmt.Errorf("load route metrics: %w", err)
	}
	overridesFile, err := model.LoadRouteOverridesForState(rootPath, stateCode)
	if err != nil {
		return Report{}, fmt.Errorf("load route overrides: %w", err)
	}

	routesByID := make(map[string]*model.CatalogObject)
	var allRoutes []*model.CatalogObject
	var places []*model.CatalogObject
	for i := range catalog.Objects {
		obj := &catalog.Objects[i]
		switch obj.Key.Kind {
		case model.ObjectKindRoute:
			routesByID[obj.Key.ID] = obj
			allRoutes = append(allRoutes, obj)
		case model.ObjectKindPlace:
			places = append(places, obj)
		}
	}

	var targets []*model.CatalogObject
	if len(opts.Routes) == 0 {
		targets = allRoutes
		for id := range metricsFile.Routes {
			if _, ok := routesByID[id]; !ok {
				delete(metricsFile.Routes, id)
			}
		}
	} else {
		for _, id := range opts.Routes {
			r, ok := routesByID[id]
			if !ok {
				return Report{}, fmt.Errorf("unknown route id %q", id)
			}
			targets = append(targets, r)
		}
	}

	slices.SortFunc(targets, func(a, b *model.CatalogObject) int {
		return strings.Compare(a.Key.ID, b.Key.ID)
	})

	today := model.CurrentUTCDateOnly()
	client := &http.Client{Timeout: 60 * time.Second}
	report := Report{TotalRoutes: len(allRoutes)}

	for _, r := range targets {
		geomHash := GeometrySHA256(r.Geometry)
		existing, hasExisting := metricsFile.Routes[r.Key.ID]
		hashChanged := !hasExisting || existing.GeometrySHA256 != geomHash
		needElev := wantElev && (opts.Force || hashChanged || existing.Elevation == nil)
		needOSM := wantOSM && (opts.Force || hashChanged || existing.Fuel == nil || existing.Surface == nil || existing.WaterCrossings == nil)
		needCov := wantCov && (opts.Force || hashChanged || existing.Coverage == nil)

		if !needElev && !needOSM && !needCov {
			report.Skipped++
			continue
		}

		entry := existing
		entry.GeometrySHA256 = geomHash
		totalMi := 0.0
		if r.Route != nil {
			totalMi = r.Route.DistanceMi
		}

		rStateCfg := stateCfg
		if cfg, ok := reg.ByCode(r.PrimaryState()); ok {
			rStateCfg = cfg
		}

		if needElev {
			elev, err := FetchRouteElevation(ctx, client, "", r.Geometry, totalMi, today)
			if err != nil {
				return report, fmt.Errorf("elevation for %s: %w", r.Key.ID, err)
			}
			entry.Elevation = elev
		}
		if needOSM {
			ov := overridesFile.Routes[r.Key.ID]
			res, err := EnrichRouteFromOSM(ctx, client, nil, r, places, ov, overridesFile.FavoriteFuelStops, rStateCfg, today)
			if err != nil {
				return report, fmt.Errorf("osm for %s: %w", r.Key.ID, err)
			}
			entry.Fuel = &res.Fuel
			entry.Surface = &res.Surface
			entry.WaterCrossings = &res.WaterCrossings
			if err := sleepCtx(ctx, 900*time.Millisecond); err != nil {
				return report, err
			}
		}
		if needCov {
			cov, err := EnrichRouteFromFCC(ctx, client, "", r.Geometry, totalMi, today)
			if err != nil {
				return report, fmt.Errorf("fcc coverage for %s: %w", r.Key.ID, err)
			}
			entry.Coverage = cov
			if err := sleepCtx(ctx, 200*time.Millisecond); err != nil {
				return report, err
			}
		}
		for _, se := range extra {
			if se.StateCode() == r.PrimaryState() {
				if err := se.Enrich(ctx, r, &entry); err != nil {
					return report, fmt.Errorf("state enricher %s for %s: %w", se.StateCode(), r.Key.ID, err)
				}
			}
		}

		metricsFile.Routes[r.Key.ID] = entry
		if err := model.SaveRouteMetricsForState(rootPath, stateCode, metricsFile); err != nil {
			return report, fmt.Errorf("save route metrics after %s: %w", r.Key.ID, err)
		}
		report.Updated++
	}

	if err := model.SaveRouteMetricsForState(rootPath, stateCode, metricsFile); err != nil {
		return report, fmt.Errorf("save route metrics: %w", err)
	}
	return report, nil
}
