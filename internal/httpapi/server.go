// Package httpapi serves the Ride Atlas HTTP API using net/http.ServeMux.
package httpapi

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/auth"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/conditions"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/engagement"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/reports"
)

const (
	ServiceVersion   = "0.1.0"
	maxJSONBodyBytes = 16_384
)

type BootstrapEndpoints struct {
	CatalogIndex string `json:"catalog_index"`
	PostsIndex   string `json:"posts_index"`
	Conditions   string `json:"conditions"`
	Health       string `json:"health"`
	Engagement   string `json:"engagement"`
	Reports      string `json:"reports"`
}

type BootstrapFeatures struct {
	Blog          bool `json:"blog"`
	ConditionsAPI bool `json:"conditions_api"`
	OfflinePacks  bool `json:"offline_packs"`
	Engagement    bool `json:"engagement"`
	Reports       bool `json:"reports"`
}

type BootstrapAuthConfig struct {
	Enabled    bool     `json:"enabled"`
	ProjectID  string   `json:"project_id"`
	APIKey     string   `json:"api_key"`
	AuthDomain string   `json:"auth_domain"`
	Providers  []string `json:"providers"`
}

type BootstrapData struct {
	SchemaVersion  uint32                  `json:"schema_version"`
	CatalogVersion string                  `json:"catalog_version"`
	MinIOSVersion  string                  `json:"min_ios_version"`
	SiteURL        string                  `json:"site_url"`
	Endpoints      BootstrapEndpoints      `json:"endpoints"`
	Counts         matcher.BootstrapCounts `json:"counts"`
	Features       BootstrapFeatures       `json:"features"`
	Auth           *BootstrapAuthConfig    `json:"auth,omitempty"`
}

func NewBootstrapData(siteURL, catalogVersion string, counts matcher.BootstrapCounts) BootstrapData {
	base := strings.TrimRight(siteURL, "/")
	return BootstrapData{
		SchemaVersion:  1,
		CatalogVersion: catalogVersion,
		MinIOSVersion:  "1.0.0",
		SiteURL:        base,
		Endpoints: BootstrapEndpoints{
			CatalogIndex: base + "/catalog-index.json",
			PostsIndex:   base + "/data/posts-index.json",
			Conditions:   "/api/v1/conditions",
			Health:       "/api/v1/health",
			Engagement:   "/api/v1/engagement",
			Reports:      "/api/v1/reports",
		},
		Counts: counts,
		Features: BootstrapFeatures{
			Blog:          true,
			ConditionsAPI: true,
			OfflinePacks:  true,
		},
	}
}

func (b BootstrapData) WithEngagement(engagementEnabled, reportsEnabled bool, authCfg *BootstrapAuthConfig) BootstrapData {
	b.Features.Engagement = engagementEnabled
	b.Features.Reports = reportsEnabled
	b.Auth = authCfg
	return b
}

type State struct {
	Conditions    *conditions.Aggregator
	Registry      *catalog.StateRegistry
	BootstrapJSON []byte
	BootstrapETag string
	RoutesIndexed int
	AbuseGuard    *AbuseGuard
	SiteURL       string
	CatalogIDs    *matcher.CatalogIDs
	TokenVerifier auth.Verifier
	Engagement    *engagement.Service
	Reports       reports.Sink
}

func NewState(cond *conditions.Aggregator, bootstrap BootstrapData, routesIndexed int, guard *AbuseGuard) *State {
	raw, err := json.Marshal(bootstrap)
	if err != nil {
		panic(fmt.Sprintf("marshal bootstrap json: %v", err))
	}
	sum := sha256.Sum256(raw)
	return &State{
		Conditions:    cond,
		BootstrapJSON: raw,
		BootstrapETag: fmt.Sprintf(`"boot-%s"`, matcher.EncodeHexPrefix(sum[:], 8)),
		RoutesIndexed: routesIndexed,
		AbuseGuard:    guard,
		SiteURL:       bootstrap.SiteURL,
		CatalogIDs:    matcher.NewCatalogIDs(),
	}
}

func (s *State) WithRegistry(reg *catalog.StateRegistry) *State {
	s.Registry = reg
	return s
}

