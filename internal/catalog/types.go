// Package catalog defines Ride Atlas domain models, loaders, and validators.
package catalog

import (
	"fmt"
	"strings"
)

type Bounds [4]float64
type Coordinate [2]float64

type ObjectKind string

const (
	ObjectKindRoute ObjectKind = "route"
	ObjectKindRoad  ObjectKind = "road"
	ObjectKindPlace ObjectKind = "place"
)

type ObjectKey struct {
	Kind ObjectKind `json:"kind"`
	ID   string     `json:"id"`
}

func (k ObjectKey) String() string {
	return string(k.Kind) + ":" + k.ID
}

type Direction string

const (
	DirectionForward Direction = "forward"
	DirectionReverse Direction = "reverse"
)

type EdgeID struct {
	WayID        int64     `json:"way_id"`
	SegmentIndex uint32    `json:"segment_index"`
	Direction    Direction `json:"direction"`
}

type Severity string

const (
	SeverityError   Severity = "error"
	SeverityWarning Severity = "warning"
	SeverityReview  Severity = "review"
)

type Diagnostic struct {
	Code            string     `json:"code"`
	Severity        Severity   `json:"severity"`
	Key             *ObjectKey `json:"key"`
	File            string     `json:"file"`
	JSONPointer     *string    `json:"json_pointer"`
	CoordinateRange *[2]int    `json:"coordinate_range"`
	EdgeID          *EdgeID    `json:"edge_id"`
	Message         string     `json:"message"`
}

type Source struct {
	Title      string `json:"title"`
	URL        string `json:"url"`
	AccessedOn string `json:"accessed_on"`
}

type Photo struct {
	Path   string `json:"path"`
	Alt    string `json:"alt"`
	Credit string `json:"credit"`
	Rights string `json:"rights"`
}

type VisitStatus string

const (
	VisitStatusPlanned VisitStatus = "planned"
	VisitStatusVisited VisitStatus = "visited"
)

type Recommendation string

const (
	RecommendationRecommend      Recommendation = "recommend"
	RecommendationMixed          Recommendation = "mixed"
	RecommendationNotRecommended Recommendation = "not_recommended"
)

type AuthorNote struct {
	VisitStatus    VisitStatus     `json:"visit_status"`
	VisitedOn      *string         `json:"visited_on,omitempty"`
	Recommendation *Recommendation `json:"recommendation,omitempty"`
	Text           string          `json:"text"`
	UpdatedOn      string          `json:"updated_on"`
}

type PlaceCategory string

const (
	PlaceCategoryViewpoint PlaceCategory = "viewpoint"
	PlaceCategoryFood      PlaceCategory = "food"
	PlaceCategoryLandmark  PlaceCategory = "landmark"
	PlaceCategoryStop      PlaceCategory = "stop"
	PlaceCategoryNature    PlaceCategory = "nature"
	PlaceCategoryHistory   PlaceCategory = "history"
	PlaceCategoryFilm      PlaceCategory = "film"
	PlaceCategoryOther     PlaceCategory = "other"
)

type RouteType string

const (
	RouteTypeLoop     RouteType = "loop"
	RouteTypeCorridor RouteType = "corridor"
)

type CurvinessLevel string

const (
	CurvinessCruising  CurvinessLevel = "cruising"
	CurvinessFlowing   CurvinessLevel = "flowing"
	CurvinessTwisty    CurvinessLevel = "twisty"
	CurvinessTechnical CurvinessLevel = "technical"
)

func (c CurvinessLevel) Label() string {
	switch c {
	case CurvinessCruising:
		return "Cruising"
	case CurvinessFlowing:
		return "Flowing"
	case CurvinessTwisty:
		return "Twisty"
	case CurvinessTechnical:
		return "Technical"
	default:
		return string(c)
	}
}

func (c CurvinessLevel) Slug() string {
	return string(c)
}

type RouteCurviness struct {
	TotalTurns          uint32         `json:"total_turns"`
	TurnsPerMile        float64        `json:"turns_per_mile"`
	Sweepers            uint32         `json:"sweepers"`
	MediumTurns         uint32         `json:"medium_turns"`
	TightTurns          uint32         `json:"tight_turns"`
	Hairpins            uint32         `json:"hairpins"`
	TwistyPct           float64        `json:"twisty_pct"`
	LongestStraightMi   float64        `json:"longest_straight_mi"`
	Peak5MiTurnsPerMile float64        `json:"peak_5mi_turns_per_mile"`
	Score               float64        `json:"score"`
	Level               CurvinessLevel `json:"level"`
}

