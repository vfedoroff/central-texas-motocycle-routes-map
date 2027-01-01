// Package conditions aggregates live road-condition feeds and curated advisories.
package conditions

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"
	_ "time/tzdata" // Embed IANA timezone database for distroless/static runtime.

	"github.com/hashicorp/golang-lru/v2/expirable"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
	"golang.org/x/sync/errgroup"
	"golang.org/x/sync/singleflight"
)

type Scope string

const (
	ScopeFederal   Scope = "federal"
	ScopeState     Scope = "state"
	ScopeRegional  Scope = "regional"
	ScopeCounty    Scope = "county"
	ScopeParish    Scope = "parish"
	ScopeBorough   Scope = "borough"
	ScopeMunicipal Scope = "municipal"
	ScopeCurated   Scope = "curated"
)

func ParseScope(raw string) (Scope, error) {
	s := Scope(strings.ToLower(strings.TrimSpace(raw)))
	switch s {
	case "":
		return "", nil
	case ScopeFederal, ScopeState, ScopeRegional, ScopeCounty, ScopeParish, ScopeBorough, ScopeMunicipal, ScopeCurated:
		return s, nil
	default:
		return "", fmt.Errorf("unsupported scope %q", raw)
	}
}

type Filter string

const (
	FilterAll      Filter = "all"
	FilterClosures Filter = "closures"
	FilterChipSeal Filter = "chip_seal"
)

func ParseFilter(raw string) (Filter, error) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "", "all":
		return FilterAll, nil
	case "closures", "closed":
		return FilterClosures, nil
	case "chip_seal", "seal":
		return FilterChipSeal, nil
	default:
		return "", fmt.Errorf("unsupported filter %q; expected one of: all, closures, chip_seal", raw)
	}
}

func ComputeETag(updatedAt string, filter Filter, routeID, stateCode string, scope Scope, includeGeom bool, total int) string {
	h := sha256.New()
	h.Write([]byte(updatedAt))
	h.Write([]byte("|"))
	h.Write([]byte(filter))
	h.Write([]byte("|"))
	h.Write([]byte(routeID))
	h.Write([]byte("|"))
	if includeGeom {
		h.Write([]byte("1"))
	} else {
		h.Write([]byte("0"))
	}
	h.Write([]byte("|"))
	h.Write([]byte(strconv.Itoa(total)))
	if stateCode != "" || scope != "" {
		h.Write([]byte("|"))
		h.Write([]byte(stateCode))
		h.Write([]byte("|"))
		h.Write([]byte(scope))
	}
	return fmt.Sprintf(`"cond-%s"`, matcher.EncodeHexPrefix(h.Sum(nil), 8))
}

type Alert struct {
	ID          string   `json:"id"`
	Road        string   `json:"road"`
	Kind        string   `json:"type"`
	Severity    string   `json:"severity"`
	Seal        bool     `json:"seal"`
	From        string   `json:"from"`
	To          string   `json:"to"`
	Desc        string   `json:"desc"`
	Detour      bool     `json:"detour"`
	Lat         *float64 `json:"lat,omitempty"`
	Lon         *float64 `json:"lon,omitempty"`
	RouteIDs    []string `json:"route_ids"`
	Source      *string  `json:"source,omitempty"`
	SourceID    string   `json:"source_id,omitempty"`
	SourceScope Scope    `json:"source_scope,omitempty"`
	States      []string `json:"states,omitempty"`
	VerifiedOn  *string  `json:"verified_on,omitempty"`
	ValidUntil  *string  `json:"valid_until,omitempty"`
	SourceLabel *string  `json:"source_label,omitempty"`
	SourceURL   *string  `json:"source_url,omitempty"`
}

func (a Alert) Priority() int {
	switch {
	case a.Kind == "Z":
		return 0
	case a.Seal:
		return 1
	case a.Kind == "D":
		return 2
	case a.Kind == "F":
		return 3
	default:
		return 4
	}
}

func (a Alert) MatchesFilter(f Filter) bool {
	switch f {
	case FilterClosures:
		return a.Kind == "Z"
	case FilterChipSeal:
		return a.Seal
	default:
		return true
	}
}

type FeatureProps struct {
	ID          string   `json:"id"`
	Road        string   `json:"road"`
	Kind        string   `json:"type"`
	Severity    string   `json:"severity"`
	Seal        bool     `json:"seal"`
	From        string   `json:"from"`
	To          string   `json:"to"`
	Desc        string   `json:"desc"`
	Detour      bool     `json:"detour"`
	RouteIDs    []string `json:"route_ids"`
	Source      *string  `json:"source,omitempty"`
	SourceID    string   `json:"source_id,omitempty"`
	SourceScope Scope    `json:"source_scope,omitempty"`
	States      []string `json:"states,omitempty"`
	VerifiedOn  *string  `json:"verified_on,omitempty"`
	ValidUntil  *string  `json:"valid_until,omitempty"`
	SourceLabel *string  `json:"source_label,omitempty"`
	SourceURL   *string  `json:"source_url,omitempty"`
}

