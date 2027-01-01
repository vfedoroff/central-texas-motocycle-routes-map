// Package render renders HTML pages, Markdown, RSS feeds, sitemaps, and robots.txt.
package render

import (
	"bytes"
	"embed"
	"fmt"
	"html/template"
	"math"
	"net/url"
	"slices"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

//go:embed templates/*.html
var templatesFS embed.FS

// PlacesPerPage is the pagination page size for /places/ and /places/page/{N}/.
const PlacesPerPage = 24

// RoutesPerPage is the pagination page size for /routes/ and /routes/page/{N}/.
const RoutesPerPage = 24

// SiteBranding holds site-wide brand and region text derived from SiteConfig.
type SiteBranding struct {
	SiteTitle         string
	RegionShort       string
	RegionDescription string
	RepositoryURL     string
}

// DefaultSiteBranding returns the default Texas Ride Atlas branding.
func DefaultSiteBranding() SiteBranding {
	return SiteBranding{
		SiteTitle:         "Ride Atlas",
		RegionShort:       "Central Texas",
		RegionDescription: "Central Texas and the Hill Country",
		RepositoryURL:     "https://github.com/vfedoroff/central-texas-motocycle-routes-map",
	}
}

// BrandingFromSiteConfig converts catalog.SiteConfig to SiteBranding.
func BrandingFromSiteConfig(cfg catalog.SiteConfig) SiteBranding {
	b := DefaultSiteBranding()
	if strings.TrimSpace(cfg.Title) != "" {
		b.SiteTitle = strings.TrimSpace(cfg.Title)
	}
	if cfg.RegionShort != nil && strings.TrimSpace(*cfg.RegionShort) != "" {
		b.RegionShort = strings.TrimSpace(*cfg.RegionShort)
	}
	if cfg.RegionDescription != nil && strings.TrimSpace(*cfg.RegionDescription) != "" {
		b.RegionDescription = strings.TrimSpace(*cfg.RegionDescription)
	}
	if cfg.RepositoryURL != nil && strings.TrimSpace(*cfg.RepositoryURL) != "" {
		b.RepositoryURL = strings.TrimSpace(*cfg.RepositoryURL)
	}
	return b
}

// HeaderView supplies data to the shared _chrome.html header partial.
type HeaderView struct {
	Branding  SiteBranding
	ActiveNav string
}

// FeaturedRouteCard is used on home, routes index, and related routes grids.
type FeaturedRouteCard struct {
	ID                string
	Title             string
	Summary           string
	Category          string
	Color             string
	DistanceLabel     string
	EstimatedRideTime string
	RouteTypeLabel    string
	StartLabel        string
	PageURL           string
	MapURL            string
	GPXURL            string
	CardImageURL      string
	FullImageURL      string
	LazyImage         bool
	EagerHighPriority bool
}

// PlaceTagHighlight represents a coarse place tag tile on the home page.
type PlaceTagHighlight struct {
	TagID    string
	Label    string
	Count    int
	URL      string
	ThumbURL string
}

// PlaceDirectoryCard represents a stop card on /places/.
type PlaceDirectoryCard struct {
	ID            string
	Title         string
	Summary       string
	CategoryLabel string
	Town          string
	PageURL       string
	MapURL        string
	ThumbURL      string
}

// PaginationLink represents one page button in /places/ pagination.
type PaginationLink struct {
	Number    int
	URL       string
	IsCurrent bool
}

// PostCardView represents a blog post card on / and /blog/.
type PostCardView struct {
	ID             string
	Title          string
	Summary        string
	Author         string
	KindLabel      string
	KindSlug       string
	IsAnnouncement bool
	Pinned         bool
	Draft          bool
	PublishedOn    string
	PublishedHuman string
	ReadingTimeMin uint32
	URL            string
}

// CoverPhotoView represents a blog post cover image.
type CoverPhotoView struct {
	Src     string
	Alt     string
	Caption string
}

// BlogRelatedRoute is a route card linked from a blog post.
type BlogRelatedRoute struct {
	ID            string
	Title         string
	Color         string
	DistanceLabel string
	PageURL       string
	MapURL        string
}

// BlogRelatedPlace is a place link from a blog post.
type BlogRelatedPlace struct {
	Title   string
	PageURL string
	MapURL  string
}

// RootCatalogLink renders inside <noscript> on /map/.
type RootCatalogLink struct {
	Title   string
	Summary string
	URL     string
}

// FeedLink represents a road status feed or community link.
type FeedLink struct {
	Label string
	URL   string
	Note  string
}

// ElevationChartView holds precomputed inline SVG paths for route elevation charts.
type ElevationChartView struct {
	LinePath    string
	AreaPath    string
	StrokeColor string
	EndMiLabel  string
}

// FuelStopView formats a fuel stop for route.html.
type FuelStopView struct {
	Name         string
	Mile         float64
	OffRouteMi   float64
	ShowOffRoute bool
	Address      string
	Description  string
	Note         string
	MapsURL      string
	OSMID        string
	PlaceURL     string
}

// UnpavedSegView formats an unpaved road segment for route.html.
type UnpavedSegView struct {
	StartMi  float64
	EndMi    float64
	LengthMi float64
	RoadName string
	Surface  string
}

// HeroPhotoView formats a place hero photo for place.html.
type HeroPhotoView struct {
	URL    string
	Alt    string
	Width  uint32
	Height uint32
	Credit string
	Rights string
}

// PlaceRouteLink formats a nearby route link on place.html.
type PlaceRouteLink struct {
	RouteID        string
	Title          string
	PageURL        string
	Color          string
	DistanceLabel  string
	RouteTypeLabel string
	RelationLabel  string
}

// NearbyPlaceLink formats a nearby stop link on place.html.
type NearbyPlaceLink struct {
	Title         string
	PageURL       string
	CategoryLabel string
	DistanceLabel string
}

// Renderer holds pre-parsed, cloned html/template sets safe for concurrent Execute calls.
type Renderer struct {
	tmpls map[string]*template.Template
}

var pageTemplateNames = []string{
	"home.html",
	"root_map.html",
	"routes_index.html",
	"route.html",
	"places_index.html",
	"place.html",
	"road.html",
	"alerts.html",
	"blog_index.html",
	"blog_post.html",
	"about.html",
	"sources.html",
	"how_to_use_gpx.html",
	"links.html",
	"privacy.html",
	"bookmarks.html",
	"404.html",
}

// New parses all 17 embedded HTML templates with Option("missingkey=error").
func New() (*Renderer, error) {
	tmpls := make(map[string]*template.Template, len(pageTemplateNames))
	for _, name := range pageTemplateNames {
		t, err := template.New(name).Option("missingkey=error").ParseFS(templatesFS, "templates/_chrome.html", "templates/"+name)
		if err != nil {
			return nil, fmt.Errorf("parse template %s: %w", name, err)
		}
		tmpls[name] = t
	}
	return &Renderer{tmpls: tmpls}, nil
}

func (r *Renderer) exec(name string, data any) ([]byte, error) {
	t, ok := r.tmpls[name]
	if !ok {
		return nil, fmt.Errorf("unknown template %q", name)
	}
	var buf bytes.Buffer
	if err := t.ExecuteTemplate(&buf, name, data); err != nil {
		return nil, fmt.Errorf("render %s: %w", name, err)
	}
	return buf.Bytes(), nil
}

// StateFeedInfo summarizes live feed metadata for templates from StateConfig/Jurisdictions.
type StateFeedInfo struct {
	RegionName          string
	LiveFeedShort       string
	LiveFeedName        string
	LiveFeedURL         string
	LiveFeedDescription string
	AlertsHeading       string
	AlertsDescription   string
	AlertsImageAlt      string
	ZipsDataPath        string
	PrimaryFeeds        []FeedLink
	CommunityLinks      []FeedLink
	GuideLinks          []FeedLink
	ParksAndRoadLinks   []FeedLink
}

// BuildStateFeedInfo derives template copy and links from active state configs while keeping Texas parity.
func BuildStateFeedInfo(branding SiteBranding, activeStates []catalog.StateConfig) StateFeedInfo {
	info := StateFeedInfo{
		RegionName:          "Texas",
		LiveFeedShort:       "TxDOT",
		LiveFeedName:        "DriveTexas",
		LiveFeedURL:         "https://drivetexas.org",
		LiveFeedDescription: "TxDOT DriveTexas feed (drivetexas.org)",
		AlertsHeading:       branding.RegionShort + " Road Alerts & Closures",
		AlertsDescription:   "Live TxDOT DriveTexas road work, chip seal, and curated Hill Country county road closures on the Ride Atlas motorcycle map.",
		AlertsImageAlt:      "Central Texas motorcycle route map with road alert locations marked across the Hill Country",
		ZipsDataPath:        "/data/zips.json",
		PrimaryFeeds: []FeedLink{
			{Label: "TxDOT DriveTexas", URL: "https://drivetexas.org", Note: "Live state highway closures, construction, and chip seal notices"},
			{Label: "ATXFloods", URL: "https://www.atxfloods.com", Note: "Central Texas low-water crossings and flood closures"},
		},
		CommunityLinks: []FeedLink{
			{Label: "Two Wheeled Texans (TWTEX)", URL: "https://www.twtex.com/forums/", Note: "Long-running Texas motorcycle forum with ride reports, route threads, dual-sport discussions, and local road-condition updates."},
			{Label: "r/Austinmotorcycles", URL: "https://www.reddit.com/r/Austinmotorcycles/", Note: "Austin-area rider community on Reddit covering local roads, group rides, repair shops, and road-condition alerts."},
		},
		GuideLinks: []FeedLink{
			{Label: "Backcountry Discovery Routes — Texas Hill Country (BDR-X)", URL: "https://ridebdr.com/texashill/", Note: "Official BDR-X route page for dual-sport and adventure riding across the Texas Hill Country."},
			{Label: "Overland Trail Guides — Texas Hill Country Tour", URL: "https://www.overlandtrailguides.com/post/texas-hill-country-tour", Note: "Multi-day backroad and dirt-road guide through the Hill Country."},
			{Label: "Rider Magazine", URL: "https://ridermagazine.com/", Note: "Motorcycle touring stories and regional road guides, including Texas routes."},
		},
		ParksAndRoadLinks: []FeedLink{
			{Label: "DriveTexas (TxDOT)", URL: "https://drivetexas.org/", Note: "Official Texas Department of Transportation live map of highway closures, construction, and weather-related road conditions."},
			{Label: "Texas State Parks (TPWD)", URL: "https://tpwd.texas.gov/state-parks/", Note: "Official hours, day-pass reservations, and access notices for stops like Enchanted Rock, Lost Maples, Pedernales Falls, and Garner."},
		},
	}
	if len(activeStates) == 1 && !strings.EqualFold(activeStates[0].Code, "tx") {
		st := activeStates[0]
		info.RegionName = st.Name
		info.LiveFeedShort = st.Name + " DOT"
		info.LiveFeedName = st.Name + " road alerts"
		info.LiveFeedURL = "/alerts/"
		info.LiveFeedDescription = st.Name + " official transportation feeds"
		info.AlertsHeading = st.Name + " Road Alerts & Closures"
		info.AlertsDescription = fmt.Sprintf("Live highway alerts and curated county road closures for %s on %s.", st.Name, branding.SiteTitle)
		info.AlertsImageAlt = fmt.Sprintf("%s motorcycle route map with road alert locations marked", st.Name)
		info.ZipsDataPath = "/data/zips.json"
		info.PrimaryFeeds = nil
		info.CommunityLinks = nil
		info.GuideLinks = nil
		info.ParksAndRoadLinks = nil
		for _, j := range st.Jurisdictions {
			if j.Level == catalog.JurisdictionState || j.Level == catalog.JurisdictionRegional {
				for _, l := range j.Links {
					info.PrimaryFeeds = append(info.PrimaryFeeds, FeedLink{Label: l.Label, URL: l.URL, Note: j.Note})
					break
				}
			}
		}
		for _, l := range st.Links {
			fl := FeedLink{Label: l.Label, URL: l.URL}
			if l.Group == "parks" {
				info.ParksAndRoadLinks = append(info.ParksAndRoadLinks, fl)
			} else {
				info.CommunityLinks = append(info.CommunityLinks, fl)
			}
		}
	} else if len(activeStates) > 1 {
		names := make([]string, 0, len(activeStates))
		info.PrimaryFeeds = nil
		for _, st := range activeStates {
			names = append(names, st.Name)
			for _, j := range st.Jurisdictions {
				if j.Level == catalog.JurisdictionState && len(j.Links) > 0 {
					info.PrimaryFeeds = append(info.PrimaryFeeds, FeedLink{Label: j.Links[0].Label, URL: j.Links[0].URL, Note: j.Note})
				}
			}
		}
		info.RegionName = strings.Join(names, " & ")
		info.LiveFeedShort = "DOT"
		info.LiveFeedName = "state DOT feeds"
		info.LiveFeedDescription = "official state DOT feeds"
		info.ZipsDataPath = "/data/zips.json"
	}
	return info
}

func breadcrumbJSONLD(baseURL, siteTitle, sectionLabel, sectionPath, itemTitle, itemURL string) map[string]any {
	trimmed := strings.TrimRight(baseURL, "/")
	return map[string]any{
		"@type": "BreadcrumbList",
		"itemListElement": []map[string]any{
			{"@type": "ListItem", "position": 1, "name": siteTitle, "item": trimmed + "/"},
			{"@type": "ListItem", "position": 2, "name": sectionLabel, "item": trimmed + sectionPath},
			{"@type": "ListItem", "position": 3, "name": itemTitle, "item": itemURL},
		},
	}
}

func sectionBreadcrumbJSONLD(baseURL, siteTitle, label, pageURL string) map[string]any {
	trimmed := strings.TrimRight(baseURL, "/")
	return map[string]any{
		"@type": "BreadcrumbList",
		"itemListElement": []map[string]any{
			{"@type": "ListItem", "position": 1, "name": siteTitle, "item": trimmed + "/"},
			{"@type": "ListItem", "position": 2, "name": label, "item": pageURL},
		},
	}
}

func buildElevationChart(detail *catalog.ObjectDetail) *ElevationChartView {
	if detail.Elevation == nil || len(detail.Elevation.Profile) < 2 {
		return nil
	}
	elev := detail.Elevation
	const width, height, padX, padY = 480.0, 96.0, 4.0, 8.0
	usableW := width - 2*padX
	usableH := height - 2*padY
	maxDist := math.Max(elev.Profile[len(elev.Profile)-1].DistanceMi, 0.1)
	minE := float64(elev.MinFt)
	spanE := math.Max(float64(elev.MaxFt-elev.MinFt), 50.0)

	var line, area strings.Builder
	for i, pt := range elev.Profile {
		x := padX + (pt.DistanceMi/maxDist)*usableW
		y := padY + usableH - ((float64(pt.ElevationFt)-minE)/spanE)*usableH
		if i == 0 {
			_, _ = fmt.Fprintf(&line, "M%.1f,%.1f", x, y)
			_, _ = fmt.Fprintf(&area, "M%.1f,%.1f L%.1f,%.1f", x, height-padY, x, y)
		} else {
			_, _ = fmt.Fprintf(&line, " L%.1f,%.1f", x, y)
			_, _ = fmt.Fprintf(&area, " L%.1f,%.1f", x, y)
		}
	}
	_, _ = fmt.Fprintf(&area, " L%.1f,%.1f Z", padX+usableW, height-padY)
	col := "#2563eb"
	if detail.Color != nil && *detail.Color != "" {
		col = *detail.Color
	}
	return &ElevationChartView{
		LinePath:    line.String(),
		AreaPath:    area.String(),
		StrokeColor: col,
		EndMiLabel:  fmt.Sprintf("%.0f mi", maxDist),
	}
}

// RenderHome renders index.html.
func (r *Renderer) RenderHome(
	branding SiteBranding,
	feed StateFeedInfo,
	baseURL, ogImageURL, overviewImageURL, configJSON, mapHeadAssets string,
	routeCount, placeCount, activeAdvisoryCount int,
	featured []FeaturedRouteCard,
	highlights []PlaceTagHighlight,
	recentPosts []PostCardView,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{
				"@type":       "WebSite",
				"name":        branding.SiteTitle,
				"url":         canonical,
				"description": fmt.Sprintf("Curated motorcycle routes and stops across %s.", branding.RegionDescription),
			},
			{
				"@type": "Organization",
				"name":  branding.SiteTitle,
				"url":   canonical,
				"logo":  trimmed + "/icons/icon-512.png",
			},
		},
	})
	return r.exec("home.html", struct {
		Branding            SiteBranding
		Header              HeaderView
		SiteCSSURL          string
		CanonicalURL        string
		OGImageURL          string
		OGImageMIME         string
		OverviewImageURL    string
		ConfigJSON          template.JS
		JSONLD              template.JS
		MapHeadAssets       template.HTML
		RouteCount          int
		PlaceCount          int
		ActiveAdvisoryCount int
		AlertsFeedLabel     string
		FeaturedRoutes      []FeaturedRouteCard
		PlaceHighlights     []PlaceTagHighlight
		RecentPosts         []PostCardView
	}{
		Branding:            branding,
		Header:              HeaderView{Branding: branding},
		SiteCSSURL:          SiteCSSURL(),
		CanonicalURL:        canonical,
		OGImageURL:          ogImageURL,
		OGImageMIME:         OGImageMIME(ogImageURL),
		OverviewImageURL:    overviewImageURL,
		ConfigJSON:          template.JS(configJSON),
		JSONLD:              template.JS(ld),
		MapHeadAssets:       template.HTML(mapHeadAssets),
		RouteCount:          routeCount,
		PlaceCount:          placeCount,
		ActiveAdvisoryCount: activeAdvisoryCount,
		AlertsFeedLabel:     feed.LiveFeedShort,
		FeaturedRoutes:      featured,
		PlaceHighlights:     highlights,
		RecentPosts:         recentPosts,
	})
}

