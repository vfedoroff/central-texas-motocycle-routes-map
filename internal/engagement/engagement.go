// Package engagement manages rider likes, check-ins, bookmarks, and profiles.
package engagement

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"strings"
	"sync"
	"time"
	"unicode"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
	"golang.org/x/sync/singleflight"
)

const (
	MaxSyncItems       = 200
	maxDisplayNameRune = 40
	maxBikeRune        = 60
	defaultDisplayName = "Rider"
)

type EntityKind string

const (
	KindRoute EntityKind = "route"
	KindPlace EntityKind = "place"
	KindPost  EntityKind = "post"
)

func ParseEntityKind(raw string) (EntityKind, bool) {
	switch EntityKind(raw) {
	case KindRoute, KindPlace, KindPost:
		return EntityKind(raw), true
	default:
		return "", false
	}
}

type RouteCounts struct {
	Likes uint64 `json:"likes"`
	Rode  uint64 `json:"rode"`
}

type PlaceCounts struct {
	Likes    uint64 `json:"likes"`
	BeenHere uint64 `json:"been_here"`
}

type PostCounts struct {
	Likes uint64 `json:"likes"`
}

type Summary struct {
	SchemaVersion uint32                 `json:"schema_version"`
	UpdatedAt     string                 `json:"updated_at"`
	Routes        map[string]RouteCounts `json:"routes"`
	Places        map[string]PlaceCounts `json:"places"`
	Posts         map[string]PostCounts  `json:"posts"`
}

func NewEmptySummary() Summary {
	return Summary{
		SchemaVersion: 1,
		UpdatedAt:     time.Now().UTC().Format(time.RFC3339),
		Routes:        make(map[string]RouteCounts),
		Places:        make(map[string]PlaceCounts),
		Posts:         make(map[string]PostCounts),
	}
}

type UserProfile struct {
	DisplayName string  `json:"display_name"`
	Bike        *string `json:"bike,omitempty"`
}

func sanitizeSingleLine(raw string, maxRunes int) string {
	var b strings.Builder
	for _, r := range raw {
		if !unicode.IsControl(r) {
			b.WriteRune(r)
		}
	}
	cleaned := strings.Join(strings.Fields(b.String()), " ")
	runes := []rune(cleaned)
	if len(runes) > maxRunes {
		return string(runes[:maxRunes])
	}
	return cleaned
}

func SanitizeDisplayName(raw *string) string {
	if raw == nil {
		return defaultDisplayName
	}
	cleaned := sanitizeSingleLine(*raw, maxDisplayNameRune)
	if cleaned == "" {
		return defaultDisplayName
	}
	return cleaned
}

func SanitizeBike(raw *string) *string {
	if raw == nil {
		return nil
	}
	cleaned := sanitizeSingleLine(*raw, maxBikeRune)
	if cleaned == "" {
		return nil
	}
	return &cleaned
}

type RouteUserState struct {
	Liked      bool `json:"liked"`
	Rode       bool `json:"rode"`
	Bookmarked bool `json:"bookmarked"`
}

type PlaceUserState struct {
	Liked      bool `json:"liked"`
	BeenHere   bool `json:"been_here"`
	Bookmarked bool `json:"bookmarked"`
}

type PostUserState struct {
	Liked      bool `json:"liked"`
	Bookmarked bool `json:"bookmarked"`
}

type MeResponse struct {
	UID     string                    `json:"uid"`
	Profile UserProfile               `json:"profile"`
	Routes  map[string]RouteUserState `json:"routes"`
	Places  map[string]PlaceUserState `json:"places"`
	Posts   map[string]PostUserState  `json:"posts"`
}

type UpdateRequest struct {
	Liked      *bool `json:"liked,omitempty"`
	Rode       *bool `json:"rode,omitempty"`
	BeenHere   *bool `json:"been_here,omitempty"`
	Bookmarked *bool `json:"bookmarked,omitempty"`
}

func (r UpdateRequest) ValidateFor(kind EntityKind) error {
	if r.Liked == nil && r.Rode == nil && r.BeenHere == nil && r.Bookmarked == nil {
		return fmt.Errorf("at least one of liked, rode, been_here, or bookmarked must be provided")
	}
	switch kind {
	case KindRoute:
		if r.BeenHere != nil {
			return fmt.Errorf("been_here is only valid for places")
		}
	case KindPlace:
		if r.Rode != nil {
			return fmt.Errorf("rode is only valid for routes")
		}
	case KindPost:
		if r.Rode != nil || r.BeenHere != nil {
			return fmt.Errorf("only liked or bookmarked is valid for blog posts")
		}
	}
	return nil
}