type Feature struct {
	Type       string          `json:"type"`
	Geometry   json.RawMessage `json:"geometry"`
	Properties FeatureProps    `json:"properties"`
}

type Response struct {
	SchemaVersion     uint32    `json:"schema_version"`
	UpdatedAt         string    `json:"updated_at"`
	UpdatedLabel      string    `json:"updated_label"`
	Source            string    `json:"source"`
	Stale             bool      `json:"stale"`
	UpstreamError     *string   `json:"upstream_error,omitempty"`
	DegradedProviders []string  `json:"degraded_providers,omitempty"`
	Total             int       `json:"total"`
	Alerts            []Alert   `json:"alerts"`
	Features          []Feature `json:"features,omitempty"`
}

type Event struct {
	Alert    Alert
	Geometry json.RawMessage
}

type Provider interface {
	ID() string
	Scope() Scope
	States() []string
	Label() string
	TTL() time.Duration
	Timeout() time.Duration
	Fetch(ctx context.Context, m *matcher.Matcher, thresholdM float64) ([]Event, error)
}

type Snapshot struct {
	UpdatedAt         string
	UpdatedLabel      string
	Source            string
	Stale             bool
	UpstreamError     *string
	DegradedProviders []string
	Items             []Event
}

func (s *Snapshot) ToResponse(filter Filter, routeID string, scope Scope, includeGeom bool) Response {
	alerts := make([]Alert, 0, len(s.Items))
	var features []Feature
	if includeGeom {
		features = make([]Feature, 0, len(s.Items))
	}

	for _, item := range s.Items {
		a := item.Alert
		if !a.MatchesFilter(filter) {
			continue
		}
		if scope != "" && a.SourceScope != scope {
			continue
		}
		if routeID != "" && !slices.Contains(a.RouteIDs, routeID) {
			continue
		}
		if includeGeom && len(item.Geometry) > 0 && string(item.Geometry) != "null" {
			features = append(features, Feature{
				Type:     "Feature",
				Geometry: item.Geometry,
				Properties: FeatureProps{
					ID:          a.ID,
					Road:        a.Road,
					Kind:        a.Kind,
					Severity:    a.Severity,
					Seal:        a.Seal,
					From:        a.From,
					To:          a.To,
					Desc:        a.Desc,
					Detour:      a.Detour,
					RouteIDs:    a.RouteIDs,
					Source:      a.Source,
					SourceID:    a.SourceID,
					SourceScope: a.SourceScope,
					States:      a.States,
					VerifiedOn:  a.VerifiedOn,
					ValidUntil:  a.ValidUntil,
					SourceLabel: a.SourceLabel,
					SourceURL:   a.SourceURL,
				},
			})
		}
		alerts = append(alerts, a)
	}

	resp := Response{
		SchemaVersion:     1,
		UpdatedAt:         s.UpdatedAt,
		UpdatedLabel:      s.UpdatedLabel,
		Source:            s.Source,
		Stale:             s.Stale,
		UpstreamError:     s.UpstreamError,
		DegradedProviders: s.DegradedProviders,
		Total:             len(alerts),
		Alerts:            alerts,
	}
	if includeGeom {
		resp.Features = features
	}
	return resp
}

type cachedEntry struct {
	fetchedAt time.Time
	items     []Event
}

type failureEntry struct {
	failedAt time.Time
	errMsg   string
}

type Aggregator struct {
	matcher          *matcher.Matcher
	registry         *catalog.StateRegistry
	providers        []Provider
	manualAdvisories []catalog.ResolvedRoadAdvisory
	thresholdM       float64
	failureCooldown  time.Duration

	mu       sync.Mutex
	cache    *expirable.LRU[string, *cachedEntry]
	failures map[string]failureEntry
	group    singleflight.Group
}

const maxCachedProviders = 128

func NewAggregator(
	m *matcher.Matcher,
	registry *catalog.StateRegistry,
	providers []Provider,
	manualAdvisories []catalog.ResolvedRoadAdvisory,
	thresholdM float64,
	failureCooldown time.Duration,
) *Aggregator {
	return &Aggregator{
		matcher:          m,
		registry:         registry,
		providers:        providers,
		manualAdvisories: manualAdvisories,
		thresholdM:       thresholdM,
		failureCooldown:  failureCooldown,
		cache:            expirable.NewLRU[string, *cachedEntry](maxCachedProviders, nil, 0),
		failures:         make(map[string]failureEntry),
	}
}

