package catalog

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"math"
	"os"
	"path"
	"slices"
	"strings"
	"time"
	_ "time/tzdata" // Embed IANA timezones for distroless/static runtime.
)

const (
	StatesDirRelPath = "content/states"
)

type StateStatus string

const (
	StateStatusActive StateStatus = "active"
	StateStatusDraft  StateStatus = "draft"
	StateStatusHidden StateStatus = "hidden"
)

type JurisdictionLevel string

const (
	JurisdictionState     JurisdictionLevel = "state"
	JurisdictionRegional  JurisdictionLevel = "regional"
	JurisdictionCounty    JurisdictionLevel = "county"
	JurisdictionParish    JurisdictionLevel = "parish"
	JurisdictionBorough   JurisdictionLevel = "borough"
	JurisdictionMunicipal JurisdictionLevel = "municipal"
	JurisdictionFederal   JurisdictionLevel = "federal"
)

func (l JurisdictionLevel) IsValid() bool {
	switch l {
	case JurisdictionState,
		JurisdictionRegional,
		JurisdictionCounty,
		JurisdictionParish,
		JurisdictionBorough,
		JurisdictionMunicipal,
		JurisdictionFederal:
		return true
	default:
		return false
	}
}

type StateBounds [2]Coordinate

func (b StateBounds) IsValid() bool {
	minLon, minLat := b[0][0], b[0][1]
	maxLon, maxLat := b[1][0], b[1][1]
	if math.IsNaN(minLon) || math.IsNaN(minLat) || math.IsNaN(maxLon) || math.IsNaN(maxLat) {
		return false
	}
	if math.IsInf(minLon, 0) || math.IsInf(minLat, 0) || math.IsInf(maxLon, 0) || math.IsInf(maxLat, 0) {
		return false
	}
	return minLon >= -180 && maxLon <= 180 && minLat >= -90 && maxLat <= 90 && minLon < maxLon && minLat < maxLat
}

func (b StateBounds) Contains(lat, lon float64) bool {
	if math.IsNaN(lat) || math.IsNaN(lon) || math.IsInf(lat, 0) || math.IsInf(lon, 0) {
		return false
	}
	return lon >= b[0][0] && lon <= b[1][0] && lat >= b[0][1] && lat <= b[1][1]
}

type SubregionConfig struct {
	ID            string      `json:"id"`
	Name          string      `json:"name"`
	DefaultBounds StateBounds `json:"default_bounds"`
	OverlayID     string      `json:"overlay_id,omitempty"`
}

type OverlayConfig struct {
	ID             string `json:"id"`
	Label          string `json:"label"`
	Path           string `json:"path"`
	DefaultVisible bool   `json:"default_visible"`
}

type GlossaryEntry struct {
	Term       string `json:"term"`
	Definition string `json:"definition"`
}

type FuelHints struct {
	BigBoxChains    []string `json:"big_box_chains"`
	PreferredBrands []string `json:"preferred_brands"`
}

type StateLink struct {
	Label string `json:"label"`
	URL   string `json:"url"`
	Group string `json:"group,omitempty"`
}

type StateCapabilities struct {
	HasSeasonalClosures  bool `json:"has_seasonal_closures"`
	HasLowWaterCrossings bool `json:"has_low_water_crossings"`
}

type StateConfig struct {
	SchemaVersion  uint32            `json:"schema_version"`
	Code           string            `json:"code"`
	Slug           string            `json:"slug"`
	Name           string            `json:"name"`
	Status         StateStatus       `json:"status"`
	Timezone       string            `json:"timezone"`
	DefaultBounds  StateBounds       `json:"default_bounds"`
	ValidBounds    StateBounds       `json:"valid_bounds"`
	ZipPrefixes    []string          `json:"zip_prefixes"`
	RoadPrefixes   []string          `json:"road_prefixes"`
	Glossary       []GlossaryEntry   `json:"glossary"`
	Subregions     []SubregionConfig `json:"subregions"`
	Overlays       []OverlayConfig   `json:"overlays"`
	FuelHints      FuelHints         `json:"fuel_hints"`
	FeaturedRoutes []string          `json:"featured_routes"`
	Links          []StateLink       `json:"links"`
	Capabilities   StateCapabilities `json:"capabilities"`
	Providers      []string          `json:"providers"`

	Jurisdictions []Jurisdiction `json:"jurisdictions,omitempty"`
}

type JurisdictionLink struct {
	Label string `json:"label"`
	URL   string `json:"url"`
}

type Jurisdiction struct {
	ID         string             `json:"id"`
	Level      JurisdictionLevel  `json:"level"`
	Name       string             `json:"name"`
	States     []string           `json:"states"`
	ProviderID *string            `json:"provider_id"`
	Note       string             `json:"note,omitempty"`
	Phone      string             `json:"phone,omitempty"`
	Links      []JurisdictionLink `json:"links"`
}

