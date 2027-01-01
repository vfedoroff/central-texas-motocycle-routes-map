package httpapi

import (
	"compress/gzip"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"testing/synctest"
	"time"

	"github.com/andybalholm/brotli"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/auth"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/conditions"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/engagement"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/reports"
)

type mockFetcher struct {
	calls     atomic.Int32
	mu        sync.Mutex
	responses []mockResp
}

type mockResp struct {
	data json.RawMessage
	err  error
}

func newMockFetcher(resps ...mockResp) *mockFetcher {
	return &mockFetcher{responses: resps}
}

func (f *mockFetcher) FetchRawGeoJSON(_ context.Context) (json.RawMessage, error) {
	f.calls.Add(1)
	f.mu.Lock()
	defer f.mu.Unlock()
	if len(f.responses) == 0 {
		return nil, errors.New("no mock response queued")
	}
	r := f.responses[0]
	f.responses = f.responses[1:]
	return r.data, r.err
}

func sampleTxDOTGeoJSON() json.RawMessage {
	return json.RawMessage(`{
		"type": "FeatureCollection",
		"features": [
			{
				"type": "Feature",
				"geometry": {"type": "LineString", "coordinates": [[-99.7500, 29.7100], [-99.7500, 29.7400]]},
				"properties": {
					"CNSTRNT_TYPE_CD": "C",
					"RTE_NM": "RM0336",
					"COND_LMT_FROM_DSCR": "Leakey",
					"COND_LMT_TO_DSCR": "PR 41",
					"COND_DSCR": "<p>Chip seal &amp; loose gravel</p>",
					"CNSTRNT_DETOUR_FLAG": "N"
				}
			},
			{
				"type": "Feature",
				"geometry": {"type": "LineString", "coordinates": [[-98.2000, 30.3000], [-98.2000, 30.3200]]},
				"properties": {
					"CNSTRNT_TYPE_CD": "Z",
					"RTE_NM": "FM1431",
					"COND_LMT_FROM_DSCR": "Bridge",
					"COND_LMT_TO_DSCR": "Oak St",
					"COND_DSCR": "Road closed for bridge work",
					"CNSTRNT_DETOUR_FLAG": "Y"
				}
			}
		]
	}`)
}

func testRegistry() *catalog.StateRegistry {
	return catalog.NewStateRegistry([]catalog.StateConfig{
		{
			SchemaVersion: 1,
			Code:          "tx",
			Slug:          "texas",
			Name:          "Texas",
			Status:        catalog.StateStatusActive,
			Timezone:      "America/Chicago",
			DefaultBounds: catalog.StateBounds{{-100.2, 29.6}, {-96.6, 31.0}},
			ValidBounds:   catalog.StateBounds{{-107.0, 25.5}, {-93.0, 36.6}},
		},
	})
}

func newTestHandler(fetcher conditions.UpstreamFetcher, ttl, cooldown time.Duration, guardCfg AbuseGuardConfig, manual []catalog.ResolvedRoadAdvisory) (http.Handler, *reports.MemorySink) {
	m := matcher.New([]matcher.NamedRoute{
		{ID: "the-three-twisted-sisters-circuit", Coords: []catalog.Coordinate{{-99.7500, 29.7000}, {-99.7500, 29.8000}}},
		{ID: "cow-creek-road", Coords: []catalog.Coordinate{{-98.0500, 30.5000}, {-98.0500, 30.5500}}},
		{ID: "willow-city-loop-enchanted-rock-run", Coords: []catalog.Coordinate{{-98.85, 30.43}, {-98.84, 30.44}}},
	})
	reg := testRegistry()
	prov := conditions.NewTxDOTProvider(fetcher, ttl)
	agg := conditions.NewAggregator(m, reg, []conditions.Provider{prov}, manual, 150.0, cooldown)

	ids := matcher.NewCatalogIDs()
	ids.Routes["test-loop"] = "Test Loop"
	ids.Places["test-cafe"] = "Test Cafe"
	ids.Posts["test-post"] = "Test Post"

	boot := NewBootstrapData("https://ride.v79tx.com", "deadbeef12345678", matcher.BootstrapCounts{
		Routes: m.RouteCount(),
		Places: 12,
		Posts:  3,
	}).WithEngagement(true, true, nil)
	guard := NewAbuseGuard(guardCfg)
	eng := engagement.NewService(engagement.NewMemoryStore(), ids, 30*time.Second)
	sink := reports.NewMemorySink()
	st := NewState(agg, boot, m.RouteCount(), guard).
		WithRegistry(reg).
		WithCommunity(ids, auth.DevVerifier{}, eng, sink)
	return NewHandler(st, "*"), sink
}