func (a *Aggregator) CacheStatus() (bool, *uint64) {
	a.mu.Lock()
	defer a.mu.Unlock()
	var newest time.Time
	for _, k := range a.cache.Keys() {
		if entry, ok := a.cache.Peek(k); ok && entry.fetchedAt.After(newest) {
			newest = entry.fetchedAt
		}
	}
	if newest.IsZero() {
		return false, nil
	}
	age := uint64(max(time.Since(newest).Seconds(), 0))
	return true, &age
}

func (a *Aggregator) timezoneForState(stateCode string) string {
	if a.registry != nil && stateCode != "" {
		if st, ok := a.registry.ByCode(stateCode); ok && st.Timezone != "" {
			return st.Timezone
		}
	}
	return "America/Chicago"
}

func sourceLabelForProviders(selected []Provider) string {
	if len(selected) == 0 {
		return "Ride Atlas Advisories"
	}
	return selected[0].Label()
}

func (a *Aggregator) selectProviders(stateCode string) []Provider {
	if stateCode == "" {
		return a.providers
	}
	var selected []Provider
	for _, p := range a.providers {
		if slices.Contains(p.States(), stateCode) {
			selected = append(selected, p)
		}
	}
	return selected
}

func (a *Aggregator) fetchProvider(ctx context.Context, p Provider) ([]Event, bool, string, error) {
	id := p.ID()
	a.mu.Lock()
	if entry, ok := a.cache.Get(id); ok && time.Since(entry.fetchedAt) < p.TTL() {
		items := entry.items
		a.mu.Unlock()
		return items, false, "", nil
	}
	a.mu.Unlock()

	type sfResult struct {
		items    []Event
		stale    bool
		errMsg   string
		fatalErr error
	}

	v, _, _ := a.group.Do(id, func() (any, error) {
		a.mu.Lock()
		if entry, ok := a.cache.Get(id); ok && time.Since(entry.fetchedAt) < p.TTL() {
			items := entry.items
			a.mu.Unlock()
			return sfResult{items: items}, nil
		}
		if a.failureCooldown > 0 {
			if fe, ok := a.failures[id]; ok && time.Since(fe.failedAt) < a.failureCooldown {
				staleEntry, hasStale := a.cache.Get(id)
				a.mu.Unlock()
				if hasStale {
					return sfResult{items: staleEntry.items, stale: true, errMsg: fe.errMsg}, nil
				}
				return sfResult{fatalErr: fmt.Errorf("%s", fe.errMsg)}, nil
			}
		}
		a.mu.Unlock()

		fetchCtx := ctx
		var cancel context.CancelFunc
		if p.Timeout() > 0 {
			fetchCtx, cancel = context.WithTimeout(ctx, p.Timeout())
			defer cancel()
		}

		items, err := p.Fetch(fetchCtx, a.matcher, a.thresholdM)
		if err != nil {
			msg := err.Error()
			a.mu.Lock()
			a.failures[id] = failureEntry{failedAt: time.Now(), errMsg: msg}
			staleEntry, hasStale := a.cache.Get(id)
			a.mu.Unlock()
			if hasStale {
				return sfResult{items: staleEntry.items, stale: true, errMsg: msg}, nil
			}
			return sfResult{fatalErr: err}, nil
		}

		a.mu.Lock()
		a.cache.Add(id, &cachedEntry{fetchedAt: time.Now(), items: items})
		delete(a.failures, id)
		a.mu.Unlock()
		return sfResult{items: items}, nil
	})

	res := v.(sfResult)
	return res.items, res.stale, res.errMsg, res.fatalErr
}

