// Package reports validates, sanitizes, and submits rider issue reports.
package reports

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unicode"
	"unicode/utf8"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
)

const (
	MinMessageLen  = 10
	MaxMessageLen  = 1500
	maxTitleLen    = 120
	maxPagePathLen = 200
)

type TargetKind string

const (
	TargetRoute   TargetKind = "route"
	TargetPlace   TargetKind = "place"
	TargetPost    TargetKind = "post"
	TargetGeneral TargetKind = "general"
)

func (k TargetKind) Label() string {
	switch k {
	case TargetRoute:
		return "Route"
	case TargetPlace:
		return "Stop / Place"
	case TargetPost:
		return "Blog Post"
	case TargetGeneral:
		return "Site / General"
	default:
		return ""
	}
}

func (k TargetKind) IsValid() bool {
	return k.Label() != ""
}

type Category string

const (
	CategoryRoadClosure   Category = "road_closure"
	CategoryMapGPX        Category = "map_gpx"
	CategoryOutdatedInfo  Category = "outdated_info"
	CategoryPlaceClosed   Category = "place_closed"
	CategoryWrongLocation Category = "wrong_location"
	CategorySiteBug       Category = "site_bug"
	CategorySuggestion    Category = "suggestion"
	CategoryOther         Category = "other"
)

func (c Category) Label() string {
	switch c {
	case CategoryRoadClosure:
		return "Road closed / construction"
	case CategoryMapGPX:
		return "Map line or GPX issue"
	case CategoryOutdatedInfo:
		return "Outdated info / surface"
	case CategoryPlaceClosed:
		return "Closed or wrong hours"
	case CategoryWrongLocation:
		return "Wrong pin or address"
	case CategorySiteBug:
		return "Bug on site or map"
	case CategorySuggestion:
		return "Suggestion"
	case CategoryOther:
		return "Other"
	default:
		return ""
	}
}

func (c Category) IsValid() bool {
	return c.Label() != ""
}

type CreateRequest struct {
	Kind     TargetKind `json:"kind"`
	ID       *string    `json:"id,omitempty"`
	Category Category   `json:"category"`
	Message  string     `json:"message"`
	PagePath *string    `json:"page_path,omitempty"`
}

type CreateResponse struct {
	Status      string  `json:"status"`
	IssueNumber uint64  `json:"issue_number"`
	IssueURL    *string `json:"issue_url,omitempty"`
}

type PreparedIssue struct {
	Title  string
	Body   string
	Labels []string
}

type Submitted struct {
	IssueNumber uint64
	IssueURL    *string
}

type ValidationErrorKind int

const (
	ErrBadRequest ValidationErrorKind = iota
	ErrNotFound
)

type ValidationError struct {
	Kind    ValidationErrorKind
	Message string
}

func (e *ValidationError) Error() string { return e.Message }

type Sink interface {
	Submit(ctx context.Context, issue PreparedIssue) (Submitted, error)
}

