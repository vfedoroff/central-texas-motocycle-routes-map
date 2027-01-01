package engagement

import (
	"context"
	"fmt"
	"time"

	"cloud.google.com/go/firestore"
	"google.golang.org/api/iterator"
	"google.golang.org/grpc/codes"
	"google.golang.org/grpc/status"
)

type FirestoreStore struct {
	client *firestore.Client
}

func NewFirestoreStore(ctx context.Context, projectID string) (*FirestoreStore, error) {
	client, err := firestore.NewClient(ctx, projectID)
	if err != nil {
		return nil, fmt.Errorf("init firestore client: %w", err)
	}
	return &FirestoreStore{client: client}, nil
}

func (s *FirestoreStore) Close() error {
	return s.client.Close()
}

func readUint64Field(data map[string]any, key string) uint64 {
	v, ok := data[key]
	if !ok || v == nil {
		return 0
	}
	switch n := v.(type) {
	case int64:
		if n < 0 {
			return 0
		}
		return uint64(n)
	case int:
		if n < 0 {
			return 0
		}
		return uint64(n)
	case float64:
		if n < 0 {
			return 0
		}
		return uint64(n)
	default:
		return 0
	}
}

func readBoolField(data map[string]any, key string) bool {
	b, _ := data[key].(bool)
	return b
}

func readStringField(data map[string]any, key string) *string {
	s, ok := data[key].(string)
	if !ok {
		return nil
	}
	return &s
}

func (s *FirestoreStore) FetchSummary(ctx context.Context) (Summary, error) {
	summary := NewEmptySummary()
	iter := s.client.Collection("engagement").Documents(ctx)
	defer iter.Stop()

	for {
		doc, err := iter.Next()
		if err == iterator.Done {
			break
		}
		if err != nil {
			return Summary{}, fmt.Errorf("list engagement: %w", err)
		}
		kind, id, ok := parseDocID(doc.Ref.ID)
		if !ok {
			continue
		}
		data := doc.Data()
		likes := readUint64Field(data, "likes")
		checkins := readUint64Field(data, "checkins")
		if likes == 0 && checkins == 0 {
			continue
		}
		switch kind {
		case KindRoute:
			summary.Routes[id] = RouteCounts{Likes: likes, Rode: checkins}
		case KindPlace:
			summary.Places[id] = PlaceCounts{Likes: likes, BeenHere: checkins}
		case KindPost:
			if likes > 0 {
				summary.Posts[id] = PostCounts{Likes: likes}
			}
		}
	}
	return summary, nil
}

func (s *FirestoreStore) GetUserState(ctx context.Context, uid string, defaultName *string) (MeResponse, error) {
	profileDoc, err := s.client.Collection("users").Doc(uid).Get(ctx)
	var profileData map[string]any
	if err == nil {
		profileData = profileDoc.Data()
	} else if status.Code(err) != codes.NotFound {
		return MeResponse{}, fmt.Errorf("get user profile: %w", err)
	}

	nameRaw := readStringField(profileData, "display_name")
	if nameRaw == nil {
		nameRaw = defaultName
	}
	profile := UserProfile{
		DisplayName: SanitizeDisplayName(nameRaw),
		Bike:        SanitizeBike(readStringField(profileData, "bike")),
	}

	votes := make(map[string]storedVote)
	iter := s.client.Collection("users").Doc(uid).Collection("votes").Documents(ctx)
	defer iter.Stop()
	for {
		doc, err := iter.Next()
		if err == iterator.Done {
			break
		}
		if err != nil {
			return MeResponse{}, fmt.Errorf("list user votes: %w", err)
		}
		data := doc.Data()
		votes[doc.Ref.ID] = storedVote{
			liked:      readBoolField(data, "liked"),
			checkedIn:  readBoolField(data, "checked_in"),
			bookmarked: readBoolField(data, "bookmarked"),
		}
	}

	return buildUserResponse(uid, profile, votes), nil
}