type ElevationSample struct {
	DistanceMi  float64 `json:"distance_mi"`
	ElevationFt int32   `json:"elevation_ft"`
}

type RouteElevationSummary struct {
	GainFt        uint32  `json:"gain_ft"`
	GainPerMileFt float64 `json:"gain_per_mile_ft"`
	MinFt         int32   `json:"min_ft"`
	MaxFt         int32   `json:"max_ft"`
	MaxGradePct   float64 `json:"max_grade_pct"`
}

type RouteElevation struct {
	GainFt        uint32            `json:"gain_ft"`
	LossFt        uint32            `json:"loss_ft"`
	GainPerMileFt float64           `json:"gain_per_mile_ft"`
	MinFt         int32             `json:"min_ft"`
	MaxFt         int32             `json:"max_ft"`
	ReliefFt      uint32            `json:"relief_ft"`
	MaxGradePct   float64           `json:"max_grade_pct"`
	Profile       []ElevationSample `json:"profile"`
	Source        string            `json:"source"`
	UpdatedOn     string            `json:"updated_on"`
}

func (e RouteElevation) Summary() RouteElevationSummary {
	return RouteElevationSummary{
		GainFt:        e.GainFt,
		GainPerMileFt: e.GainPerMileFt,
		MinFt:         e.MinFt,
		MaxFt:         e.MaxFt,
		MaxGradePct:   e.MaxGradePct,
	}
}

type FuelStop struct {
	OSMID       *string    `json:"osm_id,omitempty"`
	Name        string     `json:"name"`
	Brand       *string    `json:"brand,omitempty"`
	Address     *string    `json:"address,omitempty"`
	Coordinates Coordinate `json:"coordinates"`
	Mile        float64    `json:"mile"`
	OffRouteMi  float64    `json:"off_route_mi"`
	Description *string    `json:"description,omitempty"`
	Note        *string    `json:"note,omitempty"`
	PlaceURL    *string    `json:"place_url,omitempty"`
	MapsURL     string     `json:"maps_url"`
	Source      string     `json:"source"`
}

type RouteFuel struct {
	StopCount     uint32     `json:"stop_count"`
	MaxGapMi      float64    `json:"max_gap_mi"`
	MaxGapStartMi float64    `json:"max_gap_start_mi"`
	MaxGapEndMi   float64    `json:"max_gap_end_mi"`
	Stops         []FuelStop `json:"stops"`
	Source        string     `json:"source"`
	UpdatedOn     string     `json:"updated_on"`
}

type UnpavedSegment struct {
	StartMi  float64 `json:"start_mi"`
	EndMi    float64 `json:"end_mi"`
	LengthMi float64 `json:"length_mi"`
	Surface  string  `json:"surface"`
	RoadName *string `json:"road_name,omitempty"`
}

type RouteSurface struct {
	UnpavedMi       float64          `json:"unpaved_mi"`
	UnpavedPct      float64          `json:"unpaved_pct"`
	UnpavedSegments []UnpavedSegment `json:"unpaved_segments"`
	Source          string           `json:"source"`
	UpdatedOn       string           `json:"updated_on"`
}

type WaterCrossing struct {
	OSMID       *string    `json:"osm_id,omitempty"`
	Coordinates Coordinate `json:"coordinates"`
	Mile        float64    `json:"mile"`
	Name        *string    `json:"name,omitempty"`
	Note        *string    `json:"note,omitempty"`
	Source      string     `json:"source"`
}

type RouteWaterCrossings struct {
	Count     uint32          `json:"count"`
	Crossings []WaterCrossing `json:"crossings"`
	Source    string          `json:"source"`
	UpdatedOn string          `json:"updated_on"`
}

type DeadZoneSegment struct {
	StartMi     float64      `json:"start_mi"`
	EndMi       float64      `json:"end_mi"`
	LengthMi    float64      `json:"length_mi"`
	Severity    string       `json:"severity"`
	Coordinates []Coordinate `json:"coordinates"`
}

type RouteCoverage struct {
	NoServiceMi       float64           `json:"no_service_mi"`
	NoServicePct      float64           `json:"no_service_pct"`
	LongestDeadZoneMi float64           `json:"longest_dead_zone_mi"`
	WeakSignalMi      float64           `json:"weak_signal_mi"`
	DeadZones         []DeadZoneSegment `json:"dead_zones"`
	Source            string            `json:"source"`
	SourceURL         string            `json:"source_url"`
	UpdatedOn         string            `json:"updated_on"`
}