func (s *State) WithCommunity(ids *matcher.CatalogIDs, verifier auth.Verifier, eng *engagement.Service, rep reports.Sink) *State {
	s.CatalogIDs = ids
	s.TokenVerifier = verifier
	s.Engagement = eng
	s.Reports = rep
	return s
}

type HealthResponse struct {
	Status        string  `json:"status"`
	Service       string  `json:"service"`
	Version       string  `json:"version"`
	RoutesIndexed int     `json:"routes_indexed"`
	CacheWarm     bool    `json:"cache_warm"`
	CacheAgeSecs  *uint64 `json:"cache_age_secs"`
}

type ErrorResponse struct {
	Error   string `json:"error"`
	Message string `json:"message"`
}

func NewHandler(state *State, corsOrigins string) http.Handler {
	mux := http.NewServeMux()
	h := &handler{state: state}

	mux.HandleFunc("GET /api/v1/health", h.health)
	mux.HandleFunc("GET /api/v1/health/", h.health)
	mux.HandleFunc("GET /api/v1/bootstrap", h.bootstrap)
	mux.HandleFunc("GET /api/v1/bootstrap/", h.bootstrap)
	mux.HandleFunc("GET /api/v1/conditions", h.conditions)
	mux.HandleFunc("GET /api/v1/conditions/", h.conditions)
	mux.HandleFunc("GET /api/v1/engagement", h.engagementSummary)
	mux.HandleFunc("GET /api/v1/engagement/", h.engagementSummary)
	mux.HandleFunc("PUT /api/v1/engagement/{kind}/{id}", h.updateVote)
	mux.HandleFunc("DELETE /api/v1/me", h.deleteMe)
	mux.HandleFunc("GET /api/v1/me/engagement", h.meEngagement)
	mux.HandleFunc("POST /api/v1/me/sync-local", h.syncLocal)
	mux.HandleFunc("PUT /api/v1/me/profile", h.updateProfile)
	mux.HandleFunc("POST /api/v1/reports", h.createReport)
	mux.HandleFunc("POST /api/v1/reports/", h.createReport)
	mux.HandleFunc("/", h.notFound)

	var root http.Handler = mux
	root = CompressionMiddleware(root)
	root = AbuseProtectionMiddleware(state.AbuseGuard, root)
	root = CORSMiddleware(corsOrigins, root)
	root = loggingMiddleware(root)
	return root
}

func loggingMiddleware(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		start := time.Now()
		next.ServeHTTP(w, r)
		slog.Debug("http request", "method", r.Method, "path", r.URL.Path, "duration_ms", time.Since(start).Milliseconds())
	})
}

type handler struct {
	state *State
}

func writeJSON(w http.ResponseWriter, status int, cacheControl string, v any) {
	w.Header().Set("Content-Type", "application/json")
	if cacheControl != "" {
		w.Header().Set("Cache-Control", cacheControl)
	}
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func writeJSONBytes(w http.ResponseWriter, data []byte, etag, cacheControl string) {
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("ETag", etag)
	w.Header().Set("Cache-Control", cacheControl)
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(data)
}

func writeAPIError(w http.ResponseWriter, status int, code, msg string) {
	writeJSON(w, status, "no-store", ErrorResponse{Error: code, Message: msg})
}

func writeBadRequest(w http.ResponseWriter, code, msg string) {
	writeAPIError(w, http.StatusBadRequest, code, msg)
}

func decodeBody(w http.ResponseWriter, r *http.Request, dst any) bool {
	r.Body = http.MaxBytesReader(w, r.Body, maxJSONBodyBytes)
	if err := json.NewDecoder(r.Body).Decode(dst); err != nil {
		writeBadRequest(w, "invalid_json", "Invalid JSON request body.")
		return false
	}
	return true
}

func etagMatches(headers http.Header, etag string) bool {
	raw := headers.Get("If-None-Match")
	if raw == "" {
		return false
	}
	target := strings.TrimPrefix(strings.TrimSpace(etag), "W/")
	for candidate := range strings.SplitSeq(raw, ",") {
		c := strings.TrimSpace(candidate)
		if c == "*" || strings.TrimPrefix(c, "W/") == target {
			return true
		}
	}
	return false
}

func isValidCatalogSlug(id string) bool {
	if id == "" || len(id) > 96 {
		return false
	}
	for i := range len(id) {
		b := id[i]
		isLower := b >= 'a' && b <= 'z'
		isDigit := b >= '0' && b <= '9'
		if !isLower && !isDigit && b != '-' {
			return false
		}
	}
	return true
}

func (h *handler) requireUser(w http.ResponseWriter, r *http.Request) (*auth.User, bool) {
	if h.state.TokenVerifier == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "auth_disabled", "User sign-in is not configured on this server.")
		return nil, false
	}
	token, ok := auth.ExtractBearerToken(r.Header)
	if !ok {
		writeAPIError(w, http.StatusUnauthorized, "missing_token", "Sign in required.")
		return nil, false
	}
	user, authErr := h.state.TokenVerifier.VerifyIDToken(r.Context(), token)
	if authErr != nil {
		switch authErr.Kind {
		case auth.ErrMissingToken:
			writeAPIError(w, http.StatusUnauthorized, "missing_token", "Sign in required.")
		case auth.ErrInvalidToken:
			writeAPIError(w, http.StatusUnauthorized, "invalid_token", authErr.Message)
		case auth.ErrUnavailable:
			slog.Warn("JWT verifier unavailable", "error", authErr.Message)
			writeAPIError(w, http.StatusServiceUnavailable, "auth_unavailable", "Authentication service temporarily unavailable.")
		}
		return nil, false
	}
	return user, true
}