// RenderRootMap renders map/index.html.
func (r *Renderer) RenderRootMap(
	branding SiteBranding,
	feed StateFeedInfo,
	baseURL, headAssets, configJSON string,
	routes, roads, places []RootCatalogLink,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/map/"
	desc := fmt.Sprintf("Explore %s motorcycle routes, scenic stops, fuel gaps, cell dead zones, repair shops, and live %s road alerts on an interactive map.", branding.RegionDescription, feed.LiveFeedShort)
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{
				"@type":               "WebApplication",
				"name":                branding.SiteTitle + " Interactive Map",
				"applicationCategory": "MapsApplication",
				"url":                 canonical,
				"description":         desc,
			},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Map", canonical),
		},
	})
	return r.exec("root_map.html", struct {
		Branding     SiteBranding
		Description  string
		CanonicalURL string
		ConfigJSON   template.JS
		JSONLD       template.JS
		HeadAssets   template.HTML
		Routes       []RootCatalogLink
		Roads        []RootCatalogLink
		Places       []RootCatalogLink
	}{
		Branding:     branding,
		Description:  desc,
		CanonicalURL: canonical,
		ConfigJSON:   template.JS(configJSON),
		JSONLD:       template.JS(ld),
		HeadAssets:   template.HTML(headAssets),
		Routes:       routes,
		Roads:        roads,
		Places:       places,
	})
}

