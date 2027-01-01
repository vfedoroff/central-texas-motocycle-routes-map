package model

import (
	"math"
	"os"
	"path/filepath"
	"testing"
)

func repoRoot(t *testing.T) string {
	t.Helper()
	return filepath.Clean(filepath.Join("..", ".."))
}

func TestTopologyCleanLineHasNoSpurs(t *testing.T) {
	line := []Coordinate{
		{-98.0, 30.0},
		{-98.0, 30.002},
		{-98.0, 30.004},
		{-98.0, 30.006},
		{-98.0, 30.008},
		{-98.0, 30.010},
	}
	if spurs := DetectSpurs(line); len(spurs) != 0 {
		t.Fatalf("expected no spurs, got %+v", spurs)
	}
}

func TestTopologyOutAndBackSpurDetected(t *testing.T) {
	coords := []Coordinate{
		{-98.000, 30.000},
		{-98.000, 30.001},
		{-98.000, 30.002}, // start
		{-97.999, 30.002},
		{-97.998, 30.002},
		{-97.999, 30.002},
		{-98.000, 30.002}, // end
		{-98.000, 30.003},
		{-98.000, 30.004},
	}
	spurs := DetectSpurs(coords)
	if len(spurs) != 1 {
		t.Fatalf("expected 1 spur, got %d (%+v)", len(spurs), spurs)
	}
	if spurs[0].StartIndex != 2 || spurs[0].EndIndex != 6 {
		t.Fatalf("unexpected spur indices: %+v", spurs[0])
	}
	if spurs[0].LengthM < 80.0 || spurs[0].GapM > 40.0 {
		t.Fatalf("unexpected spur metrics: %+v", spurs[0])
	}
}

func TestTopologyValidLargeLoopNotFlaggedAsSpur(t *testing.T) {
	const steps = 50
	loop := make([]Coordinate, 0, steps+1)
	for i := 0; i <= steps; i++ {
		angle := (float64(i) / steps) * 2 * math.Pi
		loop = append(loop, Coordinate{-98.0 + 0.1*math.Cos(angle), 30.0 + 0.1*math.Sin(angle)})
	}
	if spurs := DetectSpurs(loop); len(spurs) != 0 {
		t.Fatalf("expected valid large loop not to trigger spurs, got %+v", spurs)
	}
}

func TestFuelStopSlugID(t *testing.T) {
	placeURL := "/places/bluffton-store/"
	if got := FuelStopSlugID(FuelStop{Source: "curated", Name: "Bluffton Store", PlaceURL: &placeURL}); got != "bluffton-store" {
		t.Fatalf("curated place slug: got %q", got)
	}
	osmID := "way/1004598203"
	nearby := "/places/blue-bonnet-cafe/"
	if got := FuelStopSlugID(FuelStop{Source: "osm", Name: "Valero", OSMID: &osmID, PlaceURL: &nearby}); got != "fuel-osm-way-1004598203" {
		t.Fatalf("osm slug: got %q", got)
	}
	if got := FuelStopSlugID(FuelStop{Source: "curated", Name: "Foodie's Corner"}); got != "fuel-curated-foodie-s-corner" {
		t.Fatalf("favorite name slug: got %q", got)
	}
}

func TestRealRepositoryCatalogAndConfigs(t *testing.T) {
	root := repoRoot(t)

	reg, regDiags := LoadStateRegistry(root)
	for _, d := range regDiags {
		if d.Severity == SeverityError {
			t.Fatalf("state registry error: %+v", d)
		}
	}
	tx, ok := reg.ByCode("tx")
	if !ok {
		t.Fatalf("expected tx state in registry")
	}
	if tx.Slug != "texas" || tx.Timezone != "America/Chicago" || len(tx.Jurisdictions) != 16 {
		t.Fatalf("unexpected tx config: slug=%s tz=%s jurisdictions=%d", tx.Slug, tx.Timezone, len(tx.Jurisdictions))
	}

	catalog, loadDiags := LoadCatalogForStates(root, reg, "")
	if len(loadDiags) > 0 {
		t.Fatalf("unexpected load diagnostics: %+v", loadDiags)
	}
	if len(catalog.Objects) != 280 {
		t.Fatalf("expected 280 catalog objects, got %d", len(catalog.Objects))
	}

	valDiags := ValidateCatalog(catalog)
	for _, d := range valDiags {
		if d.Severity == SeverityError {
			t.Fatalf("catalog validation error: %+v", d)
		}
	}

	advFile, advLoadDiags := LoadRoadAdvisories(root)
	if len(advLoadDiags) > 0 {
		t.Fatalf("advisory load diagnostics: %+v", advLoadDiags)
	}
	_, advValDiags := ValidateRoadAdvisoriesAt(advFile, catalog, reg, CurrentUTCDateOnly())
	for _, d := range advValDiags {
		if d.Severity == SeverityError {
			t.Fatalf("advisory validation error: %+v", d)
		}
	}

	rawAdv, err := os.ReadFile(filepath.Join(root, RoadAdvisoriesRelPath))
	if err != nil {
		t.Fatalf("read advisories: %v", err)
	}
	if err := ValidateRoadAdvisoriesSchema(root, rawAdv); err != nil {
		t.Fatalf("advisories JSON schema validation failed: %v", err)
	}

	posts, postLoadDiags := LoadPosts(root)
	if len(postLoadDiags) > 0 {
		t.Fatalf("post load diagnostics: %+v", postLoadDiags)
	}
	postValDiags := ValidatePosts(posts, catalog, root)
	for _, d := range postValDiags {
		if d.Severity == SeverityError {
			t.Fatalf("post validation error: %+v", d)
		}
	}
}

