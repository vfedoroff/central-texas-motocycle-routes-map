package engagement

import (
	"context"
	"sync"
)

type MemoryStore struct {
	mu       sync.RWMutex
	counts   map[string]storedCounts
	profiles map[string]UserProfile
	votes    map[string]map[string]storedVote
}

func NewMemoryStore() *MemoryStore {
	return &MemoryStore{
		counts:   make(map[string]storedCounts),
		profiles: make(map[string]UserProfile),
		votes:    make(map[string]map[string]storedVote),
	}
}

func (s *MemoryStore) FetchSummary(_ context.Context) (Summary, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()

	summary := NewEmptySummary()
	for key, c := range s.counts {
		if c.likes == 0 && c.checkins == 0 {
			continue
		}
		kind, id, ok := parseDocID(key)
		if !ok {
			continue
		}
		switch kind {
		case KindRoute:
			summary.Routes[id] = RouteCounts{Likes: c.likes, Rode: c.checkins}
		case KindPlace:
			summary.Places[id] = PlaceCounts{Likes: c.likes, BeenHere: c.checkins}
		case KindPost:
			if c.likes > 0 {
				summary.Posts[id] = PostCounts{Likes: c.likes}
			}
		}
	}
	return summary, nil
}

func (s *MemoryStore) GetUserState(_ context.Context, uid string, defaultName *string) (MeResponse, error) {
	s.mu.RLock()
	defer s.mu.RUnlock()

	profile, ok := s.profiles[uid]
	if !ok {
		profile = UserProfile{DisplayName: SanitizeDisplayName(defaultName)}
	}
	return buildUserResponse(uid, profile, s.votes[uid]), nil
}

func (s *MemoryStore) updateVoteLocked(uid string, kind EntityKind, id string, req UpdateRequest, defaultName *string) (UpdateResponse, uint64) {
	var writes uint64
	if _, ok := s.profiles[uid]; !ok {
		s.profiles[uid] = UserProfile{DisplayName: SanitizeDisplayName(defaultName)}
		writes++
	}

	key := docID(kind, id)
	userVotes := s.votes[uid]
	var prev storedVote
	if userVotes != nil {
		prev = userVotes[key]
	}

	nextLiked := prev.liked
	if req.Liked != nil {
		nextLiked = *req.Liked
	}
	nextCheckedIn := prev.checkedIn
	if delta := req.CheckinDelta(kind); delta != nil {
		nextCheckedIn = *delta
	}
	nextBookmarked := prev.bookmarked
	if req.Bookmarked != nil {
		nextBookmarked = *req.Bookmarked
	}

	publicChanged := nextLiked != prev.liked || nextCheckedIn != prev.checkedIn
	privateChanged := nextBookmarked != prev.bookmarked

	c := s.counts[key]
	if publicChanged {
		applyVoteDelta(prev, nextLiked, nextCheckedIn, &c)
		if c.likes == 0 && c.checkins == 0 {
			delete(s.counts, key)
		} else {
			s.counts[key] = c
		}
		writes++
	}

	if publicChanged || privateChanged {
		if userVotes == nil {
			userVotes = make(map[string]storedVote)
			s.votes[uid] = userVotes
		}
		if !nextLiked && !nextCheckedIn && !nextBookmarked {
			delete(userVotes, key)
		} else {
			userVotes[key] = storedVote{liked: nextLiked, checkedIn: nextCheckedIn, bookmarked: nextBookmarked}
		}
		writes++
	}

	return buildUpdateResponse(kind, id, nextLiked, nextCheckedIn, nextBookmarked, c.likes, c.checkins), writes
}

func (s *MemoryStore) UpdateVote(_ context.Context, uid string, kind EntityKind, id string, req UpdateRequest, defaultName *string) (UpdateResponse, uint64, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	resp, writes := s.updateVoteLocked(uid, kind, id, req, defaultName)
	return resp, writes, nil
}

func (s *MemoryStore) SyncLocal(_ context.Context, uid string, rodeRoutes, beenPlaces, bookmarkedRoutes, bookmarkedPlaces []string, defaultName *string) (MeResponse, uint64, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	t := true
	var total uint64
	for _, id := range rodeRoutes {
		_, w := s.updateVoteLocked(uid, KindRoute, id, UpdateRequest{Rode: &t}, defaultName)
		total += w
	}
	for _, id := range beenPlaces {
		_, w := s.updateVoteLocked(uid, KindPlace, id, UpdateRequest{BeenHere: &t}, defaultName)
		total += w
	}
	for _, id := range bookmarkedRoutes {
		_, w := s.updateVoteLocked(uid, KindRoute, id, UpdateRequest{Bookmarked: &t}, defaultName)
		total += w
	}
	for _, id := range bookmarkedPlaces {
		_, w := s.updateVoteLocked(uid, KindPlace, id, UpdateRequest{Bookmarked: &t}, defaultName)
		total += w
	}
	profile := s.profiles[uid]
	if profile.DisplayName == "" {
		profile = UserProfile{DisplayName: SanitizeDisplayName(defaultName)}
	}
	return buildUserResponse(uid, profile, s.votes[uid]), total, nil
}

func (s *MemoryStore) UpdateProfile(_ context.Context, uid, displayName string, bike *string) (UserProfile, uint64, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	profile := UserProfile{
		DisplayName: SanitizeDisplayName(&displayName),
		Bike:        SanitizeBike(bike),
	}
	s.profiles[uid] = profile
	return profile, 1, nil
}

func (s *MemoryStore) DeleteUser(_ context.Context, uid string) (uint64, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	var writes uint64
	if userVotes, ok := s.votes[uid]; ok {
		for key, v := range userVotes {
			if c, exists := s.counts[key]; exists {
				if v.liked && c.likes > 0 {
					c.likes--
				}
				if v.checkedIn && c.checkins > 0 {
					c.checkins--
				}
				if c.likes == 0 && c.checkins == 0 {
					delete(s.counts, key)
				} else {
					s.counts[key] = c
				}
				writes++
			}
			writes++
		}
		delete(s.votes, uid)
	}
	if _, ok := s.profiles[uid]; ok {
		delete(s.profiles, uid)
		writes++
	}
	return writes, nil
}