// RenderRoutesIndex renders routes/index.html or routes/page/{N}/index.html.
func (r *Renderer) RenderRoutesIndex(
	branding SiteBranding,
	baseURL, ogImageURL string,
	pageNum, totalPages, totalRouteCount int,
	routes []FeaturedRouteCard,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/routes/"
	if pageNum > 1 {
		canonical = fmt.Sprintf("%s/routes/page/%d/", trimmed, pageNum)
	}
	prevPath, nextPath := "", ""
	prevURL, nextURL := "", ""
	if pageNum == 2 {
		prevPath = "/routes/"
		prevURL = trimmed + prevPath
	} else if pageNum > 2 {
		prevPath = fmt.Sprintf("/routes/page/%d/", pageNum-1)
		prevURL = trimmed + prevPath
	}
	if pageNum < totalPages {
		nextPath = fmt.Sprintf("/routes/page/%d/", pageNum+1)
		nextURL = trimmed + nextPath
	}
	pageLinks := make([]PaginationLink, 0, totalPages)
	for p := 1; p <= totalPages; p++ {
		u := "/routes/"
		if p > 1 {
			u = fmt.Sprintf("/routes/page/%d/", p)
		}
		pageLinks = append(pageLinks, PaginationLink{Number: p, URL: u, IsCurrent: p == pageNum})
	}
	offset := (pageNum - 1) * RoutesPerPage
	items := make([]map[string]any, 0, len(routes))
	for i, rt := range routes {
		items = append(items, map[string]any{
			"@type":    "ListItem",
			"position": offset + i + 1,
			"name":     rt.Title,
			"url":      trimmed + rt.PageURL,
		})
	}
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{
				"@type":      "CollectionPage",
				"name":       branding.RegionShort + " Motorcycle Rides",
				"url":        canonical,
				"mainEntity": map[string]any{"@type": "ItemList", "itemListElement": items},
			},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Rides", canonical),
		},
	})
	return r.exec("routes_index.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		PrevURL      string
		NextURL      string
		PrevPath     string
		NextPath     string
		TotalPages   int
		PageLinks    []PaginationLink
		OGImageURL   string
		OGImageMIME  string
		JSONLD       template.JS
		RouteCount   int
		Routes       []FeaturedRouteCard
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding, ActiveNav: "routes"},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		PrevURL:      prevURL,
		NextURL:      nextURL,
		PrevPath:     prevPath,
		NextPath:     nextPath,
		TotalPages:   totalPages,
		PageLinks:    pageLinks,
		OGImageURL:   ogImageURL,
		OGImageMIME:  OGImageMIME(ogImageURL),
		JSONLD:       template.JS(ld),
		RouteCount:   totalRouteCount,
		Routes:       routes,
	})
}