type JurisdictionsFile struct {
	SchemaVersion uint32         `json:"schema_version"`
	Jurisdictions []Jurisdiction `json:"jurisdictions"`
}

type StateRegistry struct {
	States []StateConfig
	byCode map[string]*StateConfig
	bySlug map[string]*StateConfig
}

func NewStateRegistry(states []StateConfig) *StateRegistry {
	copied := slices.Clone(states)
	slices.SortFunc(copied, func(a, b StateConfig) int {
		return strings.Compare(a.Code, b.Code)
	})
	reg := &StateRegistry{
		States: copied,
		byCode: make(map[string]*StateConfig, len(copied)),
		bySlug: make(map[string]*StateConfig, len(copied)),
	}
	for i := range reg.States {
		st := &reg.States[i]
		reg.byCode[st.Code] = st
		reg.bySlug[st.Slug] = st
	}
	return reg
}

func (r *StateRegistry) ByCode(code string) (*StateConfig, bool) {
	if r == nil {
		return nil, false
	}
	st, ok := r.byCode[strings.ToLower(strings.TrimSpace(code))]
	return st, ok
}

func (r *StateRegistry) BySlug(slug string) (*StateConfig, bool) {
	if r == nil {
		return nil, false
	}
	st, ok := r.bySlug[strings.ToLower(strings.TrimSpace(slug))]
	return st, ok
}

func (r *StateRegistry) ActiveStates() []StateConfig {
	if r == nil {
		return nil
	}
	var out []StateConfig
	for _, st := range r.States {
		if st.Status == StateStatusActive {
			out = append(out, st)
		}
	}
	return out
}

func isValidStateCode(code string) bool {
	return len(code) == 2 &&
		code[0] >= 'a' && code[0] <= 'z' &&
		code[1] >= 'a' && code[1] <= 'z'
}

func isValidStateStatus(s StateStatus) bool {
	return s == StateStatusActive || s == StateStatusDraft || s == StateStatusHidden
}

func decodeStrictJSON(data []byte, dst any) error {
	dec := json.NewDecoder(bytes.NewReader(data))
	dec.DisallowUnknownFields()
	if err := dec.Decode(dst); err != nil {
		return err
	}
	var extra any
	if err := dec.Decode(&extra); !errors.Is(err, io.EOF) {
		if err == nil {
			return errors.New("unexpected trailing JSON data")
		}
		return err
	}
	return nil
}