type RouteSafetySummary struct {
	MaxFuelGapMi          *float64 `json:"max_fuel_gap_mi,omitempty"`
	FuelStopCount         *uint32  `json:"fuel_stop_count,omitempty"`
	UnpavedMi             *float64 `json:"unpaved_mi,omitempty"`
	LowWaterCrossingCount *uint32  `json:"low_water_crossing_count,omitempty"`
	NoServiceMi           *float64 `json:"no_service_mi,omitempty"`
	LongestDeadZoneMi     *float64 `json:"longest_dead_zone_mi,omitempty"`
}

type Surface string

const (
	SurfacePaved Surface = "paved"
)

type RouteSurfaceKind string

const (
	RouteSurfacePaved RouteSurfaceKind = "paved"
	RouteSurfaceDirt  RouteSurfaceKind = "dirt"
)

type NavigationJunction struct {
	NodeID      int64       `json:"node_id"`
	Label       string      `json:"label"`
	Coordinates *Coordinate `json:"coordinates,omitempty"`
}

type AuthoredStop struct {
	PlaceID string  `json:"place_id"`
	Note    *string `json:"note,omitempty"`
}

// RouteSeason holds optional seasonal guidance (e.g. mountain pass winter closures).
type RouteSeason struct {
	BestMonths    []uint8 `json:"best_months,omitempty"`
	WinterClosure bool    `json:"winter_closure,omitempty"`
	Note          *string `json:"note,omitempty"`
}

type AuthoredPlace struct {
	SchemaVersion  uint32        `json:"schema_version"`
	ID             string        `json:"id"`
	Title          string        `json:"title"`
	Summary        string        `json:"summary"`
	BodyMarkdown   string        `json:"body_markdown"`
	Tags           []string      `json:"tags"`
	Sources        []Source      `json:"sources"`
	Photos         []Photo       `json:"photos"`
	Related        []ObjectKey   `json:"related"`
	UpdatedOn      *string       `json:"updated_on"`
	AuthorNote     *AuthorNote   `json:"author_note"`
	PlaceCategory  PlaceCategory `json:"place_category"`
	Coordinates    Coordinate    `json:"coordinates"`
	Address        *string       `json:"address"`
	GooglePlaceID  *string       `json:"google_place_id"`
	PhotosURL      *string       `json:"photos_url"`
	Hours          *string       `json:"hours"`
	Phone          *string       `json:"phone"`
	Website        *string       `json:"website"`
	State          string        `json:"state,omitempty"`
	County         string        `json:"county,omitempty"`
	JurisdictionID string        `json:"jurisdiction_id,omitempty"`
}

type AuthoredRoad struct {
	SchemaVersion   uint32      `json:"schema_version"`
	ID              string      `json:"id"`
	Title           string      `json:"title"`
	Summary         string      `json:"summary"`
	BodyMarkdown    string      `json:"body_markdown"`
	Tags            []string    `json:"tags"`
	Sources         []Source    `json:"sources"`
	Photos          []Photo     `json:"photos"`
	Related         []ObjectKey `json:"related"`
	UpdatedOn       *string     `json:"updated_on"`
	AuthorNote      *AuthorNote `json:"author_note"`
	GeometryPath    string      `json:"geometry_path"`
	Surface         Surface     `json:"surface"`
	SurfaceEvidence []Source    `json:"surface_evidence"`
	States          []string    `json:"states,omitempty"`
}

type AuthoredRoute struct {
	SchemaVersion       uint32               `json:"schema_version"`
	ID                  string               `json:"id"`
	Title               string               `json:"title"`
	Summary             string               `json:"summary"`
	BodyMarkdown        string               `json:"body_markdown"`
	Tags                []string             `json:"tags"`
	Sources             []Source             `json:"sources"`
	Photos              []Photo              `json:"photos"`
	Related             []ObjectKey          `json:"related"`
	UpdatedOn           *string              `json:"updated_on"`
	AuthorNote          *AuthorNote          `json:"author_note"`
	Category            string               `json:"category"`
	Color               string               `json:"color"`
	DistanceMi          float64              `json:"distance_mi"`
	Waypoints           []string             `json:"waypoints"`
	Via                 string               `json:"via"`
	GeometryPath        string               `json:"geometry_path"`
	RouteType           RouteType            `json:"route_type"`
	Surface             *RouteSurfaceKind    `json:"surface"`
	NavigationJunctions []NavigationJunction `json:"navigation_junctions"`
	Stops               []AuthoredStop       `json:"stops"`
	States              []string             `json:"states,omitempty"`
	Region              string               `json:"region,omitempty"`
	Season              *RouteSeason         `json:"season,omitempty"`
}