func (h *handler) notFound(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusNotFound, "public, max-age=60", ErrorResponse{
		Error:   "not_found",
		Message: "Endpoint not found.",
	})
}

func (h *handler) health(w http.ResponseWriter, _ *http.Request) {
	warm, age := h.state.Conditions.CacheStatus()
	writeJSON(w, http.StatusOK, "no-store", HealthResponse{
		Status:        "ok",
		Service:       "ride-atlas-api",
		Version:       ServiceVersion,
		RoutesIndexed: h.state.RoutesIndexed,
		CacheWarm:     warm,
		CacheAgeSecs:  age,
	})
}

func (h *handler) bootstrap(w http.ResponseWriter, r *http.Request) {
	if r.URL.RawQuery != "" {
		writeBadRequest(w, "unknown_query_param", "bootstrap does not accept query parameters")
		return
	}
	const cacheControl = "public, max-age=60, s-maxage=60"
	if etagMatches(r.Header, h.state.BootstrapETag) {
		w.Header().Set("ETag", h.state.BootstrapETag)
		w.Header().Set("Cache-Control", cacheControl)
		w.WriteHeader(http.StatusNotModified)
		return
	}
	h.state.AbuseGuard.RecordEgressBytes(uint64(len(h.state.BootstrapJSON)))
	writeJSONBytes(w, h.state.BootstrapJSON, h.state.BootstrapETag, cacheControl)
}