// LoadStateRegistry loads all content/states/*/state.json manifests and optional jurisdictions.json files.
func LoadStateRegistry(rootPath string) (*StateRegistry, []Diagnostic) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return nil, []Diagnostic{errDiag("unreadable_root", rootPath, nil, err.Error())}
	}
	defer func() { _ = root.Close() }()

	entries, err := fs.ReadDir(root.FS(), StatesDirRelPath)
	if err != nil {
		if errors.Is(err, fs.ErrNotExist) {
			return NewStateRegistry(nil), nil
		}
		return nil, []Diagnostic{errDiag("unreadable_directory", StatesDirRelPath, nil, err.Error())}
	}

	var (
		states   []StateConfig
		diags    []Diagnostic
		seenCode = make(map[string]struct{})
		seenSlug = make(map[string]struct{})
	)

	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		dirName := entry.Name()
		stateRel := path.Join(StatesDirRelPath, dirName, "state.json")
		raw, err := root.ReadFile(stateRel)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			diags = append(diags, errDiag("unreadable_state_config", stateRel, nil, err.Error()))
			continue
		}

		var cfg StateConfig
		if err := decodeStrictJSON(raw, &cfg); err != nil {
			diags = append(diags, errDiag("invalid_state_config", stateRel, nil, err.Error()))
			continue
		}

		if cfg.SchemaVersion != 1 {
			diags = append(diags, errDiag("unsupported_state_schema", stateRel, nil, fmt.Sprintf("schema_version must be 1, got %d", cfg.SchemaVersion)))
		}
		if !isValidStateCode(cfg.Code) || cfg.Code != dirName {
			diags = append(diags, errDiag("invalid_state_code", stateRel, nil, fmt.Sprintf("state code %q must be 2 lowercase letters matching directory %q", cfg.Code, dirName)))
		}
		if _, dup := seenCode[cfg.Code]; dup {
			diags = append(diags, errDiag("duplicate_state_code", stateRel, nil, fmt.Sprintf("duplicate state code %q", cfg.Code)))
		} else {
			seenCode[cfg.Code] = struct{}{}
		}
		if !isValidKebabID(cfg.Slug, 64) {
			diags = append(diags, errDiag("invalid_state_slug", stateRel, nil, fmt.Sprintf("state slug %q must be kebab-case", cfg.Slug)))
		} else if _, dup := seenSlug[cfg.Slug]; dup {
			diags = append(diags, errDiag("duplicate_state_slug", stateRel, nil, fmt.Sprintf("duplicate state slug %q", cfg.Slug)))
		} else {
			seenSlug[cfg.Slug] = struct{}{}
		}
		if strings.TrimSpace(cfg.Name) == "" {
			diags = append(diags, errDiag("invalid_state_name", stateRel, nil, "state name must not be empty"))
		}
		if !isValidStateStatus(cfg.Status) {
			diags = append(diags, errDiag("invalid_state_status", stateRel, nil, fmt.Sprintf("status %q must be active, draft, or hidden", cfg.Status)))
		}
		if _, err := time.LoadLocation(cfg.Timezone); err != nil || strings.TrimSpace(cfg.Timezone) == "" {
			diags = append(diags, errDiag("invalid_state_timezone", stateRel, nil, fmt.Sprintf("invalid IANA timezone %q", cfg.Timezone)))
		}
		if !cfg.DefaultBounds.IsValid() {
			diags = append(diags, errDiag("invalid_state_bounds", stateRel, nil, "default_bounds must be [[minLon,minLat],[maxLon,maxLat]] with min < max"))
		}
		if !cfg.ValidBounds.IsValid() {
			diags = append(diags, errDiag("invalid_state_bounds", stateRel, nil, "valid_bounds must be [[minLon,minLat],[maxLon,maxLat]] with min < max"))
		}

		for _, ov := range cfg.Overlays {
			if !isValidKebabID(ov.ID, 64) {
				diags = append(diags, errDiag("invalid_overlay_id", stateRel, nil, fmt.Sprintf("overlay id %q must be kebab-case", ov.ID)))
			}
			if HasPathEscape(ov.Path) {
				diags = append(diags, errDiag("path_traversal", stateRel, nil, fmt.Sprintf("overlay path escapes root: %q", ov.Path)))
				continue
			}
			if _, err := root.Stat(ov.Path); err != nil {
				diags = append(diags, errDiag("missing_overlay", stateRel, nil, fmt.Sprintf("overlay file %q not found: %v", ov.Path, err)))
			}
		}

		jurRel := path.Join(StatesDirRelPath, dirName, "jurisdictions.json")
		if jurRaw, err := root.ReadFile(jurRel); err == nil {
			var jf JurisdictionsFile
			if err := decodeStrictJSON(jurRaw, &jf); err != nil {
				diags = append(diags, errDiag("invalid_jurisdictions", jurRel, nil, err.Error()))
			} else {
				if jf.SchemaVersion != 1 {
					diags = append(diags, errDiag("unsupported_jurisdictions_schema", jurRel, nil, fmt.Sprintf("schema_version must be 1, got %d", jf.SchemaVersion)))
				}
				seenJur := make(map[string]struct{}, len(jf.Jurisdictions))
				for _, j := range jf.Jurisdictions {
					if !isValidKebabID(j.ID, 120) {
						diags = append(diags, errDiag("invalid_jurisdiction_id", jurRel, nil, fmt.Sprintf("jurisdiction id %q must be kebab-case", j.ID)))
					} else if _, dup := seenJur[j.ID]; dup {
						diags = append(diags, errDiag("duplicate_jurisdiction_id", jurRel, nil, fmt.Sprintf("duplicate jurisdiction id %q", j.ID)))
					} else {
						seenJur[j.ID] = struct{}{}
					}
					if !j.Level.IsValid() {
						diags = append(diags, errDiag("invalid_jurisdiction_level", jurRel, nil, fmt.Sprintf("invalid jurisdiction level %q for %q", j.Level, j.ID)))
					}
					if strings.TrimSpace(j.Name) == "" {
						diags = append(diags, errDiag("invalid_jurisdiction_name", jurRel, nil, fmt.Sprintf("jurisdiction %q name must not be empty", j.ID)))
					}
					if len(j.States) == 0 {
						diags = append(diags, errDiag("invalid_jurisdiction_states", jurRel, nil, fmt.Sprintf("jurisdiction %q must declare at least one state", j.ID)))
					}
					for _, stCode := range j.States {
						if !isValidStateCode(stCode) {
							diags = append(diags, errDiag("invalid_jurisdiction_states", jurRel, nil, fmt.Sprintf("jurisdiction %q has invalid state code %q", j.ID, stCode)))
						}
					}
					for _, lnk := range j.Links {
						if !IsValidHTTPURL(lnk.URL) {
							diags = append(diags, errDiag("invalid_jurisdiction_url", jurRel, nil, fmt.Sprintf("jurisdiction %q has invalid URL %q", j.ID, lnk.URL)))
						}
					}
				}
				cfg.Jurisdictions = jf.Jurisdictions
			}
		} else if !errors.Is(err, fs.ErrNotExist) {
			diags = append(diags, errDiag("unreadable_jurisdictions", jurRel, nil, err.Error()))
		}

		states = append(states, cfg)
	}

	slices.SortFunc(diags, func(a, b Diagnostic) int {
		return strings.Compare(formatDiagSortKey(a), formatDiagSortKey(b))
	})

	if len(diags) > 0 {
		return NewStateRegistry(states), diags
	}
	return NewStateRegistry(states), nil
}