func defaultTestGuard() AbuseGuardConfig {
	cfg := DefaultAbuseGuardConfig()
	cfg.PerIP = RateLimitConfig{PerMinute: 600, Burst: 100, MaxBuckets: 1000}
	cfg.Global = RateLimitConfig{PerMinute: 600, Burst: 100, MaxBuckets: 1}
	return cfg
}

func doReq(h http.Handler, method, target string, headers map[string]string, body string) *httptest.ResponseRecorder {
	var rd io.Reader
	if body != "" {
		rd = strings.NewReader(body)
	}
	req := httptest.NewRequest(method, target, rd)
	for k, v := range headers {
		req.Header.Set(k, v)
	}
	rec := httptest.NewRecorder()
	h.ServeHTTP(rec, req)
	return rec
}

func TestRateLimiterBurstEvictionAndDailyReset(t *testing.T) {
	lim := NewRateLimiter(RateLimitConfig{PerMinute: 6, Burst: 3, MaxBuckets: 100})
	for range 3 {
		if _, ok := lim.Check("203.0.113.10"); !ok {
			t.Fatalf("expected burst request to pass")
		}
	}
	if retry, ok := lim.Check("203.0.113.10"); ok || retry < 1 {
		t.Fatalf("expected 4th request to be limited, got retry=%d ok=%v", retry, ok)
	}
	if _, ok := lim.Check("203.0.113.11"); !ok {
		t.Fatalf("expected different IP to pass")
	}

	evict := NewRateLimiter(RateLimitConfig{PerMinute: 60, Burst: 5, MaxBuckets: 3})
	for i := 1; i <= 5; i++ {
		if _, ok := evict.Check("10.0.0." + string(rune('0'+i))); !ok {
			t.Fatalf("expected pass for IP %d", i)
		}
	}
	if evict.BucketCount() != 3 {
		t.Fatalf("expected 3 buckets, got %d", evict.BucketCount())
	}

	synctest.Test(t, func(t *testing.T) {
		g := NewDailyCounterGuard(1000)
		g.Record(1000)
		if !g.IsExceeded() {
			t.Fatalf("expected exceeded at limit")
		}
		time.Sleep(24*time.Hour + time.Second)
		if g.IsExceeded() || g.Used() != 0 {
			t.Fatalf("expected reset after 24h, exceeded=%v used=%d", g.IsExceeded(), g.Used())
		}
	})
}

func TestHealthAndBootstrapMetadataAndSecurityHeaders(t *testing.T) {
	h, _ := newTestHandler(newMockFetcher(), 600*time.Second, 0, defaultTestGuard(), nil)

	hr := doReq(h, http.MethodGet, "/api/v1/health", nil, "")
	if hr.Code != http.StatusOK {
		t.Fatalf("health status=%d", hr.Code)
	}
	if hr.Header().Get("X-Content-Type-Options") != "nosniff" || hr.Header().Get("X-Frame-Options") != "DENY" || hr.Header().Get("Strict-Transport-Security") == "" {
		t.Fatalf("missing security headers: %v", hr.Header())
	}
	var health HealthResponse
	if err := json.Unmarshal(hr.Body.Bytes(), &health); err != nil {
		t.Fatal(err)
	}
	if health.Status != "ok" || health.RoutesIndexed != 3 || health.CacheWarm {
		t.Fatalf("unexpected health: %+v", health)
	}

	br := doReq(h, http.MethodGet, "/api/v1/bootstrap", nil, "")
	if br.Code != http.StatusOK || !strings.Contains(br.Header().Get("Cache-Control"), "s-maxage=60") || br.Header().Get("ETag") == "" {
		t.Fatalf("unexpected bootstrap headers: code=%d cc=%q etag=%q", br.Code, br.Header().Get("Cache-Control"), br.Header().Get("ETag"))
	}
	var boot BootstrapData
	if err := json.Unmarshal(br.Body.Bytes(), &boot); err != nil {
		t.Fatal(err)
	}
	if boot.CatalogVersion != "deadbeef12345678" || !boot.Features.ConditionsAPI {
		t.Fatalf("unexpected bootstrap: %+v", boot)
	}
}