func (h *handler) conditions(w http.ResponseWriter, r *http.Request) {
	q := r.URL.Query()
	for key := range q {
		switch key {
		case "route_id", "filter", "include_geometry", "state", "scope":
		default:
			writeBadRequest(w, "unknown_query_param", fmt.Sprintf("unsupported query parameter '%s'", key))
			return
		}
	}

	filter, err := conditions.ParseFilter(q.Get("filter"))
	if err != nil {
		writeBadRequest(w, "invalid_filter", err.Error())
		return
	}

	scope, err := conditions.ParseScope(q.Get("scope"))
	if err != nil {
		writeBadRequest(w, "invalid_scope", err.Error())
		return
	}

	stateCode := strings.ToLower(strings.TrimSpace(q.Get("state")))
	if stateCode != "" && h.state.Registry != nil && len(h.state.Registry.States) > 0 {
		if _, ok := h.state.Registry.ByCode(stateCode); !ok {
			writeBadRequest(w, "invalid_state", fmt.Sprintf("unknown state '%s'", stateCode))
			return
		}
	}

	routeID := strings.TrimSpace(q.Get("route_id"))
	if routeID != "" && !isValidCatalogSlug(routeID) {
		writeBadRequest(w, "invalid_route_id", "route_id must be <= 96 lowercase alphanumeric/hyphen characters")
		return
	}

	includeGeom := true
	switch strings.ToLower(strings.TrimSpace(q.Get("include_geometry"))) {
	case "", "true":
	case "false":
		includeGeom = false
	default:
		writeBadRequest(w, "invalid_parameter", "include_geometry must be 'true' or 'false'")
		return
	}

	snapshot, err := h.state.Conditions.Get(r.Context(), stateCode)
	if err != nil {
		writeAPIError(w, http.StatusServiceUnavailable, "upstream_unavailable", err.Error())
		return
	}

	cacheHeader := "public, max-age=300, s-maxage=600, stale-while-revalidate=600"
	if snapshot.Stale {
		cacheHeader = "no-store"
	}

	body := snapshot.ToResponse(filter, routeID, scope, includeGeom)
	etag := conditions.ComputeETag(body.UpdatedAt, filter, routeID, stateCode, scope, includeGeom, body.Total)

	if !body.Stale && etagMatches(r.Header, etag) {
		w.Header().Set("ETag", etag)
		w.Header().Set("Cache-Control", cacheHeader)
		w.WriteHeader(http.StatusNotModified)
		return
	}

	data, err := json.Marshal(body)
	if err != nil {
		writeAPIError(w, http.StatusInternalServerError, "serialization_error", err.Error())
		return
	}
	h.state.AbuseGuard.RecordEgressBytes(uint64(len(data)))
	writeJSONBytes(w, data, etag, cacheHeader)
}