func (r UpdateRequest) AffectsPublicCounts() bool {
	return r.Liked != nil || r.Rode != nil || r.BeenHere != nil
}

func (r UpdateRequest) CheckinDelta(kind EntityKind) *bool {
	switch kind {
	case KindRoute:
		return r.Rode
	case KindPlace:
		return r.BeenHere
	default:
		return nil
	}
}

type UpdateResponse struct {
	Kind          string  `json:"kind"`
	ID            string  `json:"id"`
	Liked         bool    `json:"liked"`
	Rode          *bool   `json:"rode,omitempty"`
	BeenHere      *bool   `json:"been_here,omitempty"`
	Bookmarked    bool    `json:"bookmarked"`
	Likes         uint64  `json:"likes"`
	RodeCount     *uint64 `json:"rode_count,omitempty"`
	BeenHereCount *uint64 `json:"been_here_count,omitempty"`
}

type SyncLocalRequest struct {
	RodeRoutes       []string `json:"rode_routes"`
	BeenPlaces       []string `json:"been_places"`
	BookmarkedRoutes []string `json:"bookmarked_routes"`
	BookmarkedPlaces []string `json:"bookmarked_places"`
}

type UpdateProfileRequest struct {
	DisplayName string  `json:"display_name"`
	Bike        *string `json:"bike,omitempty"`
}

type Store interface {
	FetchSummary(ctx context.Context) (Summary, error)
	UserState(ctx context.Context, uid string, defaultName *string) (MeResponse, error)
	UpdateVote(ctx context.Context, uid string, kind EntityKind, id string, req UpdateRequest, defaultName *string) (UpdateResponse, uint64, error)
	SyncLocal(ctx context.Context, uid string, rodeRoutes, beenPlaces, bookmarkedRoutes, bookmarkedPlaces []string, defaultName *string) (MeResponse, uint64, error)
	UpdateProfile(ctx context.Context, uid, displayName string, bike *string) (UserProfile, uint64, error)
	DeleteUser(ctx context.Context, uid string) (uint64, error)
}

func docID(kind EntityKind, id string) string {
	return string(kind) + ":" + id
}

func parseDocID(raw string) (EntityKind, string, bool) {
	k, id, ok := strings.Cut(raw, ":")
	if !ok || id == "" {
		return "", "", false
	}
	kind, valid := ParseEntityKind(k)
	return kind, id, valid
}

type storedCounts struct {
	likes    uint64
	checkins uint64
}

type storedVote struct {
	liked      bool
	checkedIn  bool
	bookmarked bool
}

func applyVoteDelta(prev storedVote, nextLiked, nextCheckedIn bool, counts *storedCounts) {
	if nextLiked != prev.liked {
		if nextLiked {
			counts.likes++
		} else if counts.likes > 0 {
			counts.likes--
		}
	}
	if nextCheckedIn != prev.checkedIn {
		if nextCheckedIn {
			counts.checkins++
		} else if counts.checkins > 0 {
			counts.checkins--
		}
	}
}

func buildUpdateResponse(kind EntityKind, id string, liked, checkedIn, bookmarked bool, likes, checkins uint64) UpdateResponse {
	resp := UpdateResponse{
		Kind:       string(kind),
		ID:         id,
		Liked:      liked,
		Bookmarked: bookmarked,
		Likes:      likes,
	}
	switch kind {
	case KindRoute:
		resp.Rode = &checkedIn
		resp.RodeCount = &checkins
	case KindPlace:
		resp.BeenHere = &checkedIn
		resp.BeenHereCount = &checkins
	}
	return resp
}

func buildUserResponse(uid string, profile UserProfile, votes map[string]storedVote) MeResponse {
	routes := make(map[string]RouteUserState)
	places := make(map[string]PlaceUserState)
	posts := make(map[string]PostUserState)

	for key, v := range votes {
		if !v.liked && !v.checkedIn && !v.bookmarked {
			continue
		}
		kind, id, ok := parseDocID(key)
		if !ok {
			continue
		}
		switch kind {
		case KindRoute:
			routes[id] = RouteUserState{Liked: v.liked, Rode: v.checkedIn, Bookmarked: v.bookmarked}
		case KindPlace:
			places[id] = PlaceUserState{Liked: v.liked, BeenHere: v.checkedIn, Bookmarked: v.bookmarked}
		case KindPost:
			if v.liked || v.bookmarked {
				posts[id] = PostUserState{Liked: v.liked, Bookmarked: v.bookmarked}
			}
		}
	}

	return MeResponse{
		UID:     uid,
		Profile: profile,
		Routes:  routes,
		Places:  places,
		Posts:   posts,
	}
}