func TestAdvisoriesValidateBoundsFromStateRegistry(t *testing.T) {
	reg := NewStateRegistry([]StateConfig{
		{
			SchemaVersion: 1,
			Code:          "co",
			Slug:          "colorado",
			Name:          "Colorado",
			Status:        StateStatusActive,
			Timezone:      "America/Denver",
			DefaultBounds: StateBounds{{-109.0, 37.0}, {-102.0, 41.0}},
			ValidBounds:   StateBounds{{-109.1, 36.9}, {-102.0, 41.1}},
		},
	})
	lat, lon := 39.5, -106.0
	days := uint32(7)
	file := RoadAdvisoriesFile{
		SchemaVersion: 1,
		Advisories: []RoadAdvisoryInput{
			{
				ID:           "co-pass-test",
				Road:         "US 550",
				Kind:         "Z",
				Desc:         "Closed for snow",
				State:        "co",
				Lat:          &lat,
				Lon:          &lon,
				SourceLabel:  "CDOT",
				VerifiedOn:   "2026-12-01",
				ValidForDays: &days,
			},
		},
	}
	resolved, diags := ValidateRoadAdvisoriesAt(file, &Catalog{}, reg, "2026-12-02")
	for _, d := range diags {
		if d.Severity == SeverityError {
			t.Fatalf("unexpected error for CO advisory: %+v", d)
		}
	}
	if len(resolved) != 1 || resolved[0].ValidUntil != "2026-12-08" || resolved[0].State != "co" {
		t.Fatalf("unexpected resolved advisory: %+v", resolved)
	}

	// Out-of-bounds Colorado coordinate should fail.
	badLat := 30.0
	file.Advisories[0].Lat = &badLat
	_, diags = ValidateRoadAdvisoriesAt(file, &Catalog{}, reg, "2026-12-02")
	found := false
	for _, d := range diags {
		if d.Code == "invalid_advisory_coordinates" {
			found = true
		}
	}
	if !found {
		t.Fatalf("expected invalid_advisory_coordinates for out-of-bounds lat, got %+v", diags)
	}
}

func TestPostFrontmatterRejectsUnknownField(t *testing.T) {
	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "content", "posts"), 0o755); err != nil {
		t.Fatal(err)
	}
	badPost := `---
schema_version: 1
id: bad-post
kind: story
title: "Bad"
summary: "Summary"
published_on: 2026-12-01
bogus_key: true
---

Body text.
`
	if err := os.WriteFile(filepath.Join(dir, "content", "posts", "bad-post.md"), []byte(badPost), 0o644); err != nil {
		t.Fatal(err)
	}
	_, diags := LoadPosts(dir)
	if len(diags) == 0 || diags[0].Code != "unknown_post_field" {
		t.Fatalf("expected unknown_post_field diagnostic, got %+v", diags)
	}
}

func TestLoadSiteConfigRealAndValidation(t *testing.T) {
	cfg, err := LoadSiteConfig(repoRoot(t))
	if err != nil {
		t.Fatalf("LoadSiteConfig failed: %v", err)
	}
	if cfg.SchemaVersion != 1 || cfg.Title != "Ride Atlas" || cfg.ProductionURL != "https://ride.v79tx.com" {
		t.Fatalf("unexpected site config: %+v", cfg)
	}
	bad := cfg
	bad.Analytics.ProductionHost = "wrong.example.com"
	if err := ValidateSiteConfig(&bad); err == nil {
		t.Fatal("expected error for mismatched analytics.production_host")
	}
}