func (h *handler) engagementSummary(w http.ResponseWriter, r *http.Request) {
	if r.URL.RawQuery != "" {
		writeBadRequest(w, "unknown_query_param", "engagement summary does not accept query parameters")
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	data, etag, err := h.state.Engagement.SummaryEncoded(r.Context())
	if err != nil {
		slog.Warn("failed to fetch engagement summary", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not load engagement counts right now.")
		return
	}
	const cacheControl = "public, max-age=30, s-maxage=60"
	if etagMatches(r.Header, etag) {
		w.Header().Set("ETag", etag)
		w.Header().Set("Cache-Control", cacheControl)
		w.WriteHeader(http.StatusNotModified)
		return
	}
	h.state.AbuseGuard.RecordEgressBytes(uint64(len(data)))
	writeJSONBytes(w, data, etag, cacheControl)
}

func (h *handler) meEngagement(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	data, err := h.state.Engagement.UserState(r.Context(), user.UID, user.DisplayName)
	if err != nil {
		slog.Warn("failed to fetch user engagement state", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not load your saved reactions right now.")
		return
	}
	writeJSON(w, http.StatusOK, "no-store", data)
}

func (h *handler) updateVote(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if retry, allowed := h.state.AbuseGuard.UserWriteLimiter.Check(user.UID); !allowed {
		WriteRateLimited(w, "user_rate_limited", retry)
		return
	}
	if h.state.AbuseGuard.WriteBudget.IsExceeded() {
		writeAPIError(w, http.StatusServiceUnavailable, "write_budget_guard_active", "Daily write limit reached; please try again tomorrow.")
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	kind, validKind := engagement.ParseEntityKind(r.PathValue("kind"))
	if !validKind {
		writeBadRequest(w, "invalid_kind", "kind must be route, place, or post")
		return
	}
	id := r.PathValue("id")
	if !isValidCatalogSlug(id) {
		writeBadRequest(w, "invalid_id", "invalid catalog object id")
		return
	}
	var payload engagement.UpdateRequest
	if !decodeBody(w, r, &payload) {
		return
	}
	if err := payload.ValidateFor(kind); err != nil {
		writeBadRequest(w, "invalid_payload", err.Error())
		return
	}
	if !h.state.Engagement.CatalogIDs.Contains(string(kind), id) {
		writeAPIError(w, http.StatusNotFound, "not_found", fmt.Sprintf("%s '%s' not found", kind, id))
		return
	}
	resp, writes, err := h.state.Engagement.UpdateVote(r.Context(), user.UID, kind, id, payload, user.DisplayName)
	if err != nil {
		slog.Warn("failed to update vote", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not save your reaction right now.")
		return
	}
	h.state.AbuseGuard.RecordFirestoreWrites(writes)
	writeJSON(w, http.StatusOK, "no-store", resp)
}

func (h *handler) syncLocal(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if retry, allowed := h.state.AbuseGuard.UserWriteLimiter.Check(user.UID); !allowed {
		WriteRateLimited(w, "user_rate_limited", retry)
		return
	}
	var payload engagement.SyncLocalRequest
	if !decodeBody(w, r, &payload) {
		return
	}
	if len(payload.RodeRoutes) > engagement.MaxSyncItems ||
		len(payload.BeenPlaces) > engagement.MaxSyncItems ||
		len(payload.BookmarkedRoutes) > engagement.MaxSyncItems ||
		len(payload.BookmarkedPlaces) > engagement.MaxSyncItems {
		writeBadRequest(w, "too_many_items", fmt.Sprintf("at most %d routes or places can be synced at once", engagement.MaxSyncItems))
		return
	}
	if h.state.AbuseGuard.WriteBudget.IsExceeded() {
		writeAPIError(w, http.StatusServiceUnavailable, "write_budget_guard_active", "Daily write limit reached; please try again tomorrow.")
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	resp, writes, err := h.state.Engagement.SyncLocal(
		r.Context(), user.UID,
		payload.RodeRoutes, payload.BeenPlaces,
		payload.BookmarkedRoutes, payload.BookmarkedPlaces,
		user.DisplayName,
	)
	if err != nil {
		slog.Warn("failed to sync local check-ins", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not sync local check-ins right now.")
		return
	}
	h.state.AbuseGuard.RecordFirestoreWrites(writes)
	writeJSON(w, http.StatusOK, "no-store", resp)
}

func (h *handler) updateProfile(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if retry, allowed := h.state.AbuseGuard.UserWriteLimiter.Check(user.UID); !allowed {
		WriteRateLimited(w, "user_rate_limited", retry)
		return
	}
	if h.state.AbuseGuard.WriteBudget.IsExceeded() {
		writeAPIError(w, http.StatusServiceUnavailable, "write_budget_guard_active", "Daily write limit reached; please try again tomorrow.")
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	var payload engagement.UpdateProfileRequest
	if !decodeBody(w, r, &payload) {
		return
	}
	profile, writes, err := h.state.Engagement.UpdateProfile(r.Context(), user.UID, payload.DisplayName, payload.Bike)
	if err != nil {
		slog.Warn("failed to update profile", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not update your profile right now.")
		return
	}
	h.state.AbuseGuard.RecordFirestoreWrites(writes)
	writeJSON(w, http.StatusOK, "no-store", profile)
}

func (h *handler) deleteMe(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if retry, allowed := h.state.AbuseGuard.UserWriteLimiter.Check(user.UID); !allowed {
		WriteRateLimited(w, "user_rate_limited", retry)
		return
	}
	if h.state.Engagement == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_disabled", "Engagement features are not enabled.")
		return
	}
	writes, err := h.state.Engagement.DeleteUser(r.Context(), user.UID)
	if err != nil {
		slog.Warn("failed to delete user data", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "engagement_unavailable", "Could not delete your account data right now.")
		return
	}
	h.state.AbuseGuard.RecordFirestoreWrites(writes)
	w.Header().Set("Cache-Control", "no-store")
	w.WriteHeader(http.StatusNoContent)
}

func (h *handler) createReport(w http.ResponseWriter, r *http.Request) {
	user, ok := h.requireUser(w, r)
	if !ok {
		return
	}
	if h.state.Reports == nil {
		writeAPIError(w, http.StatusServiceUnavailable, "reports_disabled", "In-app reporting is not configured on this server.")
		return
	}
	if retry, allowed := h.state.AbuseGuard.UserReportLimiter.Check(user.UID); !allowed {
		WriteRateLimited(w, "report_rate_limited", retry)
		return
	}
	if h.state.AbuseGuard.ReportBudget.IsExceeded() {
		writeAPIError(w, http.StatusServiceUnavailable, "report_budget_guard_active", "Daily report submission limit reached. Please try again tomorrow.")
		return
	}
	var payload reports.CreateRequest
	if !decodeBody(w, r, &payload) {
		return
	}

	reporterName := engagement.SanitizeDisplayName(user.DisplayName)
	var reporterBike *string
	if h.state.Engagement != nil {
		if me, err := h.state.Engagement.UserState(r.Context(), user.UID, user.DisplayName); err == nil {
			reporterName = me.Profile.DisplayName
			reporterBike = me.Profile.Bike
		}
	}

	issue, valErr := reports.PrepareIssue(payload, h.state.CatalogIDs, h.state.SiteURL, user.UID, reporterName, reporterBike)
	if valErr != nil {
		if valErr.Kind == reports.ErrNotFound {
			writeAPIError(w, http.StatusNotFound, "not_found", valErr.Message)
		} else {
			writeBadRequest(w, "invalid_report", valErr.Message)
		}
		return
	}

	submitted, err := h.state.Reports.Submit(r.Context(), issue)
	if err != nil {
		slog.Warn("failed to submit report issue", "error", err)
		writeAPIError(w, http.StatusServiceUnavailable, "report_submission_failed", "Could not submit your report right now. Please try again later.")
		return
	}
	h.state.AbuseGuard.RecordReportSubmitted()
	writeJSON(w, http.StatusCreated, "no-store", reports.CreateResponse{
		Status:      "submitted",
		IssueNumber: submitted.IssueNumber,
		IssueURL:    submitted.IssueURL,
	})
}

func RunFromEnv(ctx context.Context) error {
	level := slog.LevelInfo
	if strings.EqualFold(os.Getenv("LOG_LEVEL"), "debug") {
		level = slog.LevelDebug
	}
	slog.SetDefault(slog.New(slog.NewJSONHandler(os.Stdout, &slog.HandlerOptions{Level: level})))

	cfg := LoadConfigFromEnv()
	snapshot, err := matcher.LoadSnapshot(cfg.ContentRoot)
	if err != nil {
		return fmt.Errorf("failed to load catalog snapshot from %q: %w", cfg.ContentRoot, err)
	}

	var (
		verifier auth.Verifier
		engSvc   *engagement.Service
		authCfg  *BootstrapAuthConfig
		closers  []func() error
	)
	defer func() {
		for _, fn := range closers {
			_ = fn()
		}
	}()

	backend := cfg.ResolvedEngagementBackend()
	switch backend {
	case "firestore":
		if cfg.FirebaseProjectID == "" {
			return errors.New("FIREBASE_PROJECT_ID required for firestore backend")
		}
		fbVerifier, err := auth.NewFirebaseVerifier(ctx, cfg.FirebaseProjectID)
		if err != nil {
			return err
		}
		verifier = fbVerifier
		fsStore, err := engagement.NewFirestoreStore(ctx, cfg.FirebaseProjectID)
		if err != nil {
			return err
		}
		closers = append(closers, fsStore.Close)
		engSvc = engagement.NewService(fsStore, snapshot.CatalogIDs, time.Duration(cfg.EngagementCacheTTLSecs)*time.Second)
		if cfg.FirebaseWebAPIKey != "" && cfg.FirebaseAuthDomain != "" {
			authCfg = &BootstrapAuthConfig{
				Enabled:    true,
				ProjectID:  cfg.FirebaseProjectID,
				APIKey:     cfg.FirebaseWebAPIKey,
				AuthDomain: cfg.FirebaseAuthDomain,
				Providers:  []string{"apple", "google"},
			}
		}
	case "memory":
		if cfg.FirebaseProjectID != "" {
			fbVerifier, err := auth.NewFirebaseVerifier(ctx, cfg.FirebaseProjectID)
			if err != nil {
				return err
			}
			verifier = fbVerifier
		} else {
			verifier = auth.DevVerifier{}
		}
		memStore := engagement.NewMemoryStore()
		engSvc = engagement.NewService(memStore, snapshot.CatalogIDs, time.Duration(cfg.EngagementCacheTTLSecs)*time.Second)
		if cfg.FirebaseProjectID != "" && cfg.FirebaseWebAPIKey != "" && cfg.FirebaseAuthDomain != "" {
			authCfg = &BootstrapAuthConfig{
				Enabled:    true,
				ProjectID:  cfg.FirebaseProjectID,
				APIKey:     cfg.FirebaseWebAPIKey,
				AuthDomain: cfg.FirebaseAuthDomain,
				Providers:  []string{"apple", "google"},
			}
		} else if cfg.FirebaseProjectID == "" {
			authCfg = &BootstrapAuthConfig{
				Enabled:   true,
				Providers: []string{"dev"},
			}
		}
	}

	var reportSink reports.Sink
	if cfg.GitHubIssuesToken != "" {
		sink, err := reports.NewGitHubSink(cfg.GitHubIssuesToken, cfg.GitHubRepository)
		if err != nil {
			return err
		}
		reportSink = sink
	} else if backend == "memory" {
		reportSink = reports.NewMemorySink()
	}

	bootstrap := NewBootstrapData(cfg.SiteURL, snapshot.CatalogVersion, snapshot.Counts).
		WithEngagement(engSvc != nil, reportSink != nil && verifier != nil, authCfg)

	providers := []conditions.Provider{
		conditions.NewTxDOTProvider(conditions.NewTxDOTFetcher(), time.Duration(cfg.ConditionsCacheTTLSecs)*time.Second),
	}
	condAgg := conditions.NewAggregator(
		snapshot.Matcher,
		snapshot.Registry,
		providers,
		snapshot.ManualAdvisories,
		cfg.MatchThresholdM,
		time.Duration(cfg.UpstreamFailureCooldownSecs)*time.Second,
	)

	guard := NewAbuseGuard(AbuseGuardConfig{
		PerIP: RateLimitConfig{
			PerMinute:  cfg.RateLimitPerMin,
			Burst:      cfg.RateLimitBurst,
			MaxBuckets: cfg.RateLimitMaxBuckets,
		},
		Global: RateLimitConfig{
			PerMinute:  cfg.GlobalRateLimitPerMin,
			Burst:      cfg.GlobalRateLimitBurst,
			MaxBuckets: 1,
		},
		Health: RateLimitConfig{
			PerMinute:  120,
			Burst:      30,
			MaxBuckets: 2048,
		},
		UserWrite: RateLimitConfig{
			PerMinute:  cfg.UserWriteRateLimitPerMin,
			Burst:      cfg.UserWriteRateLimitBurst,
			MaxBuckets: 10_000,
		},
		UserReportPerHour:       cfg.UserReportRateLimitPerHour,
		UserReportBurst:         cfg.UserReportRateLimitBurst,
		MaxInFlight:             cfg.MaxInFlightRequests,
		RequestTimeout:          time.Duration(cfg.RequestTimeoutSecs) * time.Second,
		TrustedProxyHops:        cfg.TrustedProxyHops,
		MaxDailyEgressBytes:     cfg.MaxDailyEgressMB * 1024 * 1024,
		MaxDailyFirestoreWrites: cfg.MaxDailyFirestoreWrites,
		MaxDailyReports:         cfg.MaxDailyReports,
	})

	state := NewState(condAgg, bootstrap, snapshot.Matcher.RouteCount(), guard).
		WithRegistry(snapshot.Registry).
		WithCommunity(snapshot.CatalogIDs, verifier, engSvc, reportSink)

	srv := &http.Server{
		Addr:              fmt.Sprintf("0.0.0.0:%d", cfg.Port),
		Handler:           NewHandler(state, cfg.CORSAllowedOrigins),
		ReadHeaderTimeout: 5 * time.Second,
	}

	errCh := make(chan error, 1)
	go func() {
		slog.Info("ride-atlas-api listening",
			"port", cfg.Port,
			"routes_indexed", snapshot.Matcher.RouteCount(),
			"rtree_segments", snapshot.Matcher.SegmentCount(),
			"places", snapshot.Counts.Places,
			"posts", snapshot.Counts.Posts,
			"engagement_backend", backend,
			"reports_enabled", reportSink != nil,
		)
		if err := srv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
			errCh <- err
		}
		close(errCh)
	}()

	select {
	case err := <-errCh:
		return err
	case <-ctx.Done():
		shutdownCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		return srv.Shutdown(shutdownCtx)
	}
}
