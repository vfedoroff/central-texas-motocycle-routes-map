package engagement

import (
	"context"
	"encoding/json"
	"strings"
	"testing"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
)

func TestSanitizesProfileFields(t *testing.T) {
	if got := SanitizeDisplayName(nil); got != "Rider" {
		t.Fatalf("nil name: got %q", got)
	}
	blank := "   \n\t "
	if got := SanitizeDisplayName(&blank); got != "Rider" {
		t.Fatalf("blank name: got %q", got)
	}
	messy := "  Alex \x07 Smith  "
	if got := SanitizeDisplayName(&messy); got != "Alex Smith" {
		t.Fatalf("messy name: got %q", got)
	}
	long := strings.Repeat("a", 80)
	if got := len([]rune(SanitizeDisplayName(&long))); got != 40 {
		t.Fatalf("long name rune len: got %d", got)
	}
	emptyBike := "  "
	if got := SanitizeBike(&emptyBike); got != nil {
		t.Fatalf("empty bike: expected nil, got %q", *got)
	}
	bike := "Triumph Tiger 900"
	if got := SanitizeBike(&bike); got == nil || *got != "Triumph Tiger 900" {
		t.Fatalf("bike: got %v", got)
	}
}

func TestMemoryStoreHandlesTogglesSyncAndDelete(t *testing.T) {
	ctx := context.Background()
	store := NewMemoryStore()
	ids := matcher.NewCatalogIDs()
	ids.Routes["r1"] = "Route 1"
	ids.Places["p1"] = "Place 1"
	svc := NewService(store, ids, 60*time.Second)

	mike := "Mike"
	tr := true
	fl := false

	res, _, err := svc.UpdateVote(ctx, "u1", KindRoute, "r1", UpdateRequest{Liked: &tr, Rode: &tr}, &mike)
	if err != nil {
		t.Fatal(err)
	}
	if res.Likes != 1 || res.RodeCount == nil || *res.RodeCount != 1 || res.Bookmarked {
		t.Fatalf("unexpected res: %+v", res)
	}

	// Idempotent second call.
	res2, _, err := svc.UpdateVote(ctx, "u1", KindRoute, "r1", UpdateRequest{Liked: &tr, Rode: &tr}, &mike)
	if err != nil || res2.Likes != 1 || *res2.RodeCount != 1 {
		t.Fatalf("expected idempotent result, got %+v err=%v", res2, err)
	}

	// Bookmark-only post must not affect public counts.
	postBM, _, err := svc.UpdateVote(ctx, "u1", KindPost, "post-1", UpdateRequest{Bookmarked: &tr}, &mike)
	if err != nil || !postBM.Bookmarked || postBM.Liked || postBM.Likes != 0 {
		t.Fatalf("unexpected post bookmark: %+v err=%v", postBM, err)
	}

	sumBytes, _, err := svc.GetSummaryEncoded(ctx)
	if err != nil {
		t.Fatal(err)
	}
	var sumBefore Summary
	if err := json.Unmarshal(sumBytes, &sumBefore); err != nil {
		t.Fatal(err)
	}
	if len(sumBefore.Posts) != 0 {
		t.Fatalf("expected empty post summary, got %+v", sumBefore.Posts)
	}

	// Sync local merges check-ins and bookmarks while ignoring unknown IDs.
	me, _, err := svc.SyncLocal(ctx, "u1", []string{"r1", "missing-route"}, []string{"p1"}, []string{"r1", "missing-route"}, []string{"p1"}, &mike)
	if err != nil {
		t.Fatal(err)
	}
	if !me.Routes["r1"].Liked || !me.Routes["r1"].Rode || !me.Routes["r1"].Bookmarked {
		t.Fatalf("unexpected route state: %+v", me.Routes["r1"])
	}
	if !me.Places["p1"].BeenHere || !me.Places["p1"].Bookmarked {
		t.Fatalf("unexpected place state: %+v", me.Places["p1"])
	}
	if !me.Posts["post-1"].Bookmarked {
		t.Fatalf("expected post-1 bookmarked")
	}

	// Unbookmarking post-1 removes empty entry.
	if _, _, err := svc.UpdateVote(ctx, "u1", KindPost, "post-1", UpdateRequest{Bookmarked: &fl}, &mike); err != nil {
		t.Fatal(err)
	}
	meAfter, err := svc.GetUserState(ctx, "u1", &mike)
	if err != nil {
		t.Fatal(err)
	}
	if _, exists := meAfter.Posts["post-1"]; exists {
		t.Fatalf("expected post-1 removed after unbookmark")
	}

	// Clear likes/check-ins while keeping bookmark, then delete user cleanly.
	if _, _, err := svc.UpdateVote(ctx, "u1", KindRoute, "r1", UpdateRequest{Liked: &fl, Rode: &fl, Bookmarked: &tr}, &mike); err != nil {
		t.Fatal(err)
	}
	if _, err := svc.DeleteUser(ctx, "u1"); err != nil {
		t.Fatal(err)
	}

	sumBytesAfter, _, err := svc.GetSummaryEncoded(ctx)
	if err != nil {
		t.Fatal(err)
	}
	var sumAfter Summary
	if err := json.Unmarshal(sumBytesAfter, &sumAfter); err != nil {
		t.Fatal(err)
	}
	if len(sumAfter.Routes) != 0 || len(sumAfter.Places) != 0 {
		t.Fatalf("expected empty summary after delete, got %+v", sumAfter)
	}
}