func TestConditionsCachesMatchesFiltersAndCompresses(t *testing.T) {
	fetcher := newMockFetcher(mockResp{data: sampleTxDOTGeoJSON()})
	h, _ := newTestHandler(fetcher, 600*time.Second, 0, defaultTestGuard(), nil)

	// Phase 0.2 regression test: Brotli compression + s-maxage=600.
	brResp := doReq(h, http.MethodGet, "/api/v1/conditions", map[string]string{"Accept-Encoding": "br, gzip"}, "")
	if brResp.Code != http.StatusOK {
		t.Fatalf("conditions br status=%d", brResp.Code)
	}
	if got := brResp.Header().Get("Content-Encoding"); got != "br" {
		t.Fatalf("expected Content-Encoding br, got %q", got)
	}
	if cc := brResp.Header().Get("Cache-Control"); !strings.Contains(cc, "s-maxage=600") {
		t.Fatalf("expected s-maxage=600 in Cache-Control, got %q", cc)
	}
	rawBr, err := io.ReadAll(brotli.NewReader(brResp.Body))
	if err != nil {
		t.Fatalf("brotli decode: %v", err)
	}
	var body1 conditions.Response
	if err := json.Unmarshal(rawBr, &body1); err != nil {
		t.Fatalf("decode br json: %v", err)
	}
	if fetcher.calls.Load() != 1 || body1.Total != 2 || body1.Stale || len(body1.Features) != 2 {
		t.Fatalf("unexpected body1: calls=%d total=%d stale=%v feats=%d", fetcher.calls.Load(), body1.Total, body1.Stale, len(body1.Features))
	}
	if body1.Alerts[0].Kind != "Z" || body1.Alerts[1].Road != "RM 336" {
		t.Fatalf("unexpected alert order/content: %+v", body1.Alerts)
	}

	// Gzip regression test.
	gzResp := doReq(h, http.MethodGet, "/api/v1/conditions?route_id=the-three-twisted-sisters-circuit&filter=chip_seal&include_geometry=false", map[string]string{"Accept-Encoding": "gzip"}, "")
	if gzResp.Code != http.StatusOK || gzResp.Header().Get("Content-Encoding") != "gzip" {
		t.Fatalf("expected gzip 200, got code=%d enc=%q", gzResp.Code, gzResp.Header().Get("Content-Encoding"))
	}
	gr, err := gzip.NewReader(gzResp.Body)
	if err != nil {
		t.Fatal(err)
	}
	rawGz, err := io.ReadAll(gr)
	_ = gr.Close()
	if err != nil {
		t.Fatal(err)
	}
	var body2 conditions.Response
	if err := json.Unmarshal(rawGz, &body2); err != nil {
		t.Fatal(err)
	}
	if fetcher.calls.Load() != 1 || body2.Total != 1 || len(body2.Features) != 0 {
		t.Fatalf("unexpected body2: %+v", body2)
	}

	// Invalid filter/state/scope.
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?filter=bogus", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 invalid_filter, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?state=zz", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 invalid_state, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?scope=invalid", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 invalid_scope, got %d", r.Code)
	}
}

func TestStaleOnErrorAndColdCacheCooldown(t *testing.T) {
	// Warm -> fail -> stale.
	f1 := newMockFetcher(mockResp{data: sampleTxDOTGeoJSON()}, mockResp{err: errors.New("upstream timeout")})
	h1, _ := newTestHandler(f1, 0, 0, defaultTestGuard(), nil)
	if r := doReq(h1, http.MethodGet, "/api/v1/conditions", nil, ""); r.Code != http.StatusOK {
		t.Fatalf("first fetch status=%d", r.Code)
	}
	r2 := doReq(h1, http.MethodGet, "/api/v1/conditions", nil, "")
	if r2.Code != http.StatusOK {
		t.Fatalf("stale fetch status=%d", r2.Code)
	}
	var staleResp conditions.Response
	if err := json.Unmarshal(r2.Body.Bytes(), &staleResp); err != nil {
		t.Fatal(err)
	}
	if !staleResp.Stale || staleResp.Total != 2 || r2.Header().Get("Cache-Control") != "no-store" {
		t.Fatalf("expected stale no-store response, got %+v cc=%q", staleResp, r2.Header().Get("Cache-Control"))
	}

	// Cold -> fail -> 503 with cooldown.
	f2 := newMockFetcher(mockResp{err: errors.New("connection refused")}, mockResp{data: sampleTxDOTGeoJSON()})
	h2, _ := newTestHandler(f2, 600*time.Second, 30*time.Second, defaultTestGuard(), nil)
	if r := doReq(h2, http.MethodGet, "/api/v1/conditions", nil, ""); r.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 cold fail, got %d", r.Code)
	}
	if r := doReq(h2, http.MethodGet, "/api/v1/conditions", nil, ""); r.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 cooldown, got %d", r.Code)
	}
	if f2.calls.Load() != 1 {
		t.Fatalf("expected cooldown to keep calls at 1, got %d", f2.calls.Load())
	}
}