type Collection struct {
	Objects []Object
}

type RoutePayload struct {
	Category            string
	Color               string
	DistanceMi          float64
	Waypoints           []string
	Via                 string
	GeometryPath        string
	RouteType           RouteType
	Surface             *RouteSurfaceKind
	NavigationJunctions []NavigationJunction
	Stops               []AuthoredStop
	States              []string
	Region              string
	Season              *RouteSeason
}

type RoadPayload struct {
	GeometryPath    string
	Surface         Surface
	SurfaceEvidence []Source
	States          []string
}

type PlacePayload struct {
	PlaceCategory  PlaceCategory
	Coordinates    Coordinate
	Address        *string
	GooglePlaceID  *string
	PhotosURL      *string
	Hours          *string
	Phone          *string
	Website        *string
	State          string
	County         string
	JurisdictionID string
}

type Object struct {
	SchemaVersion uint32
	SourcePath    string
	Key           ObjectKey
	Title         string
	Summary       string
	BodyMarkdown  string
	Tags          []string
	Sources       []Source
	Photos        []Photo
	Related       []ObjectKey
	UpdatedOn     *string
	AuthorNote    *AuthorNote
	States        []string
	State         string
	Region        string
	Season        *RouteSeason
	Route         *RoutePayload
	Road          *RoadPayload
	Place         *PlacePayload
	Geometry      []Coordinate
}

// PrimaryState returns the owning state code for the object (first element of States or State).
func (o *Object) PrimaryState() string {
	if o.State != "" {
		return o.State
	}
	if len(o.States) > 0 {
		return o.States[0]
	}
	return ""
}

type Index struct {
	SchemaVersion uint32    `json:"schema_version"`
	Objects       []Summary `json:"objects"`
}

type Summary struct {
	Key                  ObjectKey              `json:"key"`
	Title                string                 `json:"title"`
	Summary              string                 `json:"summary"`
	Tags                 []string               `json:"tags"`
	SearchText           string                 `json:"search_text"`
	Bounds               Bounds                 `json:"bounds"`
	Point                *Coordinate            `json:"point,omitempty"`
	Category             *string                `json:"category,omitempty"`
	Color                *string                `json:"color,omitempty"`
	DistanceMi           *float64               `json:"distance_mi,omitempty"`
	Curviness            *RouteCurviness        `json:"curviness,omitempty"`
	Elevation            *RouteElevationSummary `json:"elevation,omitempty"`
	Safety               *RouteSafetySummary    `json:"safety,omitempty"`
	PlaceCategory        *PlaceCategory         `json:"place_category,omitempty"`
	Address              *string                `json:"address,omitempty"`
	Town                 *string                `json:"town,omitempty"`
	SurfaceKind          *RouteSurfaceKind      `json:"surface_kind,omitempty"`
	EstimatedRideTimeMin *uint32                `json:"estimated_ride_time_min,omitempty"`
	RouteType            *RouteType             `json:"route_type,omitempty"`
	StartLabel           *string                `json:"start_label,omitempty"`
	States               []string               `json:"states,omitempty"`
	State                string                 `json:"state,omitempty"`
	Region               string                 `json:"region,omitempty"`
	PageURL              string                 `json:"page_url"`
	DetailURL            string                 `json:"detail_url"`
	OverviewURL          *string                `json:"overview_url,omitempty"`
	GeometryURL          *string                `json:"geometry_url,omitempty"`
	CardImageURL         *string                `json:"card_image_url,omitempty"`
	ThumbURL             *string                `json:"thumb_url,omitempty"`
	GPXURL               *string                `json:"gpx_url,omitempty"`
}

type PhotoVariant struct {
	URL    string `json:"url"`
	Width  uint32 `json:"width"`
	Height uint32 `json:"height"`
}

type OutputPhoto struct {
	Alt      string         `json:"alt"`
	Credit   string         `json:"credit"`
	Rights   string         `json:"rights"`
	Variants []PhotoVariant `json:"variants"`
}

