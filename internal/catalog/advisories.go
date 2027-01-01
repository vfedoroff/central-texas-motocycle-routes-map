package catalog

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"os"
	"slices"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/santhosh-tekuri/jsonschema/v6"
)

const (
	RoadAdvisoriesFilename      = "road-advisories.json"
	RoadAdvisoriesRelPath       = "content/states/tx/road-advisories.json"
	RoadAdvisoriesSchemaRelPath = "config/road-advisories.schema.json"
	MaxValidityDays             = 180
)

var defaultTexasValidBounds = StateBounds{
	{-107.0, 25.5},
	{-93.0, 36.6},
}

type RoadAdvisoriesFile struct {
	SchemaVersion uint32              `json:"schema_version"`
	Comment       *string             `json:"comment,omitempty"`
	Advisories    []RoadAdvisoryInput `json:"advisories"`
}

type RoadAdvisoryInput struct {
	ID             string   `json:"id"`
	Road           string   `json:"road"`
	Kind           string   `json:"type"`
	Seal           bool     `json:"seal"`
	From           string   `json:"from"`
	To             string   `json:"to"`
	Desc           string   `json:"desc"`
	Detour         bool     `json:"detour"`
	RouteIDs       []string `json:"route_ids"`
	Lat            *float64 `json:"lat"`
	Lon            *float64 `json:"lon"`
	State          string   `json:"state,omitempty"`
	JurisdictionID string   `json:"jurisdiction_id,omitempty"`
	SourceLabel    string   `json:"source_label"`
	SourceURL      *string  `json:"source_url"`
	VerifiedOn     string   `json:"verified_on"`
	ValidUntil     *string  `json:"valid_until"`
	ValidForDays   *uint32  `json:"valid_for_days"`
	Comment        *string  `json:"comment"`
}

// ResolvedRoadAdvisory is the public representation exported to static JSON and API.
// Internal editorial Comment notes are omitted.
type ResolvedRoadAdvisory struct {
	ID             string   `json:"id"`
	Road           string   `json:"road"`
	Kind           string   `json:"type"`
	Severity       string   `json:"severity"`
	Seal           bool     `json:"seal"`
	From           string   `json:"from"`
	To             string   `json:"to"`
	Desc           string   `json:"desc"`
	Detour         bool     `json:"detour"`
	Lat            *float64 `json:"lat,omitempty"`
	Lon            *float64 `json:"lon,omitempty"`
	RouteIDs       []string `json:"route_ids"`
	State          string   `json:"state,omitempty"`
	JurisdictionID string   `json:"jurisdiction_id,omitempty"`
	Source         string   `json:"source"`
	SourceLabel    string   `json:"source_label"`
	SourceURL      *string  `json:"source_url,omitempty"`
	VerifiedOn     string   `json:"verified_on"`
	ValidUntil     string   `json:"valid_until"`
}

type ManualConditionsPayload struct {
	SchemaVersion uint32                 `json:"schema_version"`
	Advisories    []ResolvedRoadAdvisory `json:"advisories"`
}

func ParseDateOnly(value string) (time.Time, bool) {
	if len(value) != 10 {
		return time.Time{}, false
	}
	t, err := time.Parse(time.DateOnly, value)
	if err != nil {
		return time.Time{}, false
	}
	y := t.Year()
	if y < 1970 || y > 2999 {
		return time.Time{}, false
	}
	return t, true
}

func CurrentUTCDateOnly() string {
	return time.Now().UTC().Format(time.DateOnly)
}

func advisoryDiag(sev Severity, code, file, pointer, msg string) Diagnostic {
	var ptr *string
	if pointer != "" {
		ptr = &pointer
	}
	return diag(code, sev, file, nil, nil, ptr, msg)
}

// ValidateRoadAdvisoriesSchema validates raw JSON bytes against config/road-advisories.schema.json.
func ValidateRoadAdvisoriesSchema(rootPath string, rawJSON []byte) error {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return fmt.Errorf("open root %s: %w", rootPath, err)
	}
	defer func() { _ = root.Close() }()

	schemaBytes, err := root.ReadFile(RoadAdvisoriesSchemaRelPath)
	if err != nil {
		return fmt.Errorf("read %s: %w", RoadAdvisoriesSchemaRelPath, err)
	}
	schemaDoc, err := jsonschema.UnmarshalJSON(bytes.NewReader(schemaBytes))
	if err != nil {
		return fmt.Errorf("parse schema: %w", err)
	}
	c := jsonschema.NewCompiler()
	if err := c.AddResource(RoadAdvisoriesSchemaRelPath, schemaDoc); err != nil {
		return fmt.Errorf("register schema: %w", err)
	}
	schema, err := c.Compile(RoadAdvisoriesSchemaRelPath)
	if err != nil {
		return fmt.Errorf("compile schema: %w", err)
	}
	inst, err := jsonschema.UnmarshalJSON(bytes.NewReader(rawJSON))
	if err != nil {
		return fmt.Errorf("parse advisories JSON: %w", err)
	}
	return schema.Validate(inst)
}