func (s *FirestoreStore) UpdateVote(ctx context.Context, uid string, kind EntityKind, id string, req UpdateRequest, defaultName *string) (UpdateResponse, uint64, error) {
	key := docID(kind, id)
	voteRef := s.client.Collection("users").Doc(uid).Collection("votes").Doc(key)
	countRef := s.client.Collection("engagement").Doc(key)
	profileRef := s.client.Collection("users").Doc(uid)

	var (
		resp   UpdateResponse
		writes uint64
	)

	err := s.client.RunTransaction(ctx, func(_ context.Context, tx *firestore.Transaction) error {
		writes = 0
		voteSnap, err := tx.Get(voteRef)
		voteExists := err == nil
		var voteData map[string]any
		if voteExists {
			voteData = voteSnap.Data()
		} else if status.Code(err) != codes.NotFound {
			return err
		}

		countSnap, err := tx.Get(countRef)
		countExists := err == nil
		var countData map[string]any
		if countExists {
			countData = countSnap.Data()
		} else if status.Code(err) != codes.NotFound {
			return err
		}

		_, err = tx.Get(profileRef)
		profileExists := err == nil
		if err != nil && status.Code(err) != codes.NotFound {
			return err
		}

		prev := storedVote{
			liked:      readBoolField(voteData, "liked"),
			checkedIn:  readBoolField(voteData, "checked_in"),
			bookmarked: readBoolField(voteData, "bookmarked"),
		}
		counts := storedCounts{
			likes:    readUint64Field(countData, "likes"),
			checkins: readUint64Field(countData, "checkins"),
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

		nowStr := time.Now().UTC().Format(time.RFC3339)
		if !profileExists {
			if err := tx.Set(profileRef, map[string]any{
				"display_name": SanitizeDisplayName(defaultName),
				"updated_at":   nowStr,
			}); err != nil {
				return err
			}
			writes++
		}

		publicChanged := nextLiked != prev.liked || nextCheckedIn != prev.checkedIn
		privateChanged := nextBookmarked != prev.bookmarked

		if publicChanged || privateChanged {
			if !nextLiked && !nextCheckedIn && !nextBookmarked {
				if voteExists {
					if err := tx.Delete(voteRef); err != nil {
						return err
					}
					writes++
				}
			} else {
				if err := tx.Set(voteRef, map[string]any{
					"liked":      nextLiked,
					"checked_in": nextCheckedIn,
					"bookmarked": nextBookmarked,
					"updated_at": nowStr,
				}); err != nil {
					return err
				}
				writes++
			}
		}

		if publicChanged {
			applyVoteDelta(prev, nextLiked, nextCheckedIn, &counts)
			if counts.likes == 0 && counts.checkins == 0 {
				if countExists {
					if err := tx.Delete(countRef); err != nil {
						return err
					}
					writes++
				}
			} else {
				if err := tx.Set(countRef, map[string]any{
					"likes":    int64(counts.likes),
					"checkins": int64(counts.checkins),
				}); err != nil {
					return err
				}
				writes++
			}
		}

		resp = buildUpdateResponse(kind, id, nextLiked, nextCheckedIn, nextBookmarked, counts.likes, counts.checkins)
		return nil
	})
	if err != nil {
		return UpdateResponse{}, 0, fmt.Errorf("firestore update vote: %w", err)
	}
	return resp, writes, nil
}

func (s *FirestoreStore) SyncLocal(ctx context.Context, uid string, rodeRoutes, beenPlaces, bookmarkedRoutes, bookmarkedPlaces []string, defaultName *string) (MeResponse, uint64, error) {
	t := true
	var total uint64
	for _, id := range rodeRoutes {
		_, w, err := s.UpdateVote(ctx, uid, KindRoute, id, UpdateRequest{Rode: &t}, defaultName)
		if err != nil {
			return MeResponse{}, total, err
		}
		total += w
	}
	for _, id := range beenPlaces {
		_, w, err := s.UpdateVote(ctx, uid, KindPlace, id, UpdateRequest{BeenHere: &t}, defaultName)
		if err != nil {
			return MeResponse{}, total, err
		}
		total += w
	}
	for _, id := range bookmarkedRoutes {
		_, w, err := s.UpdateVote(ctx, uid, KindRoute, id, UpdateRequest{Bookmarked: &t}, defaultName)
		if err != nil {
			return MeResponse{}, total, err
		}
		total += w
	}
	for _, id := range bookmarkedPlaces {
		_, w, err := s.UpdateVote(ctx, uid, KindPlace, id, UpdateRequest{Bookmarked: &t}, defaultName)
		if err != nil {
			return MeResponse{}, total, err
		}
		total += w
	}
	state, err := s.GetUserState(ctx, uid, defaultName)
	return state, total, err
}

func (s *FirestoreStore) UpdateProfile(ctx context.Context, uid, displayName string, bike *string) (UserProfile, uint64, error) {
	cleanName := SanitizeDisplayName(&displayName)
	cleanBike := SanitizeBike(bike)
	var bikeVal any
	if cleanBike != nil {
		bikeVal = *cleanBike
	}
	_, err := s.client.Collection("users").Doc(uid).Set(ctx, map[string]any{
		"display_name": cleanName,
		"bike":         bikeVal,
		"updated_at":   time.Now().UTC().Format(time.RFC3339),
	})
	if err != nil {
		return UserProfile{}, 0, fmt.Errorf("firestore update profile: %w", err)
	}
	return UserProfile{DisplayName: cleanName, Bike: cleanBike}, 1, nil
}

func (s *FirestoreStore) DeleteUser(ctx context.Context, uid string) (uint64, error) {
	var total uint64
	iter := s.client.Collection("users").Doc(uid).Collection("votes").Documents(ctx)
	var voteIDs []string
	for {
		doc, err := iter.Next()
		if err == iterator.Done {
			break
		}
		if err != nil {
			iter.Stop()
			return total, fmt.Errorf("list user votes for delete: %w", err)
		}
		if _, _, ok := parseDocID(doc.Ref.ID); ok {
			voteIDs = append(voteIDs, doc.Ref.ID)
		}
	}
	iter.Stop()

	for _, shortID := range voteIDs {
		voteRef := s.client.Collection("users").Doc(uid).Collection("votes").Doc(shortID)
		countRef := s.client.Collection("engagement").Doc(shortID)
		var txWrites uint64
		err := s.client.RunTransaction(ctx, func(_ context.Context, tx *firestore.Transaction) error {
			txWrites = 0
			vSnap, err := tx.Get(voteRef)
			if status.Code(err) == codes.NotFound {
				return nil
			}
			if err != nil {
				return err
			}
			cSnap, err := tx.Get(countRef)
			cExists := err == nil
			var cData map[string]any
			if cExists {
				cData = cSnap.Data()
			} else if status.Code(err) != codes.NotFound {
				return err
			}
			vData := vSnap.Data()
			liked := readBoolField(vData, "liked")
			checkedIn := readBoolField(vData, "checked_in")
			likes := readUint64Field(cData, "likes")
			checkins := readUint64Field(cData, "checkins")

			if err := tx.Delete(voteRef); err != nil {
				return err
			}
			txWrites++

			if cExists && (liked || checkedIn) {
				if liked && likes > 0 {
					likes--
				}
				if checkedIn && checkins > 0 {
					checkins--
				}
				if likes == 0 && checkins == 0 {
					if err := tx.Delete(countRef); err != nil {
						return err
					}
				} else if err := tx.Set(countRef, map[string]any{
					"likes":    int64(likes),
					"checkins": int64(checkins),
				}); err != nil {
					return err
				}
				txWrites++
			}
			return nil
		})
		if err != nil {
			return total, fmt.Errorf("delete vote %s: %w", shortID, err)
		}
		total += txWrites
	}

	if _, err := s.client.Collection("users").Doc(uid).Delete(ctx); err != nil {
		return total, fmt.Errorf("delete user profile: %w", err)
	}
	total++
	return total, nil
}
