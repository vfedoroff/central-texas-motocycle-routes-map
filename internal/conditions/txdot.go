package conditions

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
)

const (
	TxDOTConditionsURL   = "https://services.arcgis.com/KTcxiTD9dsQw4r7Z/arcgis/rest/services/HCRS_CC/FeatureServer/1/query"
	MaxUpstreamBodyBytes = 8 * 1024 * 1024
)

type UpstreamFetcher interface {
	FetchRawGeoJSON(ctx context.Context) (json.RawMessage, error)
}

type TxDOTFetcher struct {
	client *http.Client
	url    string
}

func NewTxDOTFetcher() *TxDOTFetcher {
	transport := &http.Transport{
		DialContext: (&net.Dialer{Timeout: 5 * time.Second}).DialContext,
	}
	client := &http.Client{
		Transport: transport,
		Timeout:   10 * time.Second,
		CheckRedirect: func(_ *http.Request, _ []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}
	return &TxDOTFetcher{
		client: client,
		url:    TxDOTConditionsURL,
	}
}

func (f *TxDOTFetcher) FetchRawGeoJSON(ctx context.Context) (json.RawMessage, error) {
	u, err := url.Parse(f.url)
	if err != nil {
		return nil, err
	}
	q := u.Query()
	q.Set("where", "CNSTRNT_TYPE_CD IN ('C','Z','F','D')")
	q.Set("geometry", "-100.3,29.2,-96.4,31.7")
	q.Set("geometryType", "esriGeometryEnvelope")
	q.Set("inSR", "4326")
	q.Set("spatialRel", "esriSpatialRelIntersects")
	q.Set("outFields", "CNSTRNT_TYPE_CD,RTE_NM,COND_LMT_FROM_DSCR,COND_LMT_TO_DSCR,COND_DSCR,CNSTRNT_DETOUR_FLAG")
	q.Set("outSR", "4326")
	q.Set("f", "geojson")
	q.Set("resultRecordCount", "2000")
	u.RawQuery = q.Encode()

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "ride-atlas-api/0.1 (+https://ride.v79tx.com)")

	resp, err := f.client.Do(req)
	if err != nil {
		return nil, fmt.Errorf("TxDOT HTTP request failed: %w", err)
	}
	defer func() { _ = resp.Body.Close() }()

	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("TxDOT returned HTTP %d", resp.StatusCode)
	}
	if resp.ContentLength > MaxUpstreamBodyBytes {
		return nil, fmt.Errorf("TxDOT response exceeds %d byte limit", MaxUpstreamBodyBytes)
	}

	buf, err := io.ReadAll(io.LimitReader(resp.Body, MaxUpstreamBodyBytes+1))
	if err != nil {
		return nil, fmt.Errorf("failed to read TxDOT body: %w", err)
	}
	if len(buf) > MaxUpstreamBodyBytes {
		return nil, fmt.Errorf("TxDOT response exceeded %d byte limit", MaxUpstreamBodyBytes)
	}

	var probe struct {
		Error *struct {
			Message string `json:"message"`
		} `json:"error"`
		Features json.RawMessage `json:"features"`
	}
	if err := json.Unmarshal(buf, &probe); err != nil {
		return nil, fmt.Errorf("failed to decode TxDOT JSON response: %w", err)
	}
	if probe.Error != nil {
		msg := probe.Error.Message
		if msg == "" {
			msg = "TxDOT ArcGIS error"
		}
		return nil, fmt.Errorf("%s", msg)
	}
	if len(probe.Features) == 0 || probe.Features[0] != '[' {
		return nil, fmt.Errorf("invalid TxDOT GeoJSON: missing features array")
	}
	return json.RawMessage(buf), nil
}

type TxDOTProvider struct {
	fetcher UpstreamFetcher
	ttl     time.Duration
	timeout time.Duration
}

func NewTxDOTProvider(fetcher UpstreamFetcher, ttl time.Duration) *TxDOTProvider {
	return &TxDOTProvider{
		fetcher: fetcher,
		ttl:     ttl,
		timeout: 10 * time.Second,
	}
}

func (p *TxDOTProvider) ID() string             { return "txdot-drivetexas" }
func (p *TxDOTProvider) Scope() Scope           { return ScopeState }
func (p *TxDOTProvider) States() []string       { return []string{"tx"} }
func (p *TxDOTProvider) Label() string          { return "TxDOT DriveTexas" }
func (p *TxDOTProvider) TTL() time.Duration     { return p.ttl }
func (p *TxDOTProvider) Timeout() time.Duration { return p.timeout }

func (p *TxDOTProvider) Fetch(ctx context.Context, m *matcher.Matcher, thresholdM float64) ([]Event, error) {
	raw, err := p.fetcher.FetchRawGeoJSON(ctx)
	if err != nil {
		return nil, err
	}
	return NormalizeTxDOTFeatures(raw, m, thresholdM), nil
}