func TestXFFSpoofingGlobalLimitEgressBudgetAndHealthExemption(t *testing.T) {
	cfg := DefaultAbuseGuardConfig()
	cfg.PerIP = RateLimitConfig{PerMinute: 6, Burst: 2, MaxBuckets: 100}
	cfg.TrustedProxyHops = 1
	h, _ := newTestHandler(newMockFetcher(), 600*time.Second, 0, cfg, nil)

	for _, fake := range []string{"1.1.1.1", "2.2.2.2"} {
		if r := doReq(h, http.MethodGet, "/api/v1/bootstrap", map[string]string{"X-Forwarded-For": fake + ", 203.0.113.50"}, ""); r.Code != http.StatusOK {
			t.Fatalf("expected 200 for %s, got %d", fake, r.Code)
		}
	}
	if r := doReq(h, http.MethodGet, "/api/v1/bootstrap", map[string]string{"X-Forwarded-For": "3.3.3.3, 203.0.113.50"}, ""); r.Code != http.StatusTooManyRequests {
		t.Fatalf("expected 429 rate_limited, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/bootstrap", map[string]string{"X-Forwarded-For": "3.3.3.3, 203.0.113.51"}, ""); r.Code != http.StatusOK {
		t.Fatalf("expected 200 for different right-hand IP, got %d", r.Code)
	}

	// Global limit.
	gcfg := DefaultAbuseGuardConfig()
	gcfg.Global = RateLimitConfig{PerMinute: 6, Burst: 2, MaxBuckets: 1}
	gh, _ := newTestHandler(newMockFetcher(), 600*time.Second, 0, gcfg, nil)
	for _, ip := range []string{"198.51.100.1", "198.51.100.2"} {
		if r := doReq(gh, http.MethodGet, "/api/v1/bootstrap", map[string]string{"X-Forwarded-For": ip}, ""); r.Code != http.StatusOK {
			t.Fatalf("global ip %s status=%d", ip, r.Code)
		}
	}
	if r := doReq(gh, http.MethodGet, "/api/v1/bootstrap", map[string]string{"X-Forwarded-For": "198.51.100.3"}, ""); r.Code != http.StatusTooManyRequests {
		t.Fatalf("expected 429 global_rate_limited, got %d", r.Code)
	}

	// Egress budget.
	ecfg := DefaultAbuseGuardConfig()
	ecfg.MaxDailyEgressBytes = 100
	eh, _ := newTestHandler(newMockFetcher(), 600*time.Second, 0, ecfg, nil)
	if r := doReq(eh, http.MethodGet, "/api/v1/bootstrap", nil, ""); r.Code != http.StatusOK {
		t.Fatalf("first egress status=%d", r.Code)
	}
	if r := doReq(eh, http.MethodGet, "/api/v1/bootstrap", nil, ""); r.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 budget_guard_active, got %d", r.Code)
	}

	// Health limiter & GoogleHC exemption.
	hcfg := DefaultAbuseGuardConfig()
	hcfg.Health = RateLimitConfig{PerMinute: 6, Burst: 1, MaxBuckets: 100}
	hh, _ := newTestHandler(newMockFetcher(), 600*time.Second, 0, hcfg, nil)
	if r := doReq(hh, http.MethodGet, "/api/v1/health", map[string]string{"X-Forwarded-For": "203.0.113.80"}, ""); r.Code != http.StatusOK {
		t.Fatalf("health 1 status=%d", r.Code)
	}
	if r := doReq(hh, http.MethodGet, "/api/v1/health", map[string]string{"X-Forwarded-For": "203.0.113.80"}, ""); r.Code != http.StatusTooManyRequests {
		t.Fatalf("health 2 expected 429, got %d", r.Code)
	}
	if r := doReq(hh, http.MethodGet, "/api/v1/health", map[string]string{"X-Forwarded-For": "203.0.113.80", "User-Agent": "GoogleHC/1.0"}, ""); r.Code != http.StatusOK {
		t.Fatalf("GoogleHC expected 200, got %d", r.Code)
	}
}