type RelatedObject struct {
	Key     ObjectKey `json:"key"`
	Title   string    `json:"title"`
	PageURL string    `json:"page_url"`
}

type StopDetail struct {
	Key         ObjectKey  `json:"key"`
	Title       string     `json:"title"`
	PageURL     string     `json:"page_url"`
	Coordinates Coordinate `json:"coordinates"`
	Note        *string    `json:"note,omitempty"`
}

type NearbyPlace struct {
	Key         ObjectKey  `json:"key"`
	Title       string     `json:"title"`
	PageURL     string     `json:"page_url"`
	Coordinates Coordinate `json:"coordinates"`
	DistanceM   float64    `json:"distance_m"`
}

type NavigationMode string

const (
	NavigationModeDestination NavigationMode = "destination"
	NavigationModeStart       NavigationMode = "start"
	NavigationModeStage       NavigationMode = "stage"
)

type NavigationLink struct {
	Label string         `json:"label"`
	URL   string         `json:"url"`
	Mode  NavigationMode `json:"mode"`
}

type PlaceRouteBacklink struct {
	Key           ObjectKey `json:"key"`
	Title         string    `json:"title"`
	PageURL       string    `json:"page_url"`
	Color         string    `json:"color"`
	DistanceLabel string    `json:"distance_label"`
	RelationLabel string    `json:"relation_label"`
}

type ObjectDetail struct {
	SchemaVersion        uint32               `json:"schema_version"`
	Key                  ObjectKey            `json:"key"`
	Title                string               `json:"title"`
	Summary              string               `json:"summary"`
	BodyHTML             string               `json:"body_html"`
	BodyMarkdown         string               `json:"body_markdown"`
	Tags                 []string             `json:"tags"`
	Sources              []Source             `json:"sources"`
	Photos               []OutputPhoto        `json:"photos"`
	Related              []RelatedObject      `json:"related"`
	Stops                []StopDetail         `json:"stops"`
	NearbyPlaces         []NearbyPlace        `json:"nearby_places"`
	Bounds               Bounds               `json:"bounds"`
	Coordinates          *Coordinate          `json:"coordinates,omitempty"`
	Category             *string              `json:"category,omitempty"`
	Color                *string              `json:"color,omitempty"`
	DistanceMi           *float64             `json:"distance_mi,omitempty"`
	Curviness            *RouteCurviness      `json:"curviness,omitempty"`
	Elevation            *RouteElevation      `json:"elevation,omitempty"`
	Fuel                 *RouteFuel           `json:"fuel,omitempty"`
	Surface              *RouteSurface        `json:"surface,omitempty"`
	WaterCrossings       *RouteWaterCrossings `json:"water_crossings,omitempty"`
	Coverage             *RouteCoverage       `json:"coverage,omitempty"`
	Waypoints            []string             `json:"waypoints,omitempty"`
	Via                  *string              `json:"via,omitempty"`
	RouteType            *RouteType           `json:"route_type,omitempty"`
	StartLabel           *string              `json:"start_label,omitempty"`
	SurfaceKind          *RouteSurfaceKind    `json:"surface_kind,omitempty"`
	EstimatedRideTimeMin *uint32              `json:"estimated_ride_time_min,omitempty"`
	PlaceCategory        *PlaceCategory       `json:"place_category,omitempty"`
	Address              *string              `json:"address,omitempty"`
	Town                 *string              `json:"town,omitempty"`
	Hours                *string              `json:"hours,omitempty"`
	Phone                *string              `json:"phone,omitempty"`
	Website              *string              `json:"website,omitempty"`
	NearbyRoutes         []PlaceRouteBacklink `json:"nearby_routes"`
	PhotosURL            *string              `json:"photos_url,omitempty"`
	AuthorNote           *AuthorNote          `json:"author_note,omitempty"`
	NavigationLinks      []NavigationLink     `json:"navigation_links"`
	GeometryURL          *string              `json:"geometry_url,omitempty"`
	GPXURL               *string              `json:"gpx_url,omitempty"`
	GPXRouteURL          *string              `json:"gpx_route_url,omitempty"`
	States               []string             `json:"states,omitempty"`
	State                string               `json:"state,omitempty"`
	Region               string               `json:"region,omitempty"`
	Season               *RouteSeason         `json:"season,omitempty"`
}

type PostKind string

const (
	PostKindAnnouncement PostKind = "announcement"
	PostKindStory        PostKind = "story"
)