func PrepareIssue(req CreateRequest, catalogIDs *matcher.CatalogIDs, siteURL, reporterUID, reporterName string, reporterBike *string) (PreparedIssue, *ValidationError) {
	if !req.Kind.IsValid() {
		return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: "invalid report target kind"}
	}
	if !req.Category.IsValid() {
		return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: "invalid report category"}
	}

	cleanedMsg := SanitizeMessage(req.Message)
	msgLen := utf8.RuneCountInString(cleanedMsg)
	if msgLen < MinMessageLen {
		return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: fmt.Sprintf("message must be at least %d characters", MinMessageLen)}
	}
	if msgLen > MaxMessageLen {
		return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: fmt.Sprintf("message must be at most %d characters", MaxMessageLen)}
	}

	var targetLabel, defaultPath, targetIDLine string
	if req.Kind == TargetGeneral {
		targetLabel = "General"
		defaultPath = "/"
	} else {
		id := ""
		if req.ID != nil {
			id = strings.TrimSpace(*req.ID)
		}
		if id == "" {
			return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: "id is required for route, place, or post reports"}
		}
		title, ok := catalogIDs.TitleFor(string(req.Kind), id)
		if !ok {
			return PreparedIssue{}, &ValidationError{Kind: ErrNotFound, Message: fmt.Sprintf("%s '%s' not found", req.Kind, id)}
		}
		targetLabel = SanitizeSingleLine(title)
		switch req.Kind {
		case TargetRoute:
			defaultPath = fmt.Sprintf("/routes/%s/", id)
		case TargetPlace:
			defaultPath = fmt.Sprintf("/places/%s/", id)
		case TargetPost:
			defaultPath = fmt.Sprintf("/blog/%s/", id)
		}
		targetIDLine = fmt.Sprintf("- **ID:** `%s`\n", id)
	}

	pagePath := defaultPath
	if req.PagePath != nil {
		if raw := strings.TrimSpace(*req.PagePath); raw != "" {
			if !isSafePagePath(raw) {
				return PreparedIssue{}, &ValidationError{Kind: ErrBadRequest, Message: "page_path must start with '/' and contain only safe URL characters"}
			}
			pagePath = raw
		}
	}

	title := truncateRunes(fmt.Sprintf("[Rider Report] %s: %s", req.Category.Label(), targetLabel), maxTitleLen)

	safeName := SanitizeSingleLine(reporterName)
	reporterDisplay := safeName
	if reporterBike != nil {
		if bike := SanitizeSingleLine(*reporterBike); bike != "" {
			reporterDisplay = fmt.Sprintf("%s (%s)", safeName, bike)
		}
	}
	reporterRef := anonymizedRef(reporterUID)
	fullURL := strings.TrimRight(siteURL, "/") + pagePath

	neutralized := NeutralizeGitHubMentions(cleanedMsg)
	lines := strings.Split(neutralized, "\n")
	for i, line := range lines {
		if line == "" {
			lines[i] = ">"
		} else {
			lines[i] = "> " + line
		}
	}
	quotedMsg := strings.Join(lines, "\n")

	body := fmt.Sprintf(
		"Submitted through the Ride Atlas in-app report form.\n\n"+
			"- **Category:** %s\n"+
			"- **Target:** %s (%s)\n"+
			"%s- **Page:** %s\n"+
			"- **Reporter:** %s (ref `%s`)\n\n"+
			"### Message\n\n%s\n",
		req.Category.Label(),
		req.Kind.Label(),
		targetLabel,
		targetIDLine,
		fullURL,
		reporterDisplay,
		reporterRef,
		quotedMsg,
	)

	return PreparedIssue{
		Title:  title,
		Body:   body,
		Labels: []string{"rider-report"},
	}, nil
}

func SanitizeMessage(raw string) string {
	var b strings.Builder
	b.Grow(len(raw))
	for _, r := range raw {
		switch {
		case r == '\n':
			b.WriteRune('\n')
		case r == '\r':
		case r == '\t':
			b.WriteByte(' ')
		case !unicode.IsControl(r):
			b.WriteRune(r)
		}
	}
	return strings.TrimSpace(b.String())
}

func SanitizeSingleLine(raw string) string {
	var b strings.Builder
	b.Grow(len(raw))
	for _, r := range raw {
		if unicode.IsControl(r) {
			b.WriteByte(' ')
		} else {
			b.WriteRune(r)
		}
	}
	return strings.Join(strings.Fields(b.String()), " ")
}

func truncateRunes(s string, maxRunes int) string {
	runes := []rune(s)
	if len(runes) <= maxRunes {
		return s
	}
	if maxRunes <= 1 {
		return "…"
	}
	return string(runes[:maxRunes-1]) + "…"
}