func TestMethodsURILengthAliasesETag304AndManualAdvisories(t *testing.T) {
	lat, lon := 30.4374, -98.8486
	srcURL := "https://www.gillespiecounty.org/"
	manual := []catalog.ResolvedRoadAdvisory{
		{
			ID:          "active-county-closure",
			Road:        "Willow City Loop",
			Kind:        "Z",
			Severity:    "critical",
			From:        "TX-16",
			To:          "FM 1323",
			Desc:        "Low-water crossing closed by county.",
			Detour:      true,
			Lat:         &lat,
			Lon:         &lon,
			RouteIDs:    []string{"willow-city-loop-enchanted-rock-run"},
			State:       "tx",
			Source:      "curated",
			SourceLabel: "Gillespie County Road Dept",
			SourceURL:   &srcURL,
			VerifiedOn:  "2026-12-16",
			ValidUntil:  "2099-12-31",
		},
		{
			ID:          "expired-county-work",
			Road:        "CR 308",
			Kind:        "C",
			Severity:    "info",
			Desc:        "Old patching.",
			State:       "tx",
			Source:      "curated",
			SourceLabel: "County Dept",
			VerifiedOn:  "2020-01-01",
			ValidUntil:  "2020-01-10",
		},
	}

	h, _ := newTestHandler(newMockFetcher(mockResp{data: sampleTxDOTGeoJSON()}), 600*time.Second, 0, defaultTestGuard(), manual)

	for _, p := range []string{"/api/v1/health/", "/api/v1/bootstrap/", "/api/v1/conditions/", "/api/v1/engagement/"} {
		if r := doReq(h, http.MethodGet, p, nil, ""); r.Code != http.StatusOK {
			t.Fatalf("expected 200 for alias %s, got %d", p, r.Code)
		}
	}
	if r := doReq(h, http.MethodPost, "/api/v1/conditions", nil, ""); r.Code != http.StatusMethodNotAllowed || r.Header().Get("Allow") != "GET, HEAD, OPTIONS" {
		t.Fatalf("expected 405, got %d allow=%q", r.Code, r.Header().Get("Allow"))
	}
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?route_id="+strings.Repeat("a", 520), nil, ""); r.Code != http.StatusRequestURITooLong {
		t.Fatalf("expected 414, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/wp-admin", nil, ""); r.Code != http.StatusNotFound {
		t.Fatalf("expected 404, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?cb=999", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 unknown_query_param, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/conditions?route_id=../etc/passwd", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 invalid_route_id, got %d", r.Code)
	}
	if r := doReq(h, http.MethodGet, "/api/v1/bootstrap?foo=bar", nil, ""); r.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 bootstrap query, got %d", r.Code)
	}

	// ETag 304 for bootstrap.
	b1 := doReq(h, http.MethodGet, "/api/v1/bootstrap", nil, "")
	b304 := doReq(h, http.MethodGet, "/api/v1/bootstrap", map[string]string{"If-None-Match": b1.Header().Get("ETag")}, "")
	if b304.Code != http.StatusNotModified || b304.Body.Len() != 0 {
		t.Fatalf("expected bootstrap 304, got %d len=%d", b304.Code, b304.Body.Len())
	}

	// Curated scope + state filtering + expired exclusion.
	cr := doReq(h, http.MethodGet, "/api/v1/conditions?state=tx&scope=curated&filter=closures", nil, "")
	if cr.Code != http.StatusOK {
		t.Fatalf("curated status=%d", cr.Code)
	}
	var cbody conditions.Response
	if err := json.Unmarshal(cr.Body.Bytes(), &cbody); err != nil {
		t.Fatal(err)
	}
	if cbody.Total != 1 || cbody.Alerts[0].ID != "active-county-closure" || len(cbody.Features) != 1 {
		t.Fatalf("unexpected curated response: %+v", cbody)
	}

	c304 := doReq(h, http.MethodGet, "/api/v1/conditions?state=tx&scope=curated&filter=closures", map[string]string{"If-None-Match": cr.Header().Get("ETag")}, "")
	if c304.Code != http.StatusNotModified {
		t.Fatalf("expected conditions 304, got %d", c304.Code)
	}
}

