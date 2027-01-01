package render

import (
	"strings"
	"testing"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

func TestMarkdownSanitization(t *testing.T) {
	raw := `Hello <script>alert(1)</script> ![img](http://evil/x.png) [bad](javascript:alert(1)) [ok](https://example.com) [rel](/routes/)`
	out := Markdown(raw)
	if strings.Contains(out, "<script") || strings.Contains(out, "<img") || strings.Contains(out, "javascript:") {
		t.Fatalf("unsafe HTML survived markdown sanitizer: %s", out)
	}
	if !strings.Contains(out, `href="https://example.com"`) || !strings.Contains(out, `href="/routes/"`) || !strings.Contains(out, `href="#"`) {
		t.Fatalf("unexpected sanitized links: %s", out)
	}
}

func TestAll17TemplatesRenderWithMissingKeyError(t *testing.T) {
	r, err := New()
	if err != nil {
		t.Fatalf("New: %v", err)
	}
	branding := DefaultSiteBranding()
	feed := BuildStateFeedInfo(branding, []catalog.StateConfig{{Code: "tx", Name: "Texas"}})
	base := "https://ride.v79tx.com"

	cat := "Twisties & Canyons"
	col := "#b91c1c"
	dist := 42.5
	rt := catalog.RouteTypeLoop
	gpx := "/downloads/routes/demo.gpx"
	geom := "/data/geometry/routes/demo.geojson"
	routeDetail := &catalog.ObjectDetail{
		Key:             catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "demo"},
		Title:           "Demo *Twisty* Ride",
		Summary:         "Great hill country loop",
		Category:        &cat,
		Color:           &col,
		DistanceMi:      &dist,
		RouteType:       &rt,
		GPXURL:          &gpx,
		GeometryURL:     &geom,
		NavigationLinks: []catalog.NavigationLink{{Label: "Open", URL: "https://www.google.com/maps/dir/?api=1", Mode: catalog.NavigationModeStage}},
	}
	pc := catalog.PlaceCategoryViewpoint
	coord := catalog.Coordinate{-98.5, 30.2}
	addr := "123 Main St, Fredericksburg, TX"
	placeDetail := &catalog.ObjectDetail{
		Key:           catalog.ObjectKey{Kind: catalog.ObjectKindPlace, ID: "demo-place"},
		Title:         "Demo Overlook",
		Summary:       "Scenic stop",
		PlaceCategory: &pc,
		Coordinates:   &coord,
		Address:       &addr,
	}
	roadDetail := &catalog.ObjectDetail{
		Key:     catalog.ObjectKey{Kind: catalog.ObjectKindRoad, ID: "demo-road"},
		Title:   "RM 337",
		Summary: "Scenic canyon road",
	}
	post := catalog.BlogPost{
		ID:           "2026-12-27-test",
		Kind:         catalog.PostKindStory,
		Title:        "Test Post",
		Summary:      "Short summary",
		PublishedOn:  "2026-12-27",
		BodyMarkdown: "Hello world.",
	}
	adv := []catalog.ResolvedRoadAdvisory{{
		ID: "a1", Road: "RM 336", Kind: "Z", Desc: "Closed", SourceLabel: "County", VerifiedOn: "2026-12-01", ValidUntil: "2027-01-01",
	}}
	card := FeaturedRouteCard{
		ID: "demo", Title: "Demo", Summary: "S", Category: cat, Color: col,
		DistanceLabel: "42.5 mi", RouteTypeLabel: "Loop", PageURL: "/routes/demo/", MapURL: "/map/?kind=route&id=demo",
		GPXURL: gpx, CardImageURL: "/social/routes/demo-card.abc.jpg", FullImageURL: "/social/routes/demo.abc.jpg",
	}

	checks := []struct {
		name     string
		fn       func() ([]byte, error)
		contains []string
	}{
		{"home", func() ([]byte, error) {
			return r.RenderHome(branding, feed, base, base+"/social/overview-og.abc.jpg", "/social/overview.abc.jpg", "{}", "", 1, 1, 1, []FeaturedRouteCard{card}, nil, nil)
		}, []string{`og:image:type" content="image/jpeg"`, `id="hero-map-root"`, `An Atlas of Central Texas Motorcycle Roads`}},
		{"root_map", func() ([]byte, error) {
			return r.RenderRootMap(branding, feed, base, "", "{}", nil, nil, nil)
		}, []string{`id="catalog-config"`, `class="map-page-body"`}},
		{"routes_index", func() ([]byte, error) {
			return r.RenderRoutesIndex(branding, base, base+"/social/routes/demo-og.abc.jpg", []FeaturedRouteCard{card}, "[]")
		}, []string{`data-routes-directory`, `id="routes-directory-data"`}},
		{"route", func() ([]byte, error) {
			return r.RenderRoutePage(branding, base, routeDetail, base+"/social/routes/demo-og.abc.jpg", "/social/routes/demo.abc.jpg", nil, nil)
		}, []string{`og:image:type" content="image/jpeg"`, `#b91c1c`, `id="btn-share-route"`, `data-engagement-bar`, `FM / RM / RR`}},
		{"places_index", func() ([]byte, error) {
			return r.RenderPlacesIndex(branding, base, 1, 2, 30, []PlaceDirectoryCard{{ID: "p", Title: "P", PageURL: "/places/p/", MapURL: "/map/"}}, "[]")
		}, []string{`data-places-directory`, `id="places-directory-data"`, `/places/page/2/`}},
		{"place", func() ([]byte, error) {
			return r.RenderPlacePage(branding, base, placeDetail, "Texas", "TX", base+"/social/places/demo-place-og.abc.jpg", "/social/places/demo-place.abc.jpg", nil, nil)
		}, []string{`og:image:type" content="image/jpeg"`, `id="btn-share-place"`, `"addressRegion":"TX"`}},
		{"road", func() ([]byte, error) { return r.RenderRoadPage(branding, base, roadDetail) }, []string{`RM 337`}},
		{"alerts", func() ([]byte, error) {
			return r.RenderAlertsPage(branding, feed, base, base+"/social/alerts-og.abc.jpg", "/social/alerts.abc.jpg", adv)
		}, []string{`id="live-txdot-heading"`, `Central Texas Road Alerts &amp; Closures`, `og:image:type" content="image/jpeg"`}},
		{"blog_index", func() ([]byte, error) {
			return r.RenderBlogIndex(branding, base, []PostCardView{{ID: post.ID, Title: post.Title, KindLabel: "Story", KindSlug: "story", PublishedOn: post.PublishedOn, PublishedHuman: "December 27, 2026", URL: "/blog/" + post.ID + "/"}})
		}, []string{`id="blog-posts-grid"`, `data-filter="story"`}},
		{"blog_post", func() ([]byte, error) {
			return r.RenderBlogPost(branding, base, post, "<p>Body</p>", "Ride Atlas", base+"/social/overview-og.abc.jpg", nil, nil, nil)
		}, []string{`og:image:type" content="image/jpeg"`, `class="article-title"`}},
		{"about", func() ([]byte, error) { return r.RenderAbout(branding, feed, base) }, []string{`About Ride Atlas`}},
		{"sources", func() ([]byte, error) { return r.RenderSources(branding, feed, base) }, []string{`Data Sources`, `/data/tx-zips.json`}},
		{"how_to_use_gpx", func() ([]byte, error) { return r.RenderHowToUseGPX(branding, feed, base) }, []string{`Garmin`}},
		{"links", func() ([]byte, error) { return r.RenderLinks(branding, feed, base) }, []string{`Harley-Davidson Ride Planner`, `Two Wheeled Texans`}},
		{"privacy", func() ([]byte, error) { return r.RenderPrivacy(branding, base) }, []string{`id="consent-status-badge"`, `catalog_open_map_click`}},
		{"bookmarks", func() ([]byte, error) { return r.RenderBookmarks(branding, base, `{}`) }, []string{`id="bookmarks-root"`, `id="bookmarks-thumbs-data"`}},
		{"404", func() ([]byte, error) { return r.RenderNotFound(branding) }, []string{`This road doesn't go through.`, `404-road-glide.avif`}},
	}

	for _, tc := range checks {
		t.Run(tc.name, func(t *testing.T) {
			out, err := tc.fn()
			if err != nil {
				t.Fatalf("render %s: %v", tc.name, err)
			}
			s := string(out)
			for _, sub := range tc.contains {
				if !strings.Contains(s, sub) {
					t.Errorf("%s missing expected substring %q", tc.name, sub)
				}
			}
		})
	}
}