type cachedSummary struct {
	bytes     []byte
	etag      string
	fetchedAt time.Time
}

type Service struct {
	store      Store
	CatalogIDs *matcher.CatalogIDs
	cacheTTL   time.Duration

	mu    sync.RWMutex
	cache *cachedSummary
	group singleflight.Group
}

func NewService(store Store, catalogIDs *matcher.CatalogIDs, cacheTTL time.Duration) *Service {
	return &Service{
		store:      store,
		CatalogIDs: catalogIDs,
		cacheTTL:   cacheTTL,
	}
}

func (s *Service) SummaryEncoded(ctx context.Context) ([]byte, string, error) {
	s.mu.RLock()
	if s.cache != nil && time.Since(s.cache.fetchedAt) < s.cacheTTL {
		b, e := s.cache.bytes, s.cache.etag
		s.mu.RUnlock()
		return b, e, nil
	}
	s.mu.RUnlock()

	v, err, _ := s.group.Do("summary", func() (any, error) {
		summary, err := s.store.FetchSummary(ctx)
		if err != nil {
			return nil, err
		}
		b, err := json.Marshal(summary)
		if err != nil {
			return nil, err
		}
		etag := computeSummaryETag(b)
		entry := &cachedSummary{bytes: b, etag: etag, fetchedAt: time.Now()}
		s.mu.Lock()
		s.cache = entry
		s.mu.Unlock()
		return entry, nil
	})
	if err != nil {
		return nil, "", err
	}
	entry := v.(*cachedSummary)
	return entry.bytes, entry.etag, nil
}

func (s *Service) InvalidateCache() {
	s.mu.Lock()
	s.cache = nil
	s.mu.Unlock()
}

func (s *Service) UserState(ctx context.Context, uid string, defaultName *string) (MeResponse, error) {
	return s.store.UserState(ctx, uid, defaultName)
}

func (s *Service) UpdateVote(ctx context.Context, uid string, kind EntityKind, id string, req UpdateRequest, defaultName *string) (UpdateResponse, uint64, error) {
	resp, writes, err := s.store.UpdateVote(ctx, uid, kind, id, req, defaultName)
	if err != nil {
		return UpdateResponse{}, 0, err
	}
	if req.AffectsPublicCounts() {
		s.InvalidateCache()
	}
	return resp, writes, nil
}

func (s *Service) filterValid(kind string, ids []string) []string {
	var out []string
	for _, id := range ids {
		if s.CatalogIDs.Contains(kind, id) {
			out = append(out, id)
		}
	}
	return out
}

func (s *Service) SyncLocal(ctx context.Context, uid string, rodeRoutes, beenPlaces, bookmarkedRoutes, bookmarkedPlaces []string, defaultName *string) (MeResponse, uint64, error) {
	affectsPublic := len(rodeRoutes) > 0 || len(beenPlaces) > 0
	resp, writes, err := s.store.SyncLocal(
		ctx,
		uid,
		s.filterValid("route", rodeRoutes),
		s.filterValid("place", beenPlaces),
		s.filterValid("route", bookmarkedRoutes),
		s.filterValid("place", bookmarkedPlaces),
		defaultName,
	)
	if err != nil {
		return MeResponse{}, 0, err
	}
	if affectsPublic {
		s.InvalidateCache()
	}
	return resp, writes, nil
}

func (s *Service) UpdateProfile(ctx context.Context, uid, displayName string, bike *string) (UserProfile, uint64, error) {
	return s.store.UpdateProfile(ctx, uid, displayName, bike)
}

func (s *Service) DeleteUser(ctx context.Context, uid string) (uint64, error) {
	writes, err := s.store.DeleteUser(ctx, uid)
	if err != nil {
		return 0, err
	}
	s.InvalidateCache()
	return writes, nil
}

func computeSummaryETag(data []byte) string {
	sum := sha256.Sum256(data)
	return fmt.Sprintf(`"eng-%s"`, matcher.EncodeHexPrefix(sum[:], 8))
}