func TestAuthenticatedEngagementAndReportLifecycle(t *testing.T) {
	h, sink := newTestHandler(newMockFetcher(), 60*time.Second, 0, defaultTestGuard(), nil)
	authHdr := map[string]string{"Authorization": "Bearer dev:u1:Alex", "Content-Type": "application/json"}

	if r := doReq(h, http.MethodPut, "/api/v1/engagement/route/test-loop", map[string]string{"Content-Type": "application/json"}, `{"liked":true}`); r.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 unauth vote, got %d", r.Code)
	}
	if r := doReq(h, http.MethodPost, "/api/v1/reports", map[string]string{"Content-Type": "application/json"}, `{"kind":"general","category":"site_bug","message":"Button does not respond on mobile."}`); r.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 unauth report, got %d", r.Code)
	}
	if r := doReq(h, http.MethodPut, "/api/v1/engagement/route/nope", authHdr, `{"liked":true}`); r.Code != http.StatusNotFound {
		t.Fatalf("expected 404 unknown route, got %d", r.Code)
	}

	vr := doReq(h, http.MethodPut, "/api/v1/engagement/route/test-loop", authHdr, `{"liked":true,"rode":true}`)
	if vr.Code != http.StatusOK || !strings.Contains(vr.Body.String(), `"likes":1`) || !strings.Contains(vr.Body.String(), `"rode_count":1`) {
		t.Fatalf("unexpected vote resp: %d %s", vr.Code, vr.Body.String())
	}

	pr := doReq(h, http.MethodPut, "/api/v1/me/profile", authHdr, `{"display_name":"TX Alex","bike":"BMW R1250GS"}`)
	if pr.Code != http.StatusOK {
		t.Fatalf("profile update failed: %d %s", pr.Code, pr.Body.String())
	}

	rr := doReq(h, http.MethodPost, "/api/v1/reports", authHdr, `{"kind":"route","id":"test-loop","category":"road_closure","message":"Bridge closed due to flooding near mile 5.","page_path":"/routes/test-loop/"}`)
	if rr.Code != http.StatusCreated {
		t.Fatalf("report failed: %d %s", rr.Code, rr.Body.String())
	}
	if issues := sink.Submitted(); len(issues) != 1 || !strings.Contains(issues[0].Body, "TX Alex (BMW R1250GS)") {
		t.Fatalf("unexpected submitted issues: %+v", issues)
	}

	dr := doReq(h, http.MethodDelete, "/api/v1/me", authHdr, "")
	if dr.Code != http.StatusNoContent {
		t.Fatalf("delete failed: %d", dr.Code)
	}
	sr := doReq(h, http.MethodGet, "/api/v1/engagement", nil, "")
	if !strings.Contains(sr.Body.String(), `"routes":{}`) {
		t.Fatalf("expected empty routes summary after delete: %s", sr.Body.String())
	}

	// Budget guards block writes/reports with 503.
	bcfg := defaultTestGuard()
	bcfg.MaxDailyFirestoreWrites = 0
	bcfg.MaxDailyReports = 0
	bh, _ := newTestHandler(newMockFetcher(), 60*time.Second, 0, bcfg, nil)
	if r := doReq(bh, http.MethodPut, "/api/v1/engagement/route/test-loop", authHdr, `{"liked":true}`); r.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 write budget, got %d", r.Code)
	}
	if r := doReq(bh, http.MethodPost, "/api/v1/reports", authHdr, `{"kind":"general","category":"site_bug","message":"Report budget should block this request."}`); r.Code != http.StatusServiceUnavailable {
		t.Fatalf("expected 503 report budget, got %d", r.Code)
	}
}

func TestBootstrapETagChangesWhenFeaturesChange(t *testing.T) {
	agg := conditions.NewAggregator(matcher.New(nil), testRegistry(), nil, nil, 150.0, 0)
	guard := NewAbuseGuard(defaultTestGuard())
	counts := matcher.BootstrapCounts{Routes: 1, Places: 1, Posts: 1}
	b1 := NewBootstrapData("https://example.com", "same-ver", counts)
	b2 := NewBootstrapData("https://example.com", "same-ver", counts).WithEngagement(true, true, &BootstrapAuthConfig{
		Enabled:    true,
		ProjectID:  "proj",
		APIKey:     "key",
		AuthDomain: "auth.example.com",
		Providers:  []string{"apple", "google"},
	})
	if NewState(agg, b1, 1, guard).BootstrapETag == NewState(agg, b2, 1, guard).BootstrapETag {
		t.Fatalf("expected bootstrap ETags to differ when features/auth change")
	}
}