// RenderRoutePage renders routes/{id}/index.html.
func (r *Renderer) RenderRoutePage(
	branding SiteBranding,
	baseURL string,
	detail *catalog.ObjectDetail,
	socialImageURL, previewImageURL string,
	stateGlossary []catalog.GlossaryEntry,
	moreRoutes []FeaturedRouteCard,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := fmt.Sprintf("%s/routes/%s/", trimmed, detail.Key.ID)
	attraction := map[string]any{
		"@type":               "TouristAttraction",
		"name":                detail.Title,
		"description":         detail.Summary,
		"url":                 canonical,
		"image":               socialImageURL,
		"touristType":         "Motorcyclists",
		"isAccessibleForFree": true,
		"areaServed":          branding.RegionShort,
		"provider":            map[string]any{"@type": "Organization", "name": branding.SiteTitle, "url": trimmed + "/"},
	}
	primaryRouteTag := catalog.PrimaryRouteTag(detail.Tags)
	routeTagLabel := catalog.RouteTagLabel(primaryRouteTag)
	if routeTagLabel != "" {
		attraction["additionalType"] = routeTagLabel
	}
	if detail.DistanceMi != nil {
		attraction["additionalProperty"] = map[string]any{
			"@type":    "PropertyValue",
			"name":     "Distance",
			"value":    *detail.DistanceMi,
			"unitText": "miles",
		}
	}
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			attraction,
			breadcrumbJSONLD(trimmed, branding.SiteTitle, "Routes", "/routes/", detail.Title, canonical),
		},
	})

	cat := routeTagLabel
	catColor := catalog.RouteTagColor(primaryRouteTag)
	var routeTags []TagLink
	for _, tid := range catalog.RouteCanonicalTags(detail.Tags) {
		routeTags = append(routeTags, TagLink{
			ID:    tid,
			Label: catalog.RouteTagLabel(tid),
			Color: catalog.RouteTagColor(tid),
			URL:   "/routes/?tag=" + tid,
		})
	}
	hasFirstNav, firstNavURL, firstNavLabel, showStart := false, "", "", false
	var extraNav []catalog.NavigationLink
	if len(detail.NavigationLinks) > 0 {
		hasFirstNav = true
		firstNavURL = detail.NavigationLinks[0].URL
		if detail.NavigationLinks[0].Mode == catalog.NavigationModeStart {
			firstNavLabel = "Directions to start"
			showStart = true
		} else {
			firstNavLabel = "Open in Google Maps"
		}
		if len(detail.NavigationLinks) > 1 {
			extraNav = detail.NavigationLinks[1:]
		}
	}

	routeTypeLabel := ""
	if detail.RouteType != nil {
		switch *detail.RouteType {
		case catalog.RouteTypeLoop:
			routeTypeLabel = "Loop"
		case catalog.RouteTypeCorridor:
			routeTypeLabel = "Corridor"
		}
	}
	wpJoined := ""
	if len(detail.Waypoints) > 0 {
		wpJoined = strings.Join(detail.Waypoints, " -> ")
	}
	curvSlug, curvLabel := "", ""
	if detail.Curviness != nil {
		curvSlug = detail.Curviness.Level.Slug()
		curvLabel = detail.Curviness.Level.Label()
	}

	fuelGapClass := ""
	var fuelViews []FuelStopView
	if detail.Fuel != nil {
		if detail.Fuel.MaxGapMi >= 90 {
			fuelGapClass = " is-danger"
		} else if detail.Fuel.MaxGapMi >= 60 {
			fuelGapClass = " is-warn"
		}
		for _, s := range detail.Fuel.Stops {
			v := FuelStopView{
				Name:         s.Name,
				Mile:         s.Mile,
				OffRouteMi:   s.OffRouteMi,
				ShowOffRoute: s.OffRouteMi >= 0.05,
				MapsURL:      s.MapsURL,
			}
			if s.Address != nil {
				v.Address = *s.Address
			}
			if s.Description != nil {
				v.Description = *s.Description
			}
			if s.Note != nil {
				v.Note = *s.Note
			}
			if s.OSMID != nil {
				v.OSMID = *s.OSMID
			}
			if s.PlaceURL != nil {
				v.PlaceURL = *s.PlaceURL
			}
			fuelViews = append(fuelViews, v)
		}
	}
	unpavedSummary := ""
	var unpavedViews []UnpavedSegView
	if detail.Surface != nil {
		if detail.Surface.UnpavedMi >= 0.1 {
			unpavedSummary = fmt.Sprintf("%.1f mi", detail.Surface.UnpavedMi)
		} else {
			unpavedSummary = "None mapped"
		}
		for _, seg := range detail.Surface.UnpavedSegments {
			rn := ""
			if seg.RoadName != nil {
				rn = *seg.RoadName
			}
			unpavedViews = append(unpavedViews, UnpavedSegView{
				StartMi: seg.StartMi, EndMi: seg.EndMi, LengthMi: seg.LengthMi, RoadName: rn, Surface: seg.Surface,
			})
		}
	}
	waterText := ""
	if detail.WaterCrossings != nil && detail.WaterCrossings.Count > 0 {
		parts := make([]string, 0, len(detail.WaterCrossings.Crossings))
		for _, c := range detail.WaterCrossings.Crossings {
			parts = append(parts, fmt.Sprintf("mi %.1f", c.Mile))
		}
		waterText = strings.Join(parts, ", ")
	}
	covSummary, covNote, showCovNote := "", "", false
	if detail.Coverage != nil {
		c := detail.Coverage
		if c.NoServiceMi >= 0.5 {
			covSummary = fmt.Sprintf("%.1f mi (%.1f%%)", c.NoServiceMi, c.NoServicePct)
			covNote = fmt.Sprintf("%.1f mi without 4G/5G (longest dead zone %.1f mi)", c.NoServiceMi, c.LongestDeadZoneMi)
			if c.WeakSignalMi >= 1.0 {
				covNote += fmt.Sprintf(", plus %.1f mi weak/single-carrier", c.WeakSignalMi)
			}
			covNote += "."
			showCovNote = true
		} else {
			covSummary = "Covered"
			if c.WeakSignalMi >= 1.0 {
				covNote = fmt.Sprintf("%.1f mi outdoor-only or single-carrier signal.", c.WeakSignalMi)
				showCovNote = true
			}
		}
	}
	if len(stateGlossary) == 0 {
		stateGlossary = []catalog.GlossaryEntry{
			{Term: "FM / RM / RR", Definition: "Texas road prefixes: Farm-to-Market (FM), Ranch-to-Market (RM), and Ranch Road (RR)."},
			{Term: "TxDOT", Definition: "Texas Department of Transportation, source of live state highway closure and roadwork alerts."},
		}
	}
	hasNote, visited, rec, visitedOn, noteHTML := extractAuthorNote(detail.AuthorNote)

	return r.exec("route.html", struct {
		Branding           SiteBranding
		Header             HeaderView
		SiteCSSURL         string
		Title              string
		PlainTitle         string
		Description        string
		CanonicalURL       string
		SocialImageURL     string
		PreviewImageURL    string
		OGImageMIME        string
		JSONLD             template.JS
		Detail             *catalog.ObjectDetail
		Category           string
		CategoryColor      string
		RouteTags          []TagLink
		HasFirstNav        bool
		FirstNavURL        string
		FirstNavLabel      string
		ShowStartExplainer bool
		ExtraNavLinks      []catalog.NavigationLink
		EstimatedRideTime  string
		RouteTypeLabel     string
		WaypointsJoined    string
		CurvinessSlug      string
		CurvinessLabel     string
		ElevationChart     *ElevationChartView
		FuelGapClass       string
		FuelStopViews      []FuelStopView
		UnpavedSummary     string
		UnpavedSegViews    []UnpavedSegView
		WaterCrossingsText string
		CoverageSummary    string
		CoverageNoteText   string
		ShowCoverageNote   bool
		StateGlossary      []catalog.GlossaryEntry
		HasAuthorNote      bool
		AuthorVisited      bool
		AuthorRec          string
		AuthorVisitedOn    string
		NoteHTML           template.HTML
		BodyHTML           template.HTML
		MoreRoutes         []FeaturedRouteCard
	}{
		Branding:           branding,
		Header:             HeaderView{Branding: branding, ActiveNav: "routes"},
		SiteCSSURL:         SiteCSSURL(),
		Title:              detail.Title,
		PlainTitle:         StripMarkdownInline(detail.Title),
		Description:        detail.Summary,
		CanonicalURL:       canonical,
		SocialImageURL:     socialImageURL,
		PreviewImageURL:    previewImageURL,
		OGImageMIME:        OGImageMIME(socialImageURL),
		JSONLD:             template.JS(ld),
		Detail:             detail,
		Category:           cat,
		CategoryColor:      catColor,
		RouteTags:          routeTags,
		HasFirstNav:        hasFirstNav,
		FirstNavURL:        firstNavURL,
		FirstNavLabel:      firstNavLabel,
		ShowStartExplainer: showStart,
		ExtraNavLinks:      extraNav,
		EstimatedRideTime:  FormatRideTime(detail.EstimatedRideTimeMin),
		RouteTypeLabel:     routeTypeLabel,
		WaypointsJoined:    wpJoined,
		CurvinessSlug:      curvSlug,
		CurvinessLabel:     curvLabel,
		ElevationChart:     buildElevationChart(detail),
		FuelGapClass:       fuelGapClass,
		FuelStopViews:      fuelViews,
		UnpavedSummary:     unpavedSummary,
		UnpavedSegViews:    unpavedViews,
		WaterCrossingsText: waterText,
		CoverageSummary:    covSummary,
		CoverageNoteText:   covNote,
		ShowCoverageNote:   showCovNote,
		StateGlossary:      stateGlossary,
		HasAuthorNote:      hasNote,
		AuthorVisited:      visited,
		AuthorRec:          rec,
		AuthorVisitedOn:    visitedOn,
		NoteHTML:           noteHTML,
		BodyHTML:           template.HTML(detail.BodyHTML),
		MoreRoutes:         moreRoutes,
	})
}

