package catalog

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"math"
	"net/url"
	"os"
	"path/filepath"
	"strings"
)

const (
	// SiteConfigRelPath is the path to site.json relative to the repo root.
	SiteConfigRelPath = "config/site.json"
	// DefaultProductionURL is used when config/site.json does not exist.
	DefaultProductionURL = "https://ride.v79tx.com"
)

// AnalyticsConfig configures client-side analytics gating.
type AnalyticsConfig struct {
	Enabled        bool    `json:"enabled"`
	MeasurementID  *string `json:"measurement_id"`
	ProductionHost string  `json:"production_host"`
}

// PWAConfig configures progressive web app generation.
type PWAConfig struct {
	Enabled bool `json:"enabled"`
}

// SiteConfig mirrors config/site.json with strict schema validation.
type SiteConfig struct {
	SchemaVersion      uint32          `json:"schema_version"`
	Title              string          `json:"title"`
	RegionLabel        string          `json:"region_label"`
	RegionShort        *string         `json:"region_short,omitempty"`
	RegionDescription  *string         `json:"region_description,omitempty"`
	RepositoryURL      *string         `json:"repository_url,omitempty"`
	DefaultMapBounds   *[2]Coordinate  `json:"default_map_bounds,omitempty"`
	StaticOverridesDir *string         `json:"static_overrides_dir,omitempty"`
	ProductionURL      string          `json:"production_url"`
	Language           string          `json:"language"`
	NearbyRadiusM      uint32          `json:"nearby_radius_m"`
	NearbyLimit        int             `json:"nearby_limit"`
	ResultsPageSize    int             `json:"results_page_size"`
	Analytics          AnalyticsConfig `json:"analytics"`
	PWA                PWAConfig       `json:"pwa"`
	FeaturedRoutes     []string        `json:"featured_routes,omitempty"`
	DefaultAuthor      *string         `json:"default_author,omitempty"`
	APIBaseURL         *string         `json:"api_base_url,omitempty"`
}

// DefaultSiteConfig returns the fallback configuration when config/site.json is absent.
func DefaultSiteConfig() SiteConfig {
	return SiteConfig{
		SchemaVersion:   1,
		Title:           "Ride Atlas",
		RegionLabel:     "Central Texas Routes",
		ProductionURL:   DefaultProductionURL,
		Language:        "en",
		NearbyRadiusM:   2000,
		NearbyLimit:     20,
		ResultsPageSize: 30,
		Analytics: AnalyticsConfig{
			Enabled:        false,
			MeasurementID:  nil,
			ProductionHost: "ride.v79tx.com",
		},
		PWA: PWAConfig{Enabled: true},
	}
}

// LoadSiteConfig reads and validates config/site.json using os.OpenRoot.
// When config/site.json does not exist, DefaultSiteConfig() is returned.
func LoadSiteConfig(rootPath string) (SiteConfig, error) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return SiteConfig{}, fmt.Errorf("open root %s: %w", rootPath, err)
	}
	defer func() { _ = root.Close() }()

	data, err := root.ReadFile(filepath.ToSlash(SiteConfigRelPath))
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return DefaultSiteConfig(), nil
		}
		return SiteConfig{}, fmt.Errorf("read %s: %w", SiteConfigRelPath, err)
	}

	var cfg SiteConfig
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&cfg); err != nil {
		return SiteConfig{}, fmt.Errorf("parse %s: %w", SiteConfigRelPath, err)
	}

	if err := ValidateSiteConfig(&cfg); err != nil {
		return SiteConfig{}, err
	}
	return cfg, nil
}

// ValidateSiteConfig checks config/site.json invariants matching the Rust builder.
func ValidateSiteConfig(cfg *SiteConfig) error {
	if cfg.RepositoryURL != nil {
		parsed, err := url.Parse(*cfg.RepositoryURL)
		if err != nil {
			return fmt.Errorf("invalid %s repository_url %q: %w", SiteConfigRelPath, *cfg.RepositoryURL, err)
		}
		if parsed.Scheme != "https" || parsed.Host == "" {
			return fmt.Errorf("%s repository_url must be an HTTPS URL", SiteConfigRelPath)
		}
	}
	if cfg.DefaultMapBounds != nil {
		minLon, minLat := cfg.DefaultMapBounds[0][0], cfg.DefaultMapBounds[0][1]
		maxLon, maxLat := cfg.DefaultMapBounds[1][0], cfg.DefaultMapBounds[1][1]
		if !isFinite(minLon) || !isFinite(minLat) || !isFinite(maxLon) || !isFinite(maxLat) ||
			minLon < -180 || minLon > 180 || maxLon < -180 || maxLon > 180 ||
			minLat < -85 || minLat > 85 || maxLat < -85 || maxLat > 85 ||
			minLon >= maxLon || minLat >= maxLat {
			return fmt.Errorf("%s default_map_bounds must be valid [[min_lon, min_lat], [max_lon, max_lat]]", SiteConfigRelPath)
		}
	}
	if cfg.StaticOverridesDir != nil && HasPathEscape(*cfg.StaticOverridesDir) {
		return fmt.Errorf("%s static_overrides_dir must be a safe relative path", SiteConfigRelPath)
	}
	if cfg.SchemaVersion != 1 ||
		strings.TrimSpace(cfg.Title) == "" ||
		strings.TrimSpace(cfg.RegionLabel) == "" ||
		strings.TrimSpace(cfg.Language) == "" ||
		cfg.NearbyRadiusM == 0 ||
		cfg.NearbyLimit <= 0 ||
		cfg.ResultsPageSize <= 0 {
		return fmt.Errorf("invalid %s values", SiteConfigRelPath)
	}
	parsed, err := url.Parse(cfg.ProductionURL)
	if err != nil {
		return fmt.Errorf("invalid %s production_url: %w", SiteConfigRelPath, err)
	}
	pathOK := parsed.Path == "" || parsed.Path == "/"
	if parsed.Scheme != "https" || parsed.Host == "" || !pathOK || parsed.RawQuery != "" || parsed.Fragment != "" {
		return fmt.Errorf("%s production_url must be an HTTPS origin", SiteConfigRelPath)
	}
	if cfg.Analytics.ProductionHost != parsed.Hostname() {
		return fmt.Errorf("%s analytics.production_host must match production_url host", SiteConfigRelPath)
	}
	return nil
}

func isFinite(v float64) bool {
	return !math.IsNaN(v) && !math.IsInf(v, 0)
}
