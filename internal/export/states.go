package export

import (
	"fmt"
	"slices"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

// PublicOverlay is a state overlay exposed in /data/states.json (filesystem path replaced by public URL).
type PublicOverlay struct {
	ID             string `json:"id"`
	Label          string `json:"label"`
	URL            string `json:"url"`
	DefaultVisible bool   `json:"default_visible"`
}

// PublicStateConfig is the sanitized public projection of model.StateConfig (omits internal fuel_hints).
type PublicStateConfig struct {
	Code           string                  `json:"code"`
	Slug           string                  `json:"slug"`
	Name           string                  `json:"name"`
	Status         model.StateStatus       `json:"status"`
	Timezone       string                  `json:"timezone"`
	DefaultBounds  model.StateBounds       `json:"default_bounds"`
	ValidBounds    model.StateBounds       `json:"valid_bounds"`
	Subregions     []model.SubregionConfig `json:"subregions"`
	Overlays       []PublicOverlay         `json:"overlays"`
	Glossary       []model.GlossaryEntry   `json:"glossary"`
	FeaturedRoutes []string                `json:"featured_routes"`
	Links          []model.StateLink       `json:"links"`
	Capabilities   model.StateCapabilities `json:"capabilities"`
	Providers      []string                `json:"providers"`
	Jurisdictions  []model.Jurisdiction    `json:"jurisdictions"`
}

// StatesManifest is the payload emitted to dist/data/states.json (Phase 1).
type StatesManifest struct {
	SchemaVersion uint32              `json:"schema_version"`
	ActiveStates  []string            `json:"active_states"`
	States        []PublicStateConfig `json:"states"`
}

// BuildStatesManifest builds the public /data/states.json payload from active states in registry.
func BuildStatesManifest(registry *model.StateRegistry) StatesManifest {
	active := []model.StateConfig{}
	if registry != nil {
		active = registry.ActiveStates()
	}
	slices.SortFunc(active, func(a, b model.StateConfig) int {
		return strings.Compare(a.Code, b.Code)
	})

	codes := make([]string, 0, len(active))
	pub := make([]PublicStateConfig, 0, len(active))
	for _, st := range active {
		codes = append(codes, st.Code)
		overlays := make([]PublicOverlay, 0, len(st.Overlays))
		for _, ov := range st.Overlays {
			overlays = append(overlays, PublicOverlay{
				ID:             ov.ID,
				Label:          ov.Label,
				URL:            fmt.Sprintf("/data/overlays/%s/%s.geojson", st.Code, ov.ID),
				DefaultVisible: ov.DefaultVisible,
			})
		}
		subs := st.Subregions
		if subs == nil {
			subs = []model.SubregionConfig{}
		}
		gloss := st.Glossary
		if gloss == nil {
			gloss = []model.GlossaryEntry{}
		}
		featured := st.FeaturedRoutes
		if featured == nil {
			featured = []string{}
		}
		links := st.Links
		if links == nil {
			links = []model.StateLink{}
		}
		provs := st.Providers
		if provs == nil {
			provs = []string{}
		}
		jurs := st.Jurisdictions
		if jurs == nil {
			jurs = []model.Jurisdiction{}
		}
		pub = append(pub, PublicStateConfig{
			Code:           st.Code,
			Slug:           st.Slug,
			Name:           st.Name,
			Status:         st.Status,
			Timezone:       st.Timezone,
			DefaultBounds:  st.DefaultBounds,
			ValidBounds:    st.ValidBounds,
			Subregions:     subs,
			Overlays:       overlays,
			Glossary:       gloss,
			FeaturedRoutes: featured,
			Links:          links,
			Capabilities:   st.Capabilities,
			Providers:      provs,
			Jurisdictions:  jurs,
		})
	}

	return StatesManifest{
		SchemaVersion: 1,
		ActiveStates:  codes,
		States:        pub,
	}
}