func NormalizeTxDOTFeatures(raw json.RawMessage, m *matcher.Matcher, thresholdM float64) []Event {
	var fc struct {
		Features []struct {
			Geometry   json.RawMessage `json:"geometry"`
			Properties struct {
				TypeCD     string `json:"CNSTRNT_TYPE_CD"`
				RouteName  string `json:"RTE_NM"`
				FromDscr   string `json:"COND_LMT_FROM_DSCR"`
				ToDscr     string `json:"COND_LMT_TO_DSCR"`
				CondDscr   string `json:"COND_DSCR"`
				DetourFlag string `json:"CNSTRNT_DETOUR_FLAG"`
			} `json:"properties"`
		} `json:"features"`
	}
	if err := json.Unmarshal(raw, &fc); err != nil {
		return nil
	}

	out := make([]Event, 0, len(fc.Features))
	src := "txdot"
	srcLabel := "TxDOT DriveTexas"
	srcURL := "https://drivetexas.org"

	for _, f := range fc.Features {
		if len(f.Geometry) == 0 || string(f.Geometry) == "null" {
			continue
		}
		kind := strings.TrimSpace(f.Properties.TypeCD)
		if kind == "" {
			kind = "C"
		}
		road := PrettifyRoute(f.Properties.RouteName)
		from := StripHTML(f.Properties.FromDscr)
		to := StripHTML(f.Properties.ToDscr)
		desc := StripHTML(f.Properties.CondDscr)
		detour := strings.EqualFold(strings.TrimSpace(f.Properties.DetourFlag), "Y")
		seal := IsSealCoat(desc)

		severity := "info"
		if kind == "Z" {
			severity = "critical"
		} else if seal || kind == "D" || kind == "F" {
			severity = "warning"
		}

		var latPtr, lonPtr *float64
		if mid, ok := conditionMidpoint(f.Geometry); ok {
			lon, lat := mid[0], mid[1]
			lonPtr = &lon
			latPtr = &lat
		}
		routeIDs := m.MatchGeometry(f.Geometry, thresholdM)
		id := alertID(road, kind, from, to, desc)

		out = append(out, Event{
			Alert: Alert{
				ID:          id,
				Road:        road,
				Kind:        kind,
				Severity:    severity,
				Seal:        seal,
				From:        from,
				To:          to,
				Desc:        desc,
				Detour:      detour,
				Lat:         latPtr,
				Lon:         lonPtr,
				RouteIDs:    routeIDs,
				Source:      &src,
				SourceID:    "txdot-drivetexas",
				SourceScope: ScopeState,
				States:      []string{"tx"},
				SourceLabel: &srcLabel,
				SourceURL:   &srcURL,
			},
			Geometry: f.Geometry,
		})
	}

	sortEvents(out)
	return out
}

func alertID(road, kind, from, to, desc string) string {
	h := sha256.New()
	for _, field := range []string{road, kind, from, to, desc} {
		h.Write([]byte(field))
		h.Write([]byte{0x1f})
	}
	return matcher.EncodeHexPrefix(h.Sum(nil), 8)
}

func IsSealCoat(desc string) bool {
	lower := strings.ToLower(desc)
	return strings.Contains(lower, "seal") || strings.Contains(lower, "chip") || strings.Contains(lower, "loose aggregate")
}

func StripHTML(raw string) string {
	var b strings.Builder
	b.Grow(len(raw))
	inTag := false
	for _, r := range raw {
		switch r {
		case '<':
			inTag = true
			b.WriteByte(' ')
		case '>':
			inTag = false
			b.WriteByte(' ')
		default:
			if !inTag {
				b.WriteRune(r)
			}
		}
	}
	replacer := strings.NewReplacer(
		"&nbsp;", " ",
		"&amp;", "&",
		"&lt;", "<",
		"&gt;", ">",
		"&quot;", `"`,
		"&#39;", "'",
		"&apos;", "'",
	)
	return strings.Join(strings.Fields(replacer.Replace(b.String())), " ")
}

func PrettifyRoute(raw string) string {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return "Texas highway"
	}
	prefixLen := 0
	for prefixLen < len(trimmed) && prefixLen < 4 {
		c := trimmed[prefixLen]
		if c >= 'A' && c <= 'Z' {
			prefixLen++
		} else {
			break
		}
	}
	if prefixLen >= 1 && prefixLen <= 4 {
		rest := trimmed[prefixLen:]
		zeroCount := 0
		for zeroCount < len(rest) && rest[zeroCount] == '0' {
			zeroCount++
		}
		afterZeros := rest[zeroCount:]
		if zeroCount > 0 && len(afterZeros) > 0 && afterZeros[0] >= '0' && afterZeros[0] <= '9' {
			return trimmed[:prefixLen] + " " + afterZeros
		}
	}
	return trimmed
}

func conditionMidpoint(raw json.RawMessage) ([2]float64, bool) {
	var g struct {
		Type        string          `json:"type"`
		Coordinates json.RawMessage `json:"coordinates"`
	}
	if err := json.Unmarshal(raw, &g); err != nil {
		return [2]float64{}, false
	}

	var line [][]float64
	switch g.Type {
	case "Point":
		var pt []float64
		if err := json.Unmarshal(g.Coordinates, &pt); err != nil || len(pt) < 2 {
			return [2]float64{}, false
		}
		if math.IsNaN(pt[0]) || math.IsNaN(pt[1]) || math.IsInf(pt[0], 0) || math.IsInf(pt[1], 0) {
			return [2]float64{}, false
		}
		return [2]float64{pt[0], pt[1]}, true
	case "LineString":
		if err := json.Unmarshal(g.Coordinates, &line); err != nil || len(line) == 0 {
			return [2]float64{}, false
		}
	case "MultiLineString":
		var multi [][][]float64
		if err := json.Unmarshal(g.Coordinates, &multi); err != nil || len(multi) == 0 || len(multi[0]) == 0 {
			return [2]float64{}, false
		}
		line = multi[0]
	default:
		return [2]float64{}, false
	}

	pt := line[len(line)/2]
	if len(pt) < 2 || math.IsNaN(pt[0]) || math.IsNaN(pt[1]) || math.IsInf(pt[0], 0) || math.IsInf(pt[1], 0) {
		return [2]float64{}, false
	}
	return [2]float64{pt[0], pt[1]}, true
}