func (a *Aggregator) Get(ctx context.Context, stateCode string) (*Snapshot, error) {
	stateCode = strings.ToLower(strings.TrimSpace(stateCode))
	selected := a.selectProviders(stateCode)
	tz := a.timezoneForState(stateCode)
	now := time.Now().UTC()
	today := LocalDateOnly(now, tz)

	type provResult struct {
		items  []Event
		stale  bool
		errMsg string
		err    error
	}
	results := make([]provResult, len(selected))

	var g errgroup.Group
	for i, p := range selected {
		g.Go(func() error {
			items, stale, errMsg, err := a.fetchProvider(ctx, p)
			results[i] = provResult{items: items, stale: stale, errMsg: errMsg, err: err}
			return nil
		})
	}
	_ = g.Wait()

	var (
		allItems       []Event
		degraded       []string
		anyLiveSuccess bool
		anyStale       bool
		firstErrMsg    string
	)
	for i, r := range results {
		if r.err != nil {
			degraded = append(degraded, selected[i].ID())
			if firstErrMsg == "" {
				firstErrMsg = r.err.Error()
			}
			continue
		}
		if r.stale {
			anyStale = true
			degraded = append(degraded, selected[i].ID())
			if firstErrMsg == "" && r.errMsg != "" {
				firstErrMsg = r.errMsg
			}
		} else {
			anyLiveSuccess = true
		}
		allItems = append(allItems, r.items...)
	}

	if len(selected) > 0 && !anyLiveSuccess && !anyStale {
		return nil, fmt.Errorf("%s", firstErrMsg)
	}

	merged := MergeManualAdvisories(allItems, a.manualAdvisories, stateCode, today)
	var upstreamErr *string
	if firstErrMsg != "" && (anyStale || len(degraded) > 0) {
		upstreamErr = &firstErrMsg
	}

	slices.Sort(degraded)
	return &Snapshot{
		UpdatedAt:         now.Format(time.RFC3339),
		UpdatedLabel:      FormatLocalTimeLabel(now, tz),
		Source:            sourceLabelForProviders(selected),
		Stale:             anyStale && !anyLiveSuccess,
		UpstreamError:     upstreamErr,
		DegradedProviders: degraded,
		Items:             merged,
	}, nil
}

func MergeManualAdvisories(base []Event, manual []catalog.ResolvedRoadAdvisory, stateCode, today string) []Event {
	out := make([]Event, 0, len(base)+len(manual))
	out = append(out, base...)

	for _, adv := range manual {
		if adv.ValidUntil < today {
			continue
		}
		if stateCode != "" && adv.State != "" && adv.State != stateCode {
			continue
		}
		var geom json.RawMessage
		if adv.Lat != nil && adv.Lon != nil {
			if b, err := json.Marshal(map[string]any{
				"type":        "Point",
				"coordinates": []float64{*adv.Lon, *adv.Lat},
			}); err == nil {
				geom = b
			}
		}
		src := adv.Source
		srcLabel := adv.SourceLabel
		verified := adv.VerifiedOn
		validUntil := adv.ValidUntil
		routeIDs := slices.Clone(adv.RouteIDs)
		if routeIDs == nil {
			routeIDs = []string{}
		}
		var states []string
		if adv.State != "" {
			states = []string{adv.State}
		}
		out = append(out, Event{
			Alert: Alert{
				ID:          adv.ID,
				Road:        adv.Road,
				Kind:        adv.Kind,
				Severity:    adv.Severity,
				Seal:        adv.Seal,
				From:        adv.From,
				To:          adv.To,
				Desc:        adv.Desc,
				Detour:      adv.Detour,
				Lat:         adv.Lat,
				Lon:         adv.Lon,
				RouteIDs:    routeIDs,
				Source:      &src,
				SourceID:    "curated",
				SourceScope: ScopeCurated,
				States:      states,
				VerifiedOn:  &verified,
				ValidUntil:  &validUntil,
				SourceLabel: &srcLabel,
				SourceURL:   adv.SourceURL,
			},
			Geometry: geom,
		})
	}

	sortEvents(out)
	return out
}

func sortEvents(events []Event) {
	slices.SortFunc(events, func(a, b Event) int {
		if pa, pb := a.Alert.Priority(), b.Alert.Priority(); pa != pb {
			return pa - pb
		}
		if c := strings.Compare(a.Alert.Road, b.Alert.Road); c != 0 {
			return c
		}
		return strings.Compare(a.Alert.ID, b.Alert.ID)
	})
}

func loadLocationOrUTC(tzName string) *time.Location {
	if tzName != "" {
		if loc, err := time.LoadLocation(tzName); err == nil {
			return loc
		}
	}
	return time.UTC
}

func shortTZLabel(zone string) string {
	switch zone {
	case "CST", "CDT":
		return "CT"
	case "EST", "EDT":
		return "ET"
	case "MST", "MDT":
		return "MT"
	case "PST", "PDT":
		return "PT"
	default:
		return zone
	}
}

func FormatLocalTimeLabel(utc time.Time, tzName string) string {
	local := utc.In(loadLocationOrUTC(tzName))
	hour24 := local.Hour()
	amPM := "AM"
	var hour12 int
	switch {
	case hour24 == 0:
		hour12 = 12
	case hour24 >= 1 && hour24 <= 11:
		hour12 = hour24
	case hour24 == 12:
		hour12 = 12
		amPM = "PM"
	default:
		hour12 = hour24 - 12
		amPM = "PM"
	}
	zone, _ := local.Zone()
	return fmt.Sprintf("%d:%02d %s %s", hour12, local.Minute(), amPM, shortTZLabel(zone))
}

func LocalDateOnly(utc time.Time, tzName string) string {
	return utc.In(loadLocationOrUTC(tzName)).Format(time.DateOnly)
}