func LoadRoadAdvisories(rootPath string) (RoadAdvisoriesFile, []Diagnostic) {
	return LoadRoadAdvisoriesForState(rootPath, "")
}

func LoadRoadAdvisoriesForState(rootPath, stateCode string) (RoadAdvisoriesFile, []Diagnostic) {
	root, err := os.OpenRoot(rootPath)
	if err != nil {
		return RoadAdvisoriesFile{}, []Diagnostic{advisoryDiag(SeverityError, "unreadable_road_advisories", StatesDirRelPath, "", err.Error())}
	}
	defer func() { _ = root.Close() }()

	merged := RoadAdvisoriesFile{SchemaVersion: 1, Advisories: []RoadAdvisoryInput{}}
	var diags []Diagnostic
	for _, code := range discoverStateCodes(root, stateCode) {
		rel := stateFilePath(code, RoadAdvisoriesFilename)
		raw, err := root.ReadFile(rel)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			diags = append(diags, advisoryDiag(SeverityError, "unreadable_road_advisories", rel, "", fmt.Sprintf("failed to read %s: %v", rel, err)))
			continue
		}
		var parsed RoadAdvisoriesFile
		if err := decodeStrictJSON(raw, &parsed); err != nil {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_road_advisories_json", rel, "", fmt.Sprintf("invalid %s: %v", rel, err)))
			continue
		}
		if parsed.SchemaVersion != 1 {
			diags = append(diags, advisoryDiag(SeverityError, "unsupported_advisories_schema_version", rel, "/schema_version",
				fmt.Sprintf("expected schema_version 1 in %s, got %d", rel, parsed.SchemaVersion)))
			continue
		}
		if parsed.Comment != nil && utf8.RuneCountInString(*parsed.Comment) > 1000 {
			diags = append(diags, advisoryDiag(SeverityError, "advisory_comment_too_long", rel, "/comment",
				"file-level comment must be <= 1000 characters"))
		}
		for _, a := range parsed.Advisories {
			if strings.TrimSpace(a.State) == "" {
				a.State = code
			}
			merged.Advisories = append(merged.Advisories, a)
		}
	}
	if len(diags) > 0 {
		return RoadAdvisoriesFile{}, diags
	}
	return merged, nil
}

func ValidateRoadAdvisories(file RoadAdvisoriesFile, catalog *Collection) ([]ResolvedRoadAdvisory, []Diagnostic) {
	return ValidateRoadAdvisoriesAt(file, catalog, nil, CurrentUTCDateOnly())
}

