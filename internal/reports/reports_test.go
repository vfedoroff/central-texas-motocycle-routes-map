package reports

import (
	"strings"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/matcher"
)

func TestNeutralizesGitHubMentionsWithoutBreakingEmails(t *testing.T) {
	got := NeutralizeGitHubMentions("Hey @octocat and @org/team check foo@bar.com")
	want := "Hey `@octocat` and `@org/team` check foo@bar.com"
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
	if safe := NeutralizeGitHubMentions("Already `@safe` mention"); safe != "Already `@safe` mention" {
		t.Fatalf("already neutralized changed: %q", safe)
	}
}

func TestPreparesStructuredIssueWithoutRawUID(t *testing.T) {
	ids := matcher.NewCatalogIDs()
	ids.Routes["willow-city-loop"] = "Willow City Loop"
	routeID := "willow-city-loop"
	pagePath := "/routes/willow-city-loop/"
	bike := "BMW R1250GS"

	issue, err := PrepareIssue(CreateRequest{
		Kind:     TargetRoute,
		ID:       &routeID,
		Category: CategoryRoadClosure,
		Message:  "Bridge closed near mile 4, ping @someone please.",
		PagePath: &pagePath,
	}, ids, "https://ride.v79tx.com", "secret-uid-12345", "Alex", &bike)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if issue.Title != "[Rider Report] Road closed / construction: Willow City Loop" {
		t.Fatalf("unexpected title: %q", issue.Title)
	}
	if !strings.Contains(issue.Body, "Alex (BMW R1250GS)") {
		t.Fatalf("body missing reporter bike: %s", issue.Body)
	}
	if !strings.Contains(issue.Body, "`@someone`") {
		t.Fatalf("body missing neutralized mention: %s", issue.Body)
	}
	if strings.Contains(issue.Body, "secret-uid-12345") {
		t.Fatalf("body leaked raw UID: %s", issue.Body)
	}
	if !strings.Contains(issue.Body, "https://ride.v79tx.com/routes/willow-city-loop/") {
		t.Fatalf("body missing full URL: %s", issue.Body)
	}
}

func TestRejectsShortMessageAndUnknownTarget(t *testing.T) {
	ids := matcher.NewCatalogIDs()
	_, err := PrepareIssue(CreateRequest{
		Kind:     TargetGeneral,
		Category: CategorySiteBug,
		Message:  "Too short",
	}, ids, "https://ride.v79tx.com", "u1", "R", nil)
	if err == nil || err.Kind != ErrBadRequest {
		t.Fatalf("expected ErrBadRequest, got %v", err)
	}

	missingID := "no-such-route"
	_, err = PrepareIssue(CreateRequest{
		Kind:     TargetRoute,
		ID:       &missingID,
		Category: CategoryMapGPX,
		Message:  "The GPX file has a gap near the river crossing.",
	}, ids, "https://ride.v79tx.com", "u1", "R", nil)
	if err == nil || err.Kind != ErrNotFound {
		t.Fatalf("expected ErrNotFound, got %v", err)
	}
}