func TestRelatedRoutesForRoutePrioritizesState(t *testing.T) {
	txTarget := &catalog.Object{
		Key: catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "tx-a"}, Title: "TX A", State: "tx", Region: "hill-country",
		Route: &catalog.RoutePayload{Category: "Twisties"}, Geometry: []catalog.Coordinate{{-98.5, 30.2}},
	}
	all := []catalog.Object{
		*txTarget,
		{Key: catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "fl-twisty"}, Title: "FL Twisty", State: "fl", Route: &catalog.RoutePayload{Category: "Twisties"}, Geometry: []catalog.Coordinate{{-81.5, 29.0}}},
		{Key: catalog.ObjectKey{Kind: catalog.ObjectKindRoute, ID: "tx-cruise"}, Title: "TX Cruise", State: "tx", Region: "hill-country", Route: &catalog.RoutePayload{Category: "Cruising"}, Geometry: []catalog.Coordinate{{-98.6, 30.3}}},
	}
	got := RelatedRoutes(txTarget, all, 2)
	if len(got) != 2 || got[0].Key.ID != "tx-cruise" {
		t.Fatalf("expected same-state route first, got %+v", got)
	}
}

func TestSitemapIndexAndRobots(t *testing.T) {
	xmlIdx := SitemapIndex([]SitemapIndexEntry{
		{Loc: "https://ride.v79tx.com/sitemap-global.xml"},
		{Loc: "https://ride.v79tx.com/sitemap-tx.xml", LastMod: "2026-12-27"},
	})
	if !strings.Contains(xmlIdx, "<sitemapindex") || !strings.Contains(xmlIdx, "sitemap-tx.xml") {
		t.Fatalf("unexpected sitemap index: %s", xmlIdx)
	}
	if !strings.Contains(RobotsTxt("https://ride.v79tx.com", false), "Disallow: /") {
		t.Fatal("expected non-prod robots.txt to disallow /")
	}
}