func isSafePagePath(p string) bool {
	if !strings.HasPrefix(p, "/") || strings.HasPrefix(p, "//") || len(p) > maxPagePathLen {
		return false
	}
	for i := range len(p) {
		b := p[i]
		isAlpha := (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z')
		isDigit := b >= '0' && b <= '9'
		if !isAlpha && !isDigit && !strings.ContainsRune("/-_.?&=%#", rune(b)) {
			return false
		}
	}
	return true
}

func anonymizedRef(uid string) string {
	h := sha256.New()
	h.Write([]byte("ride-atlas-report-ref-v1:"))
	h.Write([]byte(uid))
	return matcher.EncodeHexPrefix(h.Sum(nil), 4)
}

// NeutralizeGitHubMentions wraps @handle tokens in inline code so reports cannot ping arbitrary users.
func NeutralizeGitHubMentions(input string) string {
	var b strings.Builder
	b.Grow(len(input) + 8)
	i := 0
	for i < len(input) {
		r, size := utf8.DecodeRuneInString(input[i:])
		if r == '@' {
			prevIsIdent := false
			if i > 0 {
				prev, _ := utf8.DecodeLastRuneInString(input[:i])
				prevIsIdent = (prev >= 'a' && prev <= 'z') || (prev >= 'A' && prev <= 'Z') || (prev >= '0' && prev <= '9') || prev == '_' || prev == '`'
			}
			after := input[i+1:]
			handleLen := 0
			for handleLen < len(after) {
				c := after[handleLen]
				isValid := (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '-' || c == '/'
				if !isValid {
					break
				}
				handleLen++
			}
			if !prevIsIdent && handleLen > 0 {
				b.WriteString("`@")
				b.WriteString(after[:handleLen])
				b.WriteByte('`')
				i += 1 + handleLen
				continue
			}
		}
		b.WriteRune(r)
		i += size
	}
	return b.String()
}

type GitHubSink struct {
	token      string
	repository string
	endpoint   string
	client     *http.Client
}

func NewGitHubSink(token, repository string) (*GitHubSink, error) {
	repo := strings.Trim(strings.TrimSpace(repository), "/")
	parts := strings.Split(repo, "/")
	if len(parts) != 2 || parts[0] == "" || parts[1] == "" {
		return nil, fmt.Errorf("GITHUB_REPOSITORY must be formatted as owner/repo")
	}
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
	return &GitHubSink{
		token:      token,
		repository: repo,
		endpoint:   fmt.Sprintf("https://api.github.com/repos/%s/issues", repo),
		client:     client,
	}, nil
}

func (s *GitHubSink) postIssue(ctx context.Context, title, body string, labels []string) (*http.Response, error) {
	payload := map[string]any{
		"title": title,
		"body":  body,
	}
	if len(labels) > 0 {
		payload["labels"] = labels
	}
	raw, err := json.Marshal(payload)
	if err != nil {
		return nil, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, s.endpoint, bytes.NewReader(raw))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+s.token)
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
	req.Header.Set("User-Agent", "ride-atlas-api")
	req.Header.Set("Content-Type", "application/json")
	return s.client.Do(req)
}

func (s *GitHubSink) Submit(ctx context.Context, issue PreparedIssue) (Submitted, error) {
	resp, err := s.postIssue(ctx, issue.Title, issue.Body, issue.Labels)
	if err != nil {
		return Submitted{}, err
	}
	if resp.StatusCode == http.StatusUnprocessableEntity && len(issue.Labels) > 0 {
		_ = resp.Body.Close()
		resp, err = s.postIssue(ctx, issue.Title, issue.Body, nil)
		if err != nil {
			return Submitted{}, err
		}
	}
	defer func() { _ = resp.Body.Close() }()

	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		errBody, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		return Submitted{}, fmt.Errorf("GitHub Issues API returned HTTP %d: %s", resp.StatusCode, truncateRunes(string(errBody), 240))
	}

	var created struct {
		Number  uint64  `json:"number"`
		HTMLURL *string `json:"html_url"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&created); err != nil {
		return Submitted{}, err
	}
	return Submitted{IssueNumber: created.Number, IssueURL: created.HTMLURL}, nil
}

type MemorySink struct {
	nextNumber atomic.Uint64
	mu         sync.Mutex
	issues     []PreparedIssue
}

func NewMemorySink() *MemorySink {
	return &MemorySink{}
}

func (s *MemorySink) Submitted() []PreparedIssue {
	s.mu.Lock()
	defer s.mu.Unlock()
	out := make([]PreparedIssue, len(s.issues))
	copy(out, s.issues)
	return out
}

func (s *MemorySink) Submit(_ context.Context, issue PreparedIssue) (Submitted, error) {
	num := s.nextNumber.Add(1)
	s.mu.Lock()
	s.issues = append(s.issues, issue)
	s.mu.Unlock()
	return Submitted{IssueNumber: num}, nil
}