// RenderPlacesIndex renders places/index.html or places/page/{N}/index.html.
func (r *Renderer) RenderPlacesIndex(
	branding SiteBranding,
	baseURL string,
	pageNum, totalPages, totalPlaceCount int,
	places []PlaceDirectoryCard,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/places/"
	if pageNum > 1 {
		canonical = fmt.Sprintf("%s/places/page/%d/", trimmed, pageNum)
	}
	prevPath, nextPath := "", ""
	prevURL, nextURL := "", ""
	if pageNum == 2 {
		prevPath = "/places/"
		prevURL = trimmed + prevPath
	} else if pageNum > 2 {
		prevPath = fmt.Sprintf("/places/page/%d/", pageNum-1)
		prevURL = trimmed + prevPath
	}
	if pageNum < totalPages {
		nextPath = fmt.Sprintf("/places/page/%d/", pageNum+1)
		nextURL = trimmed + nextPath
	}
	pageLinks := make([]PaginationLink, 0, totalPages)
	for p := 1; p <= totalPages; p++ {
		u := "/places/"
		if p > 1 {
			u = fmt.Sprintf("/places/page/%d/", p)
		}
		pageLinks = append(pageLinks, PaginationLink{Number: p, URL: u, IsCurrent: p == pageNum})
	}
	offset := (pageNum - 1) * PlacesPerPage
	items := make([]map[string]any, 0, len(places))
	for i, pl := range places {
		items = append(items, map[string]any{
			"@type":    "ListItem",
			"position": offset + i + 1,
			"name":     pl.Title,
			"url":      trimmed + pl.PageURL,
		})
	}
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{
				"@type":      "CollectionPage",
				"name":       branding.RegionShort + " Stops & Places",
				"url":        canonical,
				"mainEntity": map[string]any{"@type": "ItemList", "itemListElement": items},
			},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Places", canonical),
		},
	})
	return r.exec("places_index.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		PrevURL      string
		NextURL      string
		PrevPath     string
		NextPath     string
		TotalPages   int
		PageLinks    []PaginationLink
		JSONLD       template.JS
		PlaceCount   int
		Places       []PlaceDirectoryCard
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding, ActiveNav: "places"},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		PrevURL:      prevURL,
		NextURL:      nextURL,
		PrevPath:     prevPath,
		NextPath:     nextPath,
		TotalPages:   totalPages,
		PageLinks:    pageLinks,
		JSONLD:       template.JS(ld),
		PlaceCount:   totalPlaceCount,
		Places:       places,
	})
}

