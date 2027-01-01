package scaffold

import (
	"os"
	"path/filepath"
	"testing"
)

func TestScaffoldRoutePlacePostAdvisoryState(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "content", "states", "tx"), 0o755); err != nil {
		t.Fatal(err)
	}

	r, err := CreateRoute(RouteOptions{Root: root, ID: "demo-loop", Title: "Demo Loop", Date: "2026-12-31"})
	if err != nil || len(r.CreatedFiles) != 2 {
		t.Fatalf("CreateRoute failed: %+v err=%v", r, err)
	}
	// Duplicate must fail (O_EXCL).
	if _, err := CreateRoute(RouteOptions{Root: root, ID: "demo-loop", Title: "Demo Loop", Date: "2026-12-31"}); err == nil {
		t.Fatal("expected duplicate route error")
	}

	p, err := CreatePlace(PlaceOptions{Root: root, ID: "demo-stop", Title: "Demo Stop", Lat: 30.2, Lon: -98.5, Date: "2026-12-31"})
	if err != nil || len(p.CreatedFiles) != 1 {
		t.Fatalf("CreatePlace failed: %+v err=%v", p, err)
	}

	post, err := CreatePost(PostOptions{Root: root, Slug: "hello-world", Title: "Hello \"World\"", Date: "2026-12-31"})
	if err != nil || post.ID != "2026-12-31-hello-world" {
		t.Fatalf("CreatePost failed: %+v err=%v", post, err)
	}

	adv, err := CreateAdvisory(AdvisoryOptions{Root: root, ID: "adv-one", Road: "FM 1431", Kind: "Z", ValidForDays: 14, Date: "2026-12-31"})
	if err != nil || len(adv.CreatedFiles) != 1 {
		t.Fatalf("CreateAdvisory failed: %+v err=%v", adv, err)
	}
	if _, err := CreateAdvisory(AdvisoryOptions{Root: root, ID: "adv-one", Road: "FM 1431", Date: "2026-12-31"}); err == nil {
		t.Fatal("expected duplicate advisory error")
	}

	st, err := CreateState(StateOptions{Root: root, Code: "fl", Name: "Florida", Slug: "florida", Timezone: "America/New_York"})
	if err != nil || len(st.CreatedFiles) != 3 {
		t.Fatalf("CreateState failed: %+v err=%v", st, err)
	}
}