func ValidateRoadAdvisoriesAt(file RoadAdvisoriesFile, catalog *Collection, registry *StateRegistry, todayYYYYMMDD string) ([]ResolvedRoadAdvisory, []Diagnostic) {
	var (
		diags    []Diagnostic
		resolved []ResolvedRoadAdvisory
	)
	rel := RoadAdvisoriesRelPath

	if file.SchemaVersion != 1 {
		diags = append(diags, advisoryDiag(SeverityError, "unsupported_advisories_schema_version", rel, "/schema_version",
			fmt.Sprintf("expected schema_version 1 in %s, got %d", rel, file.SchemaVersion)))
	}
	if file.Comment != nil && utf8.RuneCountInString(*file.Comment) > 1000 {
		diags = append(diags, advisoryDiag(SeverityError, "advisory_comment_too_long", rel, "/comment",
			"file-level comment must be <= 1000 characters"))
	}

	validRouteIDs := make(map[string]struct{})
	if catalog != nil {
		for i := range catalog.Objects {
			if catalog.Objects[i].Key.Kind == ObjectKindRoute {
				validRouteIDs[catalog.Objects[i].Key.ID] = struct{}{}
			}
		}
	}

	countErrors := func() int {
		n := 0
		for _, d := range diags {
			if d.Severity == SeverityError {
				n++
			}
		}
		return n
	}

	seenIDs := make(map[string]struct{}, len(file.Advisories))
	for idx, entry := range file.Advisories {
		ptrPrefix := fmt.Sprintf("/advisories/%d", idx)
		startErrors := countErrors()

		if !isValidKebabID(entry.ID, 120) {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_id", rel, ptrPrefix+"/id",
				fmt.Sprintf("advisory id %q must be kebab-case (1..=120 chars)", entry.ID)))
		} else if _, dup := seenIDs[entry.ID]; dup {
			diags = append(diags, advisoryDiag(SeverityError, "duplicate_advisory_id", rel, ptrPrefix+"/id",
				fmt.Sprintf("duplicate advisory id %q", entry.ID)))
		} else {
			seenIDs[entry.ID] = struct{}{}
		}

		road := strings.TrimSpace(entry.Road)
		if road == "" || utf8.RuneCountInString(road) > 120 {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_road", rel, ptrPrefix+"/road",
				"advisory road name must be 1..=120 non-whitespace characters"))
		}

		switch entry.Kind {
		case "Z", "C", "D", "F", "A", "O":
		default:
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_type", rel, ptrPrefix+"/type",
				fmt.Sprintf("advisory type %q must be one of Z, C, D, F, A, O", entry.Kind)))
		}

		from := strings.TrimSpace(entry.From)
		if utf8.RuneCountInString(from) > 120 {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_limits", rel, ptrPrefix+"/from",
				"advisory 'from' must be <= 120 characters"))
		}
		to := strings.TrimSpace(entry.To)
		if utf8.RuneCountInString(to) > 120 {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_limits", rel, ptrPrefix+"/to",
				"advisory 'to' must be <= 120 characters"))
		}

		desc := strings.TrimSpace(entry.Desc)
		if desc == "" || utf8.RuneCountInString(desc) > 500 || strings.ContainsAny(desc, "<>") {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_desc", rel, ptrPrefix+"/desc",
				"advisory desc must be 1..=500 plain-text characters without '<' or '>'"))
		}

		sourceLabel := strings.TrimSpace(entry.SourceLabel)
		if sourceLabel == "" || utf8.RuneCountInString(sourceLabel) > 120 {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_source", rel, ptrPrefix+"/source_label",
				"advisory source_label must be 1..=120 non-whitespace characters"))
		}

		var sourceURL *string
		if entry.SourceURL != nil {
			u := strings.TrimSpace(*entry.SourceURL)
			if u != "" {
				if !strings.HasPrefix(u, "https://") || strings.ContainsAny(u, " \t\n\r") || len(u) > 512 {
					diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_source_url", rel, ptrPrefix+"/source_url",
						fmt.Sprintf("advisory source_url %q must start with https:// and contain no spaces", u)))
				} else {
					sourceURL = &u
				}
			}
		}

		stateCode := strings.ToLower(strings.TrimSpace(entry.State))
		if stateCode == "" {
			stateCode = "tx"
		}
		validBounds := defaultTexasValidBounds
		stateLabel := "Texas"
		if registry != nil {
			if st, ok := registry.ByCode(stateCode); ok {
				validBounds = st.ValidBounds
				stateLabel = st.Name
			} else if entry.State != "" {
				diags = append(diags, advisoryDiag(SeverityError, "unknown_advisory_state", rel, ptrPrefix+"/state",
					fmt.Sprintf("advisory references unknown state %q", entry.State)))
			}
		}

		switch {
		case entry.Lat != nil && entry.Lon != nil:
			lat, lon := *entry.Lat, *entry.Lon
			if math.IsNaN(lat) || math.IsNaN(lon) || math.IsInf(lat, 0) || math.IsInf(lon, 0) || !validBounds.Contains(lat, lon) {
				diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_coordinates", rel, ptrPrefix+"/lat",
					fmt.Sprintf("advisory coordinates (%v, %v) must be finite and within %s bounds", lat, lon, stateLabel)))
			}
		case entry.Lat == nil && entry.Lon == nil:
		default:
			diags = append(diags, advisoryDiag(SeverityError, "incomplete_advisory_coordinates", rel, ptrPrefix,
				"advisory lat and lon must either both be present or both omitted"))
		}

		seenRoutes := make(map[string]struct{}, len(entry.RouteIDs))
		for _, rid := range entry.RouteIDs {
			if _, ok := validRouteIDs[rid]; !ok {
				diags = append(diags, advisoryDiag(SeverityError, "unknown_advisory_route_id", rel, ptrPrefix+"/route_ids",
					fmt.Sprintf("advisory references unknown route_id %q", rid)))
			} else if _, dup := seenRoutes[rid]; dup {
				diags = append(diags, advisoryDiag(SeverityError, "duplicate_advisory_route_id", rel, ptrPrefix+"/route_ids",
					fmt.Sprintf("advisory repeats route_id %q", rid)))
			} else {
				seenRoutes[rid] = struct{}{}
			}
		}

		if entry.Comment != nil && utf8.RuneCountInString(*entry.Comment) > 1000 {
			diags = append(diags, advisoryDiag(SeverityError, "advisory_comment_too_long", rel, ptrPrefix+"/comment",
				"advisory comment must be <= 1000 characters"))
		}

		verifiedAt, verifiedOK := ParseDateOnly(entry.VerifiedOn)
		if !verifiedOK {
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_date", rel, ptrPrefix+"/verified_on",
				fmt.Sprintf("verified_on %q must be a valid YYYY-MM-DD date", entry.VerifiedOn)))
		}

		var resolvedValidUntil string
		switch {
		case entry.ValidUntil != nil && entry.ValidForDays == nil:
			untilStr := *entry.ValidUntil
			untilAt, ok := ParseDateOnly(untilStr)
			if !ok {
				diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_date", rel, ptrPrefix+"/valid_until",
					fmt.Sprintf("valid_until %q must be a valid YYYY-MM-DD date", untilStr)))
			} else if verifiedOK {
				spanDays := int(untilAt.Sub(verifiedAt).Hours() / 24)
				switch {
				case spanDays >= 0 && spanDays <= MaxValidityDays:
					resolvedValidUntil = untilStr
				case spanDays < 0:
					diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_validity_range", rel, ptrPrefix+"/valid_until",
						fmt.Sprintf("valid_until %q precedes verified_on %q", untilStr, entry.VerifiedOn)))
				default:
					diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_validity_range", rel, ptrPrefix+"/valid_until",
						fmt.Sprintf("advisory validity span cannot exceed %d days", MaxValidityDays)))
				}
			}
		case entry.ValidUntil == nil && entry.ValidForDays != nil:
			days := *entry.ValidForDays
			if days == 0 || days > MaxValidityDays {
				diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_validity_range", rel, ptrPrefix+"/valid_for_days",
					fmt.Sprintf("valid_for_days must be between 1 and %d", MaxValidityDays)))
			} else if verifiedOK {
				resolvedValidUntil = verifiedAt.AddDate(0, 0, int(days)).Format(time.DateOnly)
			}
		default:
			diags = append(diags, advisoryDiag(SeverityError, "invalid_advisory_validity", rel, ptrPrefix,
				"advisory must specify exactly one of valid_until or valid_for_days"))
		}

		if countErrors() == startErrors && resolvedValidUntil != "" {
			if resolvedValidUntil < todayYYYYMMDD {
				diags = append(diags, advisoryDiag(SeverityWarning, "expired_road_advisory", rel, ptrPrefix+"/valid_until",
					fmt.Sprintf("road advisory %q expired on %s (verified %s); it is hidden in runtime UI/API and should be pruned or refreshed", entry.ID, resolvedValidUntil, entry.VerifiedOn)))
			}
			sev := "info"
			if entry.Kind == "Z" {
				sev = "critical"
			} else if entry.Seal || entry.Kind == "D" || entry.Kind == "F" {
				sev = "warning"
			}
			routeIDs := slices.Clone(entry.RouteIDs)
			if routeIDs == nil {
				routeIDs = []string{}
			}
			resolved = append(resolved, ResolvedRoadAdvisory{
				ID:             entry.ID,
				Road:           road,
				Kind:           entry.Kind,
				Severity:       sev,
				Seal:           entry.Seal,
				From:           from,
				To:             to,
				Desc:           desc,
				Detour:         entry.Detour,
				Lat:            entry.Lat,
				Lon:            entry.Lon,
				RouteIDs:       routeIDs,
				State:          stateCode,
				JurisdictionID: entry.JurisdictionID,
				Source:         "curated",
				SourceLabel:    sourceLabel,
				SourceURL:      sourceURL,
				VerifiedOn:     entry.VerifiedOn,
				ValidUntil:     resolvedValidUntil,
			})
		}
	}

	slices.SortFunc(resolved, func(a, b ResolvedRoadAdvisory) int {
		return strings.Compare(a.ID, b.ID)
	})
	return resolved, diags
}

// Keep json import check clear for consumers.
var _ = json.Valid