func (k PostKind) Label() string {
	switch k {
	case PostKindAnnouncement:
		return "Announcement"
	case PostKindStory:
		return "Story"
	default:
		return string(k)
	}
}

type BlogPost struct {
	SchemaVersion uint32   `json:"schema_version"`
	ID            string   `json:"id"`
	SourcePath    string   `json:"source_path"`
	Kind          PostKind `json:"kind"`
	Title         string   `json:"title"`
	Summary       string   `json:"summary"`
	Author        *string  `json:"author,omitempty"`
	PublishedOn   string   `json:"published_on"`
	UpdatedOn     *string  `json:"updated_on,omitempty"`
	Pinned        bool     `json:"pinned"`
	ExpiresOn     *string  `json:"expires_on,omitempty"`
	Draft         bool     `json:"draft"`
	CoverPhoto    *Photo   `json:"cover_photo,omitempty"`
	RelatedRoutes []string `json:"related_routes"`
	RelatedPlaces []string `json:"related_places"`
	States        []string `json:"states,omitempty"`
	Tags          []string `json:"tags"`
	BodyMarkdown  string   `json:"body_markdown"`
}

type BlogPostSummary struct {
	ID            string   `json:"id"`
	Kind          PostKind `json:"kind"`
	Title         string   `json:"title"`
	Summary       string   `json:"summary"`
	Author        *string  `json:"author,omitempty"`
	PublishedOn   string   `json:"published_on"`
	UpdatedOn     *string  `json:"updated_on,omitempty"`
	Pinned        bool     `json:"pinned"`
	ExpiresOn     *string  `json:"expires_on,omitempty"`
	Draft         bool     `json:"draft"`
	URL           string   `json:"url"`
	RelatedRoutes []string `json:"related_routes"`
	RelatedPlaces []string `json:"related_places"`
	States        []string `json:"states,omitempty"`
	Tags          []string `json:"tags"`
}

type BlogPostDetail struct {
	SchemaVersion uint32       `json:"schema_version"`
	ID            string       `json:"id"`
	Kind          PostKind     `json:"kind"`
	Title         string       `json:"title"`
	Summary       string       `json:"summary"`
	Author        *string      `json:"author,omitempty"`
	PublishedOn   string       `json:"published_on"`
	UpdatedOn     *string      `json:"updated_on,omitempty"`
	Pinned        bool         `json:"pinned"`
	ExpiresOn     *string      `json:"expires_on,omitempty"`
	Draft         bool         `json:"draft"`
	URL           string       `json:"url"`
	CoverPhoto    *OutputPhoto `json:"cover_photo,omitempty"`
	RelatedRoutes []string     `json:"related_routes"`
	RelatedPlaces []string     `json:"related_places"`
	States        []string     `json:"states,omitempty"`
	Tags          []string     `json:"tags"`
	BodyMarkdown  string       `json:"body_markdown"`
	BodyHTML      string       `json:"body_html"`
}

func diag(code string, severity Severity, file string, key *ObjectKey, coordRange *[2]int, ptr *string, msg string) Diagnostic {
	return Diagnostic{
		Code:            code,
		Severity:        severity,
		Key:             key,
		File:            file,
		JSONPointer:     ptr,
		CoordinateRange: coordRange,
		Message:         msg,
	}
}

func errDiag(code, file string, key *ObjectKey, msg string) Diagnostic {
	return diag(code, SeverityError, file, key, nil, nil, msg)
}

func isValidKebabID(id string, maxLen int) bool {
	if id == "" || (maxLen > 0 && len(id) > maxLen) {
		return false
	}
	if strings.HasPrefix(id, "-") || strings.HasSuffix(id, "-") || strings.Contains(id, "--") {
		return false
	}
	for i := range len(id) {
		b := id[i]
		isLower := b >= 'a' && b <= 'z'
		isDigit := b >= '0' && b <= '9'
		if !isLower && !isDigit && b != '-' {
			return false
		}
	}
	return true
}

func formatDiagSortKey(d Diagnostic) string {
	keyStr := ""
	if d.Key != nil {
		keyStr = fmt.Sprintf("%s/%s", d.Key.Kind, d.Key.ID)
	}
	cr := ""
	if d.CoordinateRange != nil {
		cr = fmt.Sprintf("%d:%d", d.CoordinateRange[0], d.CoordinateRange[1])
	}
	return fmt.Sprintf("%s\x00%s\x00%s\x00%s\x00%s", d.File, keyStr, d.Code, cr, d.Message)
}