// RenderPlacePage renders places/{id}/index.html.
func (r *Renderer) RenderPlacePage(
	branding SiteBranding,
	baseURL string,
	detail *catalog.ObjectDetail,
	stateName, stateCodeUpper string,
	socialImageURL, previewImageURL string,
	nearbyRoutes []PlaceRouteLink,
	nearbyPlaces []NearbyPlaceLink,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := fmt.Sprintf("%s/places/%s/", trimmed, detail.Key.ID)
	plainTitle := StripMarkdownInline(detail.Title)
	if stateName == "" {
		stateName = "Texas"
	}
	if stateCodeUpper == "" {
		stateCodeUpper = "TX"
	}

	attraction := map[string]any{
		"@type":       "TouristAttraction",
		"name":        plainTitle,
		"description": detail.Summary,
		"url":         canonical,
	}
	if socialImageURL != "" {
		attraction["image"] = socialImageURL
	}
	if detail.Coordinates != nil {
		attraction["geo"] = map[string]any{
			"@type":     "GeoCoordinates",
			"longitude": detail.Coordinates[0],
			"latitude":  detail.Coordinates[1],
		}
	}
	if detail.Address != nil && *detail.Address != "" {
		attraction["address"] = map[string]any{
			"@type":          "PostalAddress",
			"streetAddress":  *detail.Address,
			"addressRegion":  stateCodeUpper,
			"addressCountry": "US",
		}
	}
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			attraction,
			breadcrumbJSONLD(trimmed, branding.SiteTitle, "Stops", "/places/", plainTitle, canonical),
		},
	})

	catLabel := catalog.FormatPlaceTagLabels(detail.Tags)
	var placeTags []TagLink
	for _, tid := range catalog.PlaceCanonicalTags(detail.Tags) {
		placeTags = append(placeTags, TagLink{
			ID:    tid,
			Label: catalog.PlaceTagLabel(tid),
			Color: catalog.PlaceTagColor(tid),
			URL:   "/places/?tag=" + tid,
		})
	}
	firstNavURL := ""
	if len(detail.NavigationLinks) > 0 {
		firstNavURL = detail.NavigationLinks[0].URL
	}
	gmapsURL := ""
	if detail.Coordinates != nil {
		q := plainTitle + ", " + stateName
		if detail.Address != nil && strings.TrimSpace(*detail.Address) != "" {
			q = plainTitle + ", " + strings.TrimSpace(*detail.Address)
		}
		gmapsURL = "https://www.google.com/maps/search/?api=1&query=" + url.QueryEscape(q)
	}
	var hero *HeroPhotoView
	if len(detail.Photos) > 0 && len(detail.Photos[0].Variants) > 0 {
		ph := detail.Photos[0]
		v := ph.Variants[len(ph.Variants)-1]
		hero = &HeroPhotoView{URL: v.URL, Alt: ph.Alt, Width: v.Width, Height: v.Height, Credit: ph.Credit, Rights: ph.Rights}
	}
	hasMeta := detail.Address != nil || detail.Hours != nil || detail.Phone != nil || detail.Website != nil
	hasNote, visited, rec, visitedOn, noteHTML := extractAuthorNote(detail.AuthorNote)

	return r.exec("place.html", struct {
		Branding            SiteBranding
		Header              HeaderView
		SiteCSSURL          string
		Title               string
		Description         string
		CanonicalURL        string
		SocialImageURL      string
		PreviewImageURL     string
		OGImageMIME         string
		JSONLD              template.JS
		Detail              *catalog.ObjectDetail
		CategoryLabel       string
		PlaceTags           []TagLink
		FirstNavURL         string
		GoogleMapsSearchURL string
		HeroPhoto           *HeroPhotoView
		HasMeta             bool
		HasAuthorNote       bool
		AuthorVisited       bool
		AuthorRec           string
		AuthorVisitedOn     string
		NoteHTML            template.HTML
		BodyHTML            template.HTML
		NearbyRoutes        []PlaceRouteLink
		NearbyPlaces        []NearbyPlaceLink
	}{
		Branding:            branding,
		Header:              HeaderView{Branding: branding, ActiveNav: "places"},
		SiteCSSURL:          SiteCSSURL(),
		Title:               plainTitle,
		Description:         detail.Summary,
		CanonicalURL:        canonical,
		SocialImageURL:      socialImageURL,
		PreviewImageURL:     previewImageURL,
		OGImageMIME:         OGImageMIME(socialImageURL),
		JSONLD:              template.JS(ld),
		Detail:              detail,
		CategoryLabel:       catLabel,
		PlaceTags:           placeTags,
		FirstNavURL:         firstNavURL,
		GoogleMapsSearchURL: gmapsURL,
		HeroPhoto:           hero,
		HasMeta:             hasMeta,
		HasAuthorNote:       hasNote,
		AuthorVisited:       visited,
		AuthorRec:           rec,
		AuthorVisitedOn:     visitedOn,
		NoteHTML:            noteHTML,
		BodyHTML:            template.HTML(detail.BodyHTML),
		NearbyRoutes:        nearbyRoutes,
		NearbyPlaces:        nearbyPlaces,
	})
}

// RenderRoadPage renders roads/{id}/index.html.
func (r *Renderer) RenderRoadPage(branding SiteBranding, baseURL string, detail *catalog.ObjectDetail) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := fmt.Sprintf("%s/roads/%s/", trimmed, detail.Key.ID)
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "Place", "name": detail.Title, "description": detail.Summary, "url": canonical},
			breadcrumbJSONLD(trimmed, branding.SiteTitle, "Roads", "/map/", detail.Title, canonical),
		},
	})
	return r.exec("road.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		Title        string
		Description  string
		CanonicalURL string
		JSONLD       template.JS
		Detail       *catalog.ObjectDetail
		BodyHTML     template.HTML
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding},
		SiteCSSURL:   SiteCSSURL(),
		Title:        detail.Title,
		Description:  detail.Summary,
		CanonicalURL: canonical,
		JSONLD:       template.JS(ld),
		Detail:       detail,
		BodyHTML:     template.HTML(detail.BodyHTML),
	})
}

// RenderAlertsPage renders alerts/index.html.
func (r *Renderer) RenderAlertsPage(
	branding SiteBranding,
	feed StateFeedInfo,
	baseURL, socialImageURL, previewImageURL string,
	advisories []catalog.ResolvedRoadAdvisory,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/alerts/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "WebPage", "name": feed.AlertsHeading, "url": canonical, "description": feed.AlertsDescription},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Road Alerts", canonical),
		},
	})
	return r.exec("alerts.html", struct {
		Branding        SiteBranding
		Header          HeaderView
		SiteCSSURL      string
		Title           string
		Heading         string
		Description     string
		CanonicalURL    string
		SocialImageURL  string
		PreviewImageURL string
		OGImageMIME     string
		ImageAlt        string
		JSONLD          template.JS
		LiveFeedShort   string
		LiveFeedName    string
		LiveFeedURL     string
		PrimaryFeeds    []FeedLink
		Advisories      []catalog.ResolvedRoadAdvisory
	}{
		Branding:        branding,
		Header:          HeaderView{Branding: branding, ActiveNav: "alerts"},
		SiteCSSURL:      SiteCSSURL(),
		Title:           feed.AlertsHeading,
		Heading:         feed.AlertsHeading,
		Description:     feed.AlertsDescription,
		CanonicalURL:    canonical,
		SocialImageURL:  socialImageURL,
		PreviewImageURL: previewImageURL,
		OGImageMIME:     OGImageMIME(socialImageURL),
		ImageAlt:        feed.AlertsImageAlt,
		JSONLD:          template.JS(ld),
		LiveFeedShort:   feed.LiveFeedShort,
		LiveFeedName:    feed.LiveFeedName,
		LiveFeedURL:     feed.LiveFeedURL,
		PrimaryFeeds:    feed.PrimaryFeeds,
		Advisories:      advisories,
	})
}

// RenderBlogIndex renders blog/index.html.
func (r *Renderer) RenderBlogIndex(branding SiteBranding, baseURL string, posts []PostCardView) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/blog/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "Blog", "name": branding.SiteTitle + " Blog", "url": canonical, "description": fmt.Sprintf("Announcements, road notices, and ride stories for %s motorcyclists.", branding.RegionShort)},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Blog", canonical),
		},
	})
	return r.exec("blog_index.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		JSONLD       template.JS
		Posts        []PostCardView
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding, ActiveNav: "blog"},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		JSONLD:       template.JS(ld),
		Posts:        posts,
	})
}

// RenderBlogPost renders blog/{id}/index.html.
func (r *Renderer) RenderBlogPost(
	branding SiteBranding,
	baseURL string,
	post catalog.BlogPost,
	bodyHTML, author, coverImageURL string,
	coverPhoto *CoverPhotoView,
	relRoutes []BlogRelatedRoute,
	relPlaces []BlogRelatedPlace,
) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := fmt.Sprintf("%s/blog/%s/", trimmed, post.ID)
	ldObj := map[string]any{
		"@type":            "BlogPosting",
		"headline":         post.Title,
		"description":      post.Summary,
		"datePublished":    post.PublishedOn,
		"author":           map[string]any{"@type": "Person", "name": author},
		"publisher":        map[string]any{"@type": "Organization", "name": branding.SiteTitle, "url": trimmed + "/"},
		"mainEntityOfPage": canonical,
	}
	if coverImageURL != "" {
		ldObj["image"] = coverImageURL
	}
	if post.UpdatedOn != nil && *post.UpdatedOn != "" {
		ldObj["dateModified"] = *post.UpdatedOn
	}
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph":   []map[string]any{ldObj, breadcrumbJSONLD(trimmed, branding.SiteTitle, "Blog", "/blog/", post.Title, canonical)},
	})
	updatedHuman := ""
	if post.UpdatedOn != nil && *post.UpdatedOn != "" {
		updatedHuman = FormatHumanDate(*post.UpdatedOn)
	}
	return r.exec("blog_post.html", struct {
		Branding       SiteBranding
		Header         HeaderView
		SiteCSSURL     string
		PostID         string
		Title          string
		Description    string
		Author         string
		ReadingTimeMin uint32
		CanonicalURL   string
		CoverImageURL  string
		OGImageMIME    string
		JSONLD         template.JS
		KindLabel      string
		IsAnnouncement bool
		Draft          bool
		PublishedOn    string
		PublishedHuman string
		UpdatedHuman   string
		CoverPhoto     *CoverPhotoView
		BodyHTML       template.HTML
		RelatedRoutes  []BlogRelatedRoute
		RelatedPlaces  []BlogRelatedPlace
	}{
		Branding:       branding,
		Header:         HeaderView{Branding: branding, ActiveNav: "blog"},
		SiteCSSURL:     SiteCSSURL(),
		PostID:         post.ID,
		Title:          post.Title,
		Description:    post.Summary,
		Author:         author,
		ReadingTimeMin: ComputeReadingTimeMin(post.BodyMarkdown),
		CanonicalURL:   canonical,
		CoverImageURL:  coverImageURL,
		OGImageMIME:    OGImageMIME(coverImageURL),
		JSONLD:         template.JS(ld),
		KindLabel:      post.Kind.Label(),
		IsAnnouncement: post.Kind == catalog.PostKindAnnouncement,
		Draft:          post.Draft,
		PublishedOn:    post.PublishedOn,
		PublishedHuman: FormatHumanDate(post.PublishedOn),
		UpdatedHuman:   updatedHuman,
		CoverPhoto:     coverPhoto,
		BodyHTML:       template.HTML(bodyHTML),
		RelatedRoutes:  relRoutes,
		RelatedPlaces:  relPlaces,
	})
}

// RenderAbout renders about/index.html.
func (r *Renderer) RenderAbout(branding SiteBranding, feed StateFeedInfo, baseURL string) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/about/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "AboutPage", "name": "About " + branding.SiteTitle, "url": canonical},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "About", canonical),
		},
	})
	return r.exec("about.html", struct {
		Branding            SiteBranding
		Header              HeaderView
		SiteCSSURL          string
		CanonicalURL        string
		JSONLD              template.JS
		LiveFeedShort       string
		LiveFeedDescription string
	}{
		Branding:            branding,
		Header:              HeaderView{Branding: branding},
		SiteCSSURL:          SiteCSSURL(),
		CanonicalURL:        canonical,
		JSONLD:              template.JS(ld),
		LiveFeedShort:       feed.LiveFeedShort,
		LiveFeedDescription: feed.LiveFeedDescription,
	})
}

// RenderSources renders sources/index.html.
func (r *Renderer) RenderSources(branding SiteBranding, feed StateFeedInfo, baseURL string) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/sources/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "WebPage", "name": "Data Sources & Attribution", "url": canonical},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Data Sources", canonical),
		},
	})
	return r.exec("sources.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		JSONLD       template.JS
		PrimaryFeeds []FeedLink
		ZipsDataPath string
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		JSONLD:       template.JS(ld),
		PrimaryFeeds: feed.PrimaryFeeds,
		ZipsDataPath: feed.ZipsDataPath,
	})
}

// RenderHowToUseGPX renders how-to-use-gpx/index.html.
func (r *Renderer) RenderHowToUseGPX(branding SiteBranding, feed StateFeedInfo, baseURL string) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/how-to-use-gpx/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "HowTo", "name": "How to Use GPX Files", "url": canonical},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "How to use GPX", canonical),
		},
	})
	return r.exec("how_to_use_gpx.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		JSONLD       template.JS
		RegionName   string
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		JSONLD:       template.JS(ld),
		RegionName:   feed.RegionName,
	})
}

// RenderLinks renders links/index.html.
func (r *Renderer) RenderLinks(branding SiteBranding, feed StateFeedInfo, baseURL string) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/links/"
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "CollectionPage", "name": "Rider Links", "url": canonical, "description": fmt.Sprintf("Curated links to motorcycle route planners, %s riding forums, blogs, and official road and park guides.", feed.RegionName)},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Rider Links", canonical),
		},
	})
	return r.exec("links.html", struct {
		Branding          SiteBranding
		Header            HeaderView
		SiteCSSURL        string
		CanonicalURL      string
		JSONLD            template.JS
		RegionName        string
		CommunityLinks    []FeedLink
		GuideLinks        []FeedLink
		ParksAndRoadLinks []FeedLink
	}{
		Branding:          branding,
		Header:            HeaderView{Branding: branding, ActiveNav: "links"},
		SiteCSSURL:        SiteCSSURL(),
		CanonicalURL:      canonical,
		JSONLD:            template.JS(ld),
		RegionName:        feed.RegionName,
		CommunityLinks:    feed.CommunityLinks,
		GuideLinks:        feed.GuideLinks,
		ParksAndRoadLinks: feed.ParksAndRoadLinks,
	})
}

// RenderPrivacy renders privacy/index.html.
func (r *Renderer) RenderPrivacy(branding SiteBranding, baseURL string) ([]byte, error) {
	trimmed := strings.TrimRight(baseURL, "/")
	canonical := trimmed + "/privacy/"
	desc := fmt.Sprintf("Privacy policy and analytics opt-out settings for %s.", branding.SiteTitle)
	ld := SerializeJSONLD(map[string]any{
		"@context": "https://schema.org",
		"@graph": []map[string]any{
			{"@type": "WebPage", "name": "Privacy Policy", "url": canonical, "description": desc},
			sectionBreadcrumbJSONLD(trimmed, branding.SiteTitle, "Privacy Policy", canonical),
		},
	})
	return r.exec("privacy.html", struct {
		Branding      SiteBranding
		Header        HeaderView
		SiteCSSURL    string
		Title         string
		Description   string
		CanonicalURL  string
		ProductionURL string
		JSONLD        template.JS
	}{
		Branding:      branding,
		Header:        HeaderView{Branding: branding},
		SiteCSSURL:    SiteCSSURL(),
		Title:         "Privacy Policy",
		Description:   desc,
		CanonicalURL:  canonical,
		ProductionURL: trimmed,
		JSONLD:        template.JS(ld),
	})
}

// RenderBookmarks renders bookmarks/index.html.
func (r *Renderer) RenderBookmarks(branding SiteBranding, baseURL, thumbsJSON string) ([]byte, error) {
	canonical := strings.TrimRight(baseURL, "/") + "/bookmarks/"
	return r.exec("bookmarks.html", struct {
		Branding     SiteBranding
		Header       HeaderView
		SiteCSSURL   string
		CanonicalURL string
		ThumbsJSON   template.JS
	}{
		Branding:     branding,
		Header:       HeaderView{Branding: branding},
		SiteCSSURL:   SiteCSSURL(),
		CanonicalURL: canonical,
		ThumbsJSON:   template.JS(thumbsJSON),
	})
}

// RenderNotFound renders 404.html.
func (r *Renderer) RenderNotFound(branding SiteBranding) ([]byte, error) {
	return r.exec("404.html", struct {
		Branding   SiteBranding
		Header     HeaderView
		SiteCSSURL string
	}{
		Branding:   branding,
		Header:     HeaderView{Branding: branding},
		SiteCSSURL: SiteCSSURL(),
	})
}

func extractAuthorNote(note *catalog.AuthorNote) (has, visited bool, rec, visitedOn string, noteHTML template.HTML) {
	if note == nil {
		return false, false, "", "", ""
	}
	has = true
	visited = note.VisitStatus == catalog.VisitStatusVisited
	if note.Recommendation != nil {
		rec = string(*note.Recommendation)
	}
	if note.VisitedOn != nil {
		visitedOn = *note.VisitedOn
	}
	noteHTML = template.HTML(Markdown(note.Text))
	return
}

// RelatedRoutes ranks related routes for route pages (Phase 1):
// same state -> same region -> same surface tag -> geographic proximity -> lowercase title -> ID.
func RelatedRoutes(target *catalog.Object, allObjects []catalog.Object, limit int) []catalog.Object {
	if target == nil || limit <= 0 {
		return nil
	}
	targetState := target.PrimaryState()
	targetTag := catalog.PrimaryRouteTag(target.Tags)
	targetCenter := geometryCenter(target.Geometry)

	type candidate struct {
		obj       catalog.Object
		sameState bool
		sameReg   bool
		sameCat   bool
		distDegSq float64
	}
	var cands []candidate
	for _, obj := range allObjects {
		if obj.Key.Kind != catalog.ObjectKindRoute || obj.Key.ID == target.Key.ID || obj.Route == nil {
			continue
		}
		c := geometryCenter(obj.Geometry)
		dx, dy := c[0]-targetCenter[0], c[1]-targetCenter[1]
		cands = append(cands, candidate{
			obj:       obj,
			sameState: obj.PrimaryState() == targetState,
			sameReg:   target.Region != "" && obj.Region == target.Region,
			sameCat:   targetTag != "" && catalog.PrimaryRouteTag(obj.Tags) == targetTag,
			distDegSq: dx*dx + dy*dy,
		})
	}
	slices.SortFunc(cands, func(a, b candidate) int {
		if a.sameState != b.sameState {
			if a.sameState {
				return -1
			}
			return 1
		}
		if a.sameReg != b.sameReg {
			if a.sameReg {
				return -1
			}
			return 1
		}
		if a.sameCat != b.sameCat {
			if a.sameCat {
				return -1
			}
			return 1
		}
		if math.Abs(a.distDegSq-b.distDegSq) > 1e-6 {
			if a.distDegSq < b.distDegSq {
				return -1
			}
			return 1
		}
		if c := strings.Compare(strings.ToLower(a.obj.Title), strings.ToLower(b.obj.Title)); c != 0 {
			return c
		}
		return strings.Compare(a.obj.Key.ID, b.obj.Key.ID)
	})
	if len(cands) > limit {
		cands = cands[:limit]
	}
	out := make([]catalog.Object, len(cands))
	for i, c := range cands {
		out[i] = c.obj
	}
	return out
}

func geometryCenter(coords []catalog.Coordinate) [2]float64 {
	if len(coords) == 0 {
		return [2]float64{}
	}
	var sx, sy float64
	for _, c := range coords {
		sx += c[0]
		sy += c[1]
	}
	n := float64(len(coords))
	return [2]float64{sx / n, sy / n}
}
