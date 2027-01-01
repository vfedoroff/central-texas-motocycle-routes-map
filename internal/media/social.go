// Package media processes authored photos and renders social preview map images.
package media

import (
	"bytes"
	"context"
	"crypto/sha256"
	_ "embed"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	"image/jpeg"
	"image/png"
	"io"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/fogleman/gg"
	xdraw "golang.org/x/image/draw"
	"golang.org/x/image/font"
	"golang.org/x/image/font/opentype"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

//go:embed assets/fonts/Roboto.ttf
var robotoTTF []byte

const (
	// RendererVersion invalidates .cache/social-renders/ whenever layout/format changes.
	// Bumped to 6 for JPEG quality tuning (q=74/60, BiLinear downscale) and per-state sharding.
	RendererVersion uint32 = 6

	mapServiceURL = "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/export"
	exportWidth   = 1200
	exportHeight  = 420
	fullExportW   = 1200
	fullExportH   = 630
	fullCanvasW   = 2400
	fullCanvasH   = 1260
	alertsPanelH  = 840
	cardWidth     = 640
	cardHeight    = 336
	ogJPEGQual    = 74
	fullJPEGQual  = 74
	cardJPEGQual  = 60
	earthRadiusWM = 6378137.0
)

var (
	defaultAlertsViewportPts = [][2]float64{{-100.1, 29.4}, {-97.5, 31.1}}
	jpegMagic                = []byte{0xff, 0xd8}

	cacheIndexMu    sync.Mutex
	cacheIndexByDir = make(map[string][]cachedBasemapEntry)
)

const basemapExtentToleranceM = 1e-4

type cachedBasemapEntry struct {
	pngPath string
	width   int
	height  int
	extent  Viewport
}

func loadBasemapIndex(mapCacheDir string) []cachedBasemapEntry {
	cacheIndexMu.Lock()
	defer cacheIndexMu.Unlock()
	if idx, ok := cacheIndexByDir[mapCacheDir]; ok {
		return idx
	}
	entries, err := os.ReadDir(mapCacheDir)
	if err != nil {
		cacheIndexByDir[mapCacheDir] = nil
		return nil
	}
	idx := make([]cachedBasemapEntry, 0, len(entries)/2)
	for _, e := range entries {
		name := e.Name()
		if !strings.HasSuffix(name, ".json") || strings.HasSuffix(name, ".gnis-v1.json") {
			continue
		}
		stem := strings.TrimSuffix(name, ".json")
		pngPath := filepath.Join(mapCacheDir, stem+".png")
		if _, err := os.Stat(pngPath); err != nil {
			continue
		}
		rawJSON, err := os.ReadFile(filepath.Join(mapCacheDir, name))
		if err != nil {
			continue
		}
		var ext Viewport
		if err := json.Unmarshal(rawJSON, &ext); err != nil || !ext.isValid() {
			continue
		}
		f, err := os.Open(pngPath)
		if err != nil {
			continue
		}
		cfg, err := png.DecodeConfig(f)
		_ = f.Close()
		if err != nil || cfg.Width <= 0 || cfg.Height <= 0 {
			continue
		}
		idx = append(idx, cachedBasemapEntry{
			pngPath: pngPath,
			width:   cfg.Width,
			height:  cfg.Height,
			extent:  ext,
		})
	}
	cacheIndexByDir[mapCacheDir] = idx
	return idx
}

func recordBasemapEntry(mapCacheDir, pngPath string, width, height int, ext Viewport) {
	cacheIndexMu.Lock()
	defer cacheIndexMu.Unlock()
	cacheIndexByDir[mapCacheDir] = append(cacheIndexByDir[mapCacheDir], cachedBasemapEntry{
		pngPath: pngPath,
		width:   width,
		height:  height,
		extent:  ext,
	})
}

func findCachedBasemap(viewport Viewport, width, height int, mapCacheDir string) (string, Viewport, bool) {
	pngPath, jsonPath, err := viewport.cachePathsSized(mapCacheDir, width, height)
	if err == nil {
		if rawJSON, err := os.ReadFile(jsonPath); err == nil {
			var ext Viewport
			if err := json.Unmarshal(rawJSON, &ext); err == nil && ext.isValid() {
				if _, err := os.Stat(pngPath); err == nil {
					return pngPath, ext, true
				}
			}
		}
	}
	for _, entry := range loadBasemapIndex(mapCacheDir) {
		if entry.width != width || entry.height != height {
			continue
		}
		if math.Abs(entry.extent.XMin-viewport.XMin) <= basemapExtentToleranceM &&
			math.Abs(entry.extent.YMin-viewport.YMin) <= basemapExtentToleranceM &&
			math.Abs(entry.extent.XMax-viewport.XMax) <= basemapExtentToleranceM &&
			math.Abs(entry.extent.YMax-viewport.YMax) <= basemapExtentToleranceM {
			return entry.pngPath, entry.extent, true
		}
	}
	return "", Viewport{}, false
}

var loadFontOnce = sync.OnceValues(func() (*opentype.Font, error) {
	return opentype.Parse(robotoTTF)
})

// Preview returns the emitted JPEG filenames inside the target social directory.
// Phase 0.1: zero PNG files are emitted into dist/social/.
type Preview struct {
	OGFilename   string
	FullFilename string
	CardFilename string
}

// RoutePreviewInput describes a route rendered on overview or alerts previews.
type RoutePreviewInput struct {
	Coords [][2]float64
	Color  string
}

// AlertPin describes a curated/live alert marker on the alerts preview image.
type AlertPin struct {
	Coord     [2]float64
	IsClosure bool
}

// Viewport represents an EPSG:3857 bounding box matching Rust Viewport.
type Viewport struct {
	XMin float64 `json:"xmin"`
	YMin float64 `json:"ymin"`
	XMax float64 `json:"xmax"`
	YMax float64 `json:"ymax"`
}

func projectWebMercator(coord [2]float64) [2]float64 {
	const degToRad = math.Pi / 180.0
	lonRad := coord[0] * degToRad
	latRad := coord[1] * degToRad
	return [2]float64{
		earthRadiusWM * lonRad,
		earthRadiusWM * math.Log(math.Tan(math.Pi/4.0+latRad/2.0)),
	}
}

// ViewportForRoute computes an EPSG:3857 viewport for the 1200x420 alerts map panel.
func ViewportForRoute(coords [][2]float64) (Viewport, error) {
	return viewportForAspect(coords, 2160.0, 600.0, 1200.0, 420.0)
}

// ViewportForFullRoute computes an EPSG:3857 viewport for a 1200x630 full preview.
func ViewportForFullRoute(coords [][2]float64) (Viewport, error) {
	return viewportForAspect(coords, 2000.0, 760.0, 1200.0, 630.0)
}

// ViewportForPlace computes a fixed ~20x10.5 km viewport around a place coordinate.
func ViewportForPlace(coord [2]float64) (Viewport, error) {
	lon, lat := coord[0], coord[1]
	if isBadCoord(lon, lat) {
		return Viewport{}, fmt.Errorf("invalid place coordinates: %v", coord)
	}
	c := projectWebMercator(coord)
	const halfW = 10000.0
	const halfH = halfW * (630.0 / 1200.0)
	return Viewport{XMin: c[0] - halfW, XMax: c[0] + halfW, YMin: c[1] - halfH, YMax: c[1] + halfH}, nil
}

// AlertsViewport computes the combined map viewport covering all routes (or defaults).
func AlertsViewport(routes []RoutePreviewInput) (Viewport, error) {
	minLon, minLat := math.Inf(1), math.Inf(1)
	maxLon, maxLat := math.Inf(-1), math.Inf(-1)
	count := 0
	for _, r := range routes {
		for _, c := range r.Coords {
			if isBadCoord(c[0], c[1]) {
				continue
			}
			minLon, minLat = math.Min(minLon, c[0]), math.Min(minLat, c[1])
			maxLon, maxLat = math.Max(maxLon, c[0]), math.Max(maxLat, c[1])
			count++
		}
	}
	if count == 0 {
		return ViewportForRoute(defaultAlertsViewportPts)
	}
	return ViewportForRoute([][2]float64{{minLon, minLat}, {maxLon, maxLat}})
}

// AlertsViewportForPins fits the alerts panel around active alert pins.
func AlertsViewportForPins(pins []AlertPin) (Viewport, error) {
	minLon, minLat := math.Inf(1), math.Inf(1)
	maxLon, maxLat := math.Inf(-1), math.Inf(-1)
	count := 0
	for _, p := range pins {
		if isBadCoord(p.Coord[0], p.Coord[1]) {
			continue
		}
		minLon, minLat = math.Min(minLon, p.Coord[0]), math.Min(minLat, p.Coord[1])
		maxLon, maxLat = math.Max(maxLon, p.Coord[0]), math.Max(maxLat, p.Coord[1])
		count++
	}
	if count == 0 {
		return ViewportForRoute(defaultAlertsViewportPts)
	}
	cx := 0.5 * (minLon + maxLon)
	cy := 0.5 * (minLat + maxLat)
	halfLon := math.Max(0.5*(maxLon-minLon), 0.35) + 0.12
	halfLat := math.Max(0.5*(maxLat-minLat), 0.25) + 0.10
	return ViewportForRoute([][2]float64{{cx - halfLon, cy - halfLat}, {cx + halfLon, cy + halfLat}})
}

func viewportForAspect(coords [][2]float64, padW, padH, halfWFactor, halfHFactor float64) (Viewport, error) {
	if len(coords) == 0 {
		return Viewport{}, fmt.Errorf("empty coordinates for preview viewport")
	}
	minX, minY := math.Inf(1), math.Inf(1)
	maxX, maxY := math.Inf(-1), math.Inf(-1)
	for _, c := range coords {
		if isBadCoord(c[0], c[1]) {
			return Viewport{}, fmt.Errorf("invalid coordinate for preview viewport: %v", c)
		}
		p := projectWebMercator(c)
		minX, minY = math.Min(minX, p[0]), math.Min(minY, p[1])
		maxX, maxY = math.Max(maxX, p[0]), math.Max(maxY, p[1])
	}
	mpp := math.Max((maxX-minX)/padW, math.Max((maxY-minY)/padH, 2.0))
	cx := 0.5 * (minX + maxX)
	cy := 0.5 * (minY + maxY)
	return Viewport{
		XMin: cx - halfWFactor*mpp,
		XMax: cx + halfWFactor*mpp,
		YMin: cy - halfHFactor*mpp,
		YMax: cy + halfHFactor*mpp,
	}, nil
}

func (v Viewport) pixelIn(coord [2]float64, w, h float64) [2]float64 {
	p := projectWebMercator(coord)
	return [2]float64{
		(p[0] - v.XMin) / (v.XMax - v.XMin) * w,
		(v.YMax - p[1]) / (v.YMax - v.YMin) * h,
	}
}

// RequestURLSized matches Rust url::Url::query_pairs_mut() parameter order and encoding
// so .cache/social-maps/{sha256}.{png,json} achieves 100% cache hit parity with Rust.
func (v Viewport) RequestURLSized(width, height int) string {
	bbox := formatFloatRust(v.XMin) + "," + formatFloatRust(v.YMin) + "," + formatFloatRust(v.XMax) + "," + formatFloatRust(v.YMax)
	return mapServiceURL + "?" +
		"bbox=" + url.QueryEscape(bbox) +
		"&bboxSR=3857" +
		"&imageSR=3857" +
		"&size=" + url.QueryEscape(fmt.Sprintf("%d,%d", width, height)) +
		"&dpi=96" +
		"&format=png24" +
		"&transparent=false" +
		"&f=json"
}

func (v Viewport) cachePathsSized(dir string, width, height int) (pngPath, jsonPath string, err error) {
	sum := sha256.Sum256([]byte(v.RequestURLSized(width, height)))
	key := hex.EncodeToString(sum[:])
	return filepath.Join(dir, key+".png"), filepath.Join(dir, key+".json"), nil
}

// RenderRouteImage renders route OG/full/card JPEGs into outDir with stem (e.g. route ID).
func RenderRouteImage(ctx context.Context, coords []catalog.Coordinate, colorHex, title string, distanceMi float64, regionShort, outDir, stem, mapCacheDir, cacheScope string) (Preview, error) {
	pts := toCoordPairs(coords)
	key := cacheKeyRoute(pts, colorHex, title, distanceMi, regionShort)
	if prev, ok := tryUseRenderCache(mapCacheDir, cacheScope, outDir, stem, key); ok {
		return prev, nil
	}

	viewport, err := ViewportForFullRoute(pts)
	if err != nil {
		return Preview{}, err
	}
	baseImg, actualVP, err := fetchOrLoadBasemap(ctx, viewport, fullExportW, fullExportH, mapCacheDir)
	if err != nil {
		return Preview{}, fmt.Errorf("route basemap %s: %w", stem, err)
	}
	parsedFont, err := loadFontOnce()
	if err != nil {
		return Preview{}, err
	}

	dc := gg.NewContext(fullCanvasW, fullCanvasH)
	drawScaledBG(dc, baseImg, fullCanvasW, fullCanvasH)

	projected := make([][2]float64, len(pts))
	for i, c := range pts {
		projected[i] = actualVP.pixelIn(c, fullCanvasW, fullCanvasH)
	}
	routeColor := parseHexColor(colorHex, color.NRGBA{R: 60, G: 80, B: 100, A: 255})
	drawPolyline(dc, projected, 26.0, color.NRGBA{R: 255, G: 255, B: 255, A: 255})
	drawPolyline(dc, projected, 14.0, routeColor)

	if len(projected) > 0 {
		s := projected[0]
		dc.SetRGB255(255, 255, 255)
		dc.DrawCircle(s[0], s[1], 27)
		dc.Fill()
		dc.SetRGB255(32, 46, 40)
		dc.DrawCircle(s[0], s[1], 18)
		dc.Fill()
		dc.SetRGB255(255, 255, 255)
		dc.DrawCircle(s[0], s[1], 7)
		dc.Fill()
	}

	if towns, err := loadTowns(ctx, actualVP, mapCacheDir); err == nil {
		drawTownsInPanel(dc, parsedFont, actualVP, projected, towns, 0, fullCanvasH)
	}

	mapOnly := dc.Image()
	ogDC := cloneCanvas(mapOnly)
	if regionShort == "" {
		regionShort = "Central Texas"
	}
	drawOGOverlay(ogDC, parsedFont, title, fmt.Sprintf("%.1f miles · %s", distanceMi, regionShort))
	return encodeAndPublish(ogDC.Image(), mapOnly, mapCacheDir, cacheScope, outDir, stem, key)
}

// RenderOverviewImage renders the regional overview OG/full/card JPEGs.
func RenderOverviewImage(ctx context.Context, routes []RoutePreviewInput, regionShort string, filterBounds *catalog.StateBounds, outDir, stem, mapCacheDir, cacheScope string) (Preview, error) {
	key := cacheKeyOverview(routes, regionShort)
	if prev, ok := tryUseRenderCache(mapCacheDir, cacheScope, outDir, stem, key); ok {
		return prev, nil
	}

	var vpPts [][2]float64
	minLon, maxLon, minLat, maxLat := -100.5, -96.5, 29.0, 31.8
	if filterBounds != nil && filterBounds.IsValid() {
		minLon, minLat = filterBounds[0][0]-0.5, filterBounds[0][1]-0.5
		maxLon, maxLat = filterBounds[1][0]+0.5, filterBounds[1][1]+0.5
	}
	for _, r := range routes {
		for _, c := range r.Coords {
			if c[0] >= minLon && c[0] <= maxLon && c[1] >= minLat && c[1] <= maxLat {
				vpPts = append(vpPts, c)
			}
		}
	}
	if len(vpPts) == 0 {
		for _, r := range routes {
			vpPts = append(vpPts, r.Coords...)
		}
	}
	if len(vpPts) == 0 {
		vpPts = defaultAlertsViewportPts
	}

	viewport, err := ViewportForFullRoute(vpPts)
	if err != nil {
		return Preview{}, err
	}
	baseImg, actualVP, err := fetchOrLoadBasemap(ctx, viewport, fullExportW, fullExportH, mapCacheDir)
	if err != nil {
		return Preview{}, fmt.Errorf("overview basemap: %w", err)
	}
	parsedFont, err := loadFontOnce()
	if err != nil {
		return Preview{}, err
	}

	dc := gg.NewContext(fullCanvasW, fullCanvasH)
	drawScaledBG(dc, baseImg, fullCanvasW, fullCanvasH)
	for _, r := range routes {
		proj := make([][2]float64, len(r.Coords))
		for i, c := range r.Coords {
			proj[i] = actualVP.pixelIn(c, fullCanvasW, fullCanvasH)
		}
		col := parseHexColor(r.Color, color.NRGBA{R: 60, G: 80, B: 100, A: 255})
		drawPolyline(dc, proj, 14.0, color.NRGBA{R: 255, G: 255, B: 255, A: 255})
		drawPolyline(dc, proj, 9.0, col)
	}

	mapOnly := dc.Image()
	ogDC := cloneCanvas(mapOnly)
	if regionShort == "" {
		regionShort = "Central Texas"
	}
	drawOGOverlay(ogDC, parsedFont, "Ride Atlas", fmt.Sprintf("%d curated paved motorcycle routes · %s", len(routes), regionShort))
	return encodeAndPublish(ogDC.Image(), mapOnly, mapCacheDir, cacheScope, outDir, stem, key)
}

// RenderPlaceImage renders place OG/full/card JPEGs.
func RenderPlaceImage(ctx context.Context, coord catalog.Coordinate, title, categoryLabel, town, fallbackRegion, outDir, stem, mapCacheDir, cacheScope string) (Preview, error) {
	pt := [2]float64{coord[0], coord[1]}
	key := cacheKeyPlace(pt, title, categoryLabel, town)
	if prev, ok := tryUseRenderCache(mapCacheDir, cacheScope, outDir, stem, key); ok {
		return prev, nil
	}

	viewport, err := ViewportForPlace(pt)
	if err != nil {
		return Preview{}, err
	}
	baseImg, actualVP, err := fetchOrLoadBasemap(ctx, viewport, fullExportW, fullExportH, mapCacheDir)
	if err != nil {
		return Preview{}, fmt.Errorf("place basemap %s: %w", stem, err)
	}
	parsedFont, err := loadFontOnce()
	if err != nil {
		return Preview{}, err
	}

	dc := gg.NewContext(fullCanvasW, fullCanvasH)
	drawScaledBG(dc, baseImg, fullCanvasW, fullCanvasH)
	p := actualVP.pixelIn(pt, fullCanvasW, fullCanvasH)
	dc.SetRGB255(255, 255, 255)
	dc.DrawCircle(p[0], p[1], 32)
	dc.Fill()
	dc.SetRGB255(220, 38, 38)
	dc.DrawCircle(p[0], p[1], 22)
	dc.Fill()
	dc.SetRGB255(255, 255, 255)
	dc.DrawCircle(p[0], p[1], 8)
	dc.Fill()

	mapOnly := dc.Image()
	ogDC := cloneCanvas(mapOnly)
	subRegion := strings.TrimSpace(town)
	if subRegion == "" {
		subRegion = fallbackRegion
		if subRegion == "" {
			subRegion = "Texas"
		}
	}
	drawOGOverlay(ogDC, parsedFont, title, categoryLabel+" · "+subRegion)
	return encodeAndPublish(ogDC.Image(), mapOnly, mapCacheDir, cacheScope, outDir, stem, key)
}

// RenderAlertsImage renders the alerts OG/full/card JPEGs (same branded image for OG & preview).
func RenderAlertsImage(ctx context.Context, routes []RoutePreviewInput, pins []AlertPin, heading, subheading, outDir, stem, mapCacheDir, cacheScope string) (Preview, error) {
	key := cacheKeyAlerts(routes, pins, heading, subheading)
	if prev, ok := tryUseRenderCache(mapCacheDir, cacheScope, outDir, stem, key); ok {
		return prev, nil
	}

	var viewport Viewport
	var err error
	if len(pins) > 0 {
		viewport, err = AlertsViewportForPins(pins)
	} else {
		viewport, err = AlertsViewport(routes)
	}
	if err != nil {
		return Preview{}, err
	}
	baseImg, actualVP, err := fetchOrLoadBasemap(ctx, viewport, exportWidth, exportHeight, mapCacheDir)
	if err != nil {
		return Preview{}, fmt.Errorf("alerts basemap: %w", err)
	}
	parsedFont, err := loadFontOnce()
	if err != nil {
		return Preview{}, err
	}

	dc := gg.NewContext(fullCanvasW, fullCanvasH)
	dc.SetRGB255(246, 248, 245)
	dc.Clear()

	panelImg := image.NewNRGBA(image.Rect(0, 0, fullCanvasW, alertsPanelH))
	xdraw.CatmullRom.Scale(panelImg, panelImg.Bounds(), baseImg, baseImg.Bounds(), xdraw.Over, nil)
	dc.DrawImage(panelImg, 0, 340)

	dc.Push()
	dc.DrawRectangle(0, 340, fullCanvasW, alertsPanelH)
	dc.Clip()
	for _, r := range routes {
		proj := make([][2]float64, len(r.Coords))
		for i, c := range r.Coords {
			p := actualVP.pixelIn(c, fullCanvasW, alertsPanelH)
			proj[i] = [2]float64{p[0], p[1] + 340}
		}
		col := parseHexColor(r.Color, color.NRGBA{R: 60, G: 80, B: 100, A: 255})
		drawPolyline(dc, proj, 10.0, color.NRGBA{R: 255, G: 255, B: 255, A: 255})
		drawPolyline(dc, proj, 6.0, col)
	}
	for _, pin := range pins {
		p := actualVP.pixelIn(pin.Coord, fullCanvasW, alertsPanelH)
		px, py := p[0], p[1]+340
		if px < 40 || px > 2360 || py < 360 || py > 1160 {
			continue
		}
		fill := color.NRGBA{R: 243, G: 156, B: 18, A: 255}
		if pin.IsClosure {
			fill = color.NRGBA{R: 192, G: 57, B: 43, A: 255}
		}
		drawWarningTriangle(dc, px, py, 24, fill)
	}
	dc.Pop()

	// Header.
	drawWarningTriangle(dc, 125, 175, 42, color.NRGBA{R: 243, G: 156, B: 18, A: 255})
	if heading == "" {
		heading = "Central Texas Road Alerts"
	}
	if subheading == "" {
		subheading = "Live TxDOT & County Closures · Hill Country"
	}
	drawText(dc, parsedFont, heading, 200, 205, fitFontSize(parsedFont, heading, 96, 2120), color.NRGBA{R: 32, G: 46, B: 40, A: 255})
	drawText(dc, parsedFont, subheading, 200, 300, 46, color.NRGBA{R: 146, G: 64, B: 14, A: 255})

	// Footer.
	dc.SetRGBA255(248, 250, 252, 224)
	dc.DrawRectangle(0, 1185, fullCanvasW, 75)
	dc.Fill()
	drawText(dc, parsedFont, "RIDE ATLAS", 60, 1235, 30, color.NRGBA{R: 32, G: 46, B: 40, A: 255})
	drawText(dc, parsedFont, "Map services and data available from U.S. Geological Survey, National Geospatial Program.", 750, 1235, 26, color.NRGBA{R: 71, G: 85, B: 105, A: 255})

	img := dc.Image()
	return encodeAndPublish(img, img, mapCacheDir, cacheScope, outDir, stem, key)
}

func drawOGOverlay(dc *gg.Context, parsedFont *opentype.Font, title, subtitle string) {
	dc.SetRGB255(248, 250, 252)
	dc.DrawRectangle(0, 0, fullCanvasW, 250)
	dc.Fill()
	dc.SetRGB255(226, 232, 240)
	dc.DrawRectangle(0, 248, fullCanvasW, 4)
	dc.Fill()

	drawText(dc, parsedFont, title, 120, 145, fitFontSize(parsedFont, title, 92, 2120), color.NRGBA{R: 32, G: 46, B: 40, A: 255})
	drawText(dc, parsedFont, subtitle, 120, 215, 42, color.NRGBA{R: 71, G: 85, B: 105, A: 255})

	dc.SetRGBA255(248, 250, 252, 224)
	dc.DrawRectangle(0, 1185, fullCanvasW, 75)
	dc.Fill()
	drawText(dc, parsedFont, "RIDE ATLAS", 60, 1235, 30, color.NRGBA{R: 32, G: 46, B: 40, A: 255})
	drawText(dc, parsedFont, "Map services and data available from U.S. Geological Survey, National Geospatial Program.", 750, 1235, 26, color.NRGBA{R: 71, G: 85, B: 105, A: 255})
}

func drawWarningTriangle(dc *gg.Context, cx, cy, size float64, fill color.NRGBA) {
	outer := size + 4
	dc.SetRGB255(255, 255, 255)
	dc.MoveTo(cx, cy-outer*0.95)
	dc.LineTo(cx-outer, cy+outer*0.70)
	dc.LineTo(cx+outer, cy+outer*0.70)
	dc.ClosePath()
	dc.Fill()

	dc.SetRGBA255(int(fill.R), int(fill.G), int(fill.B), 255)
	dc.MoveTo(cx, cy-size*0.95)
	dc.LineTo(cx-size, cy+size*0.70)
	dc.LineTo(cx+size, cy+size*0.70)
	dc.ClosePath()
	dc.Fill()

	dc.SetRGB255(26, 26, 26)
	strokeR := math.Max(size*0.11, 2.0)
	dc.SetLineWidth(strokeR * 2)
	dc.SetLineCapRound()
	dc.DrawLine(cx, cy-size*0.35, cx, cy+size*0.12)
	dc.Stroke()
	dc.DrawCircle(cx, cy+size*0.38, strokeR)
	dc.Fill()
}

func drawPolyline(dc *gg.Context, pts [][2]float64, width float64, col color.NRGBA) {
	if len(pts) < 2 {
		return
	}
	dc.SetRGBA255(int(col.R), int(col.G), int(col.B), int(col.A))
	dc.SetLineWidth(width)
	dc.SetLineCapRound()
	dc.SetLineJoinRound()
	dc.MoveTo(pts[0][0], pts[0][1])
	for _, p := range pts[1:] {
		dc.LineTo(p[0], p[1])
	}
	dc.Stroke()
}

func drawText(dc *gg.Context, parsedFont *opentype.Font, text string, x, y, size float64, col color.NRGBA) {
	face, err := opentype.NewFace(parsedFont, &opentype.FaceOptions{
		Size:    size,
		DPI:     72,
		Hinting: font.HintingFull,
	})
	if err != nil {
		return
	}
	defer func() { _ = face.Close() }()
	dc.SetFontFace(face)
	dc.SetRGBA255(int(col.R), int(col.G), int(col.B), int(col.A))
	dc.DrawString(text, x, y)
}

func fitFontSize(parsedFont *opentype.Font, text string, maxSize, maxWidth float64) float64 {
	size := maxSize
	for size >= 28 {
		face, err := opentype.NewFace(parsedFont, &opentype.FaceOptions{Size: size, DPI: 72, Hinting: font.HintingFull})
		if err != nil {
			return maxSize
		}
		w := float64(font.MeasureString(face, text).Round())
		_ = face.Close()
		if w <= maxWidth {
			return size
		}
		size -= 4
	}
	return 28
}

func drawScaledBG(dc *gg.Context, src image.Image, w, h int) {
	dst := image.NewNRGBA(image.Rect(0, 0, w, h))
	xdraw.CatmullRom.Scale(dst, dst.Bounds(), src, src.Bounds(), xdraw.Over, nil)
	dc.DrawImage(dst, 0, 0)
}

func cloneCanvas(src image.Image) *gg.Context {
	b := src.Bounds()
	dc := gg.NewContext(b.Dx(), b.Dy())
	dc.DrawImage(src, 0, 0)
	return dc
}

func encodeJPEG(src image.Image, w, h, quality int) ([]byte, error) {
	dst := image.NewRGBA(image.Rect(0, 0, w, h))
	xdraw.BiLinear.Scale(dst, dst.Bounds(), src, src.Bounds(), xdraw.Src, nil)
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, dst, &jpeg.Options{Quality: quality}); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func encodeAndPublish(ogCanvas, fullCanvas image.Image, mapCacheDir, cacheScope, outDir, stem, key string) (Preview, error) {
	ogBytes, err := encodeJPEG(ogCanvas, fullExportW, fullExportH, ogJPEGQual)
	if err != nil {
		return Preview{}, err
	}
	fullBytes, err := encodeJPEG(fullCanvas, fullExportW, fullExportH, fullJPEGQual)
	if err != nil {
		return Preview{}, err
	}
	cardBytes, err := encodeJPEG(fullCanvas, cardWidth, cardHeight, cardJPEGQual)
	if err != nil {
		return Preview{}, err
	}

	rDir := filepath.Join(renderCacheDirFor(mapCacheDir, cacheScope), key)
	if err := os.MkdirAll(rDir, 0o755); err == nil {
		_ = writeFileAtomic(filepath.Join(rDir, "og.jpg"), ogBytes)
		_ = writeFileAtomic(filepath.Join(rDir, "full.jpg"), fullBytes)
		_ = writeFileAtomic(filepath.Join(rDir, "card.jpg"), cardBytes)
	}
	return publishBytes(outDir, stem, ogBytes, fullBytes, cardBytes)
}

func tryUseRenderCache(mapCacheDir, cacheScope, outDir, stem, key string) (Preview, bool) {
	rDir := filepath.Join(renderCacheDirFor(mapCacheDir, cacheScope), key)
	ogBytes, err1 := os.ReadFile(filepath.Join(rDir, "og.jpg"))
	fullBytes, err2 := os.ReadFile(filepath.Join(rDir, "full.jpg"))
	cardBytes, err3 := os.ReadFile(filepath.Join(rDir, "card.jpg"))
	if err1 != nil || err2 != nil || err3 != nil {
		return Preview{}, false
	}
	if !bytes.HasPrefix(ogBytes, jpegMagic) || !bytes.HasPrefix(fullBytes, jpegMagic) || !bytes.HasPrefix(cardBytes, jpegMagic) {
		return Preview{}, false
	}
	prev, err := publishBytes(outDir, stem, ogBytes, fullBytes, cardBytes)
	if err != nil {
		return Preview{}, false
	}
	return prev, true
}

func publishBytes(outDir, stem string, ogBytes, fullBytes, cardBytes []byte) (Preview, error) {
	if err := os.MkdirAll(outDir, 0o755); err != nil {
		return Preview{}, err
	}
	ogName := fmt.Sprintf("%s-og.%s.jpg", stem, fp12(ogBytes))
	fullName := fmt.Sprintf("%s.%s.jpg", stem, fp12(fullBytes))
	cardName := fmt.Sprintf("%s-card.%s.jpg", stem, fp12(cardBytes))
	if err := writeFileAtomic(filepath.Join(outDir, ogName), ogBytes); err != nil {
		return Preview{}, err
	}
	if err := writeFileAtomic(filepath.Join(outDir, fullName), fullBytes); err != nil {
		return Preview{}, err
	}
	if err := writeFileAtomic(filepath.Join(outDir, cardName), cardBytes); err != nil {
		return Preview{}, err
	}
	return Preview{OGFilename: ogName, FullFilename: fullName, CardFilename: cardName}, nil
}

func renderCacheDirFor(mapCacheDir, cacheScope string) string {
	scope := strings.TrimSpace(cacheScope)
	if scope == "" {
		scope = "global"
	}
	return filepath.Join(filepath.Dir(mapCacheDir), "social-renders", scope)
}

func fetchOrLoadBasemap(ctx context.Context, viewport Viewport, width, height int, mapCacheDir string) (image.Image, Viewport, error) {
	if err := os.MkdirAll(mapCacheDir, 0o755); err != nil {
		return nil, Viewport{}, err
	}
	if hitPNG, actualVP, ok := findCachedBasemap(viewport, width, height, mapCacheDir); ok {
		if rawPNG, err := os.ReadFile(hitPNG); err == nil {
			if img, err := png.Decode(bytes.NewReader(rawPNG)); err == nil &&
				img.Bounds().Dx() == width && img.Bounds().Dy() == height {
				return img, actualVP, nil
			}
		}
	}
	pngPath, jsonPath, err := viewport.cachePathsSized(mapCacheDir, width, height)
	if err != nil {
		return nil, Viewport{}, err
	}

	reqURL := viewport.RequestURLSized(width, height)
	client := &http.Client{Timeout: 60 * time.Second}
	var exportResp struct {
		Href   string   `json:"href"`
		Width  int      `json:"width"`
		Height int      `json:"height"`
		Extent Viewport `json:"extent"`
	}
	metaBytes, err := httpGetWithRetry(ctx, client, reqURL)
	if err != nil {
		return nil, Viewport{}, err
	}
	if err := json.Unmarshal(metaBytes, &exportResp); err != nil {
		return nil, Viewport{}, fmt.Errorf("decode USGS export json: %w", err)
	}
	if exportResp.Width != width || exportResp.Height != height || !exportResp.Extent.isValid() {
		return nil, Viewport{}, fmt.Errorf("unexpected USGS export dimensions or extent")
	}
	parsedHref, err := url.Parse(exportResp.Href)
	if err != nil || parsedHref.Scheme != "https" || !strings.EqualFold(parsedHref.Hostname(), "basemap.nationalmap.gov") {
		return nil, Viewport{}, fmt.Errorf("unexpected USGS image href: %q", exportResp.Href)
	}
	imgBytes, err := httpGetWithRetry(ctx, client, exportResp.Href)
	if err != nil {
		return nil, Viewport{}, err
	}
	img, err := png.Decode(bytes.NewReader(imgBytes))
	if err != nil || img.Bounds().Dx() != width || img.Bounds().Dy() != height {
		return nil, Viewport{}, fmt.Errorf("invalid USGS PNG image")
	}
	_ = writeFileAtomic(pngPath, imgBytes)
	if extentBytes, err := json.Marshal(exportResp.Extent); err == nil {
		_ = writeFileAtomic(jsonPath, extentBytes)
	}
	recordBasemapEntry(mapCacheDir, pngPath, width, height, exportResp.Extent)
	return img, exportResp.Extent, nil
}

func (v Viewport) isValid() bool {
	return !math.IsNaN(v.XMin) && !math.IsNaN(v.YMin) && !math.IsNaN(v.XMax) && !math.IsNaN(v.YMax) &&
		!math.IsInf(v.XMin, 0) && !math.IsInf(v.YMin, 0) && !math.IsInf(v.XMax, 0) && !math.IsInf(v.YMax, 0) &&
		v.XMin < v.XMax && v.YMin < v.YMax
}

func httpGetWithRetry(ctx context.Context, client *http.Client, rawURL string) ([]byte, error) {
	var lastErr error
	for attempt := range 5 {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, rawURL, nil)
		if err != nil {
			return nil, err
		}
		req.Header.Set("User-Agent", "RideAtlas/1.0 (static route previews)")
		resp, err := client.Do(req)
		if err == nil {
			data, readErr := io.ReadAll(io.LimitReader(resp.Body, 16<<20))
			_ = resp.Body.Close()
			if readErr == nil && resp.StatusCode >= 200 && resp.StatusCode < 300 {
				return data, nil
			}
			if readErr != nil {
				lastErr = readErr
			} else {
				lastErr = fmt.Errorf("HTTP %d from %s", resp.StatusCode, rawURL)
				if resp.StatusCode != http.StatusTooManyRequests && resp.StatusCode < 500 {
					return nil, lastErr
				}
			}
		} else {
			lastErr = err
		}
		if attempt < 4 {
			t := time.NewTimer(time.Second << attempt)
			select {
			case <-ctx.Done():
				t.Stop()
				return nil, ctx.Err()
			case <-t.C:
			}
		}
	}
	return nil, lastErr
}

func cacheKeyRoute(coords [][2]float64, colorHex, title string, distance float64, regionShort string) string {
	h := sha256.New()
	writeU32LE(h, RendererVersion)
	h.Write([]byte("\x00route\x00"))
	hashStr(h, strings.TrimPrefix(colorHex, "#"))
	hashStr(h, title)
	hashStr(h, regionShort)
	writeF64LE(h, distance)
	writeU64LE(h, uint64(len(coords)))
	for _, c := range coords {
		writeF64LE(h, c[0])
		writeF64LE(h, c[1])
	}
	return hex.EncodeToString(h.Sum(nil))
}

func cacheKeyOverview(routes []RoutePreviewInput, regionShort string) string {
	h := sha256.New()
	writeU32LE(h, RendererVersion)
	h.Write([]byte("\x00overview\x00"))
	hashStr(h, regionShort)
	writeU64LE(h, uint64(len(routes)))
	for _, r := range routes {
		hashStr(h, strings.TrimPrefix(r.Color, "#"))
		writeU64LE(h, uint64(len(r.Coords)))
		for _, c := range r.Coords {
			writeF64LE(h, c[0])
			writeF64LE(h, c[1])
		}
	}
	return hex.EncodeToString(h.Sum(nil))
}

func cacheKeyPlace(coord [2]float64, title, categoryLabel, town string) string {
	h := sha256.New()
	writeU32LE(h, RendererVersion)
	h.Write([]byte("\x00place\x00"))
	writeF64LE(h, coord[0])
	writeF64LE(h, coord[1])
	hashStr(h, title)
	hashStr(h, categoryLabel)
	hashStr(h, town)
	return hex.EncodeToString(h.Sum(nil))
}

func cacheKeyAlerts(routes []RoutePreviewInput, pins []AlertPin, heading, subheading string) string {
	h := sha256.New()
	writeU32LE(h, RendererVersion)
	h.Write([]byte("\x00alerts\x00"))
	hashStr(h, heading)
	hashStr(h, subheading)
	writeU64LE(h, uint64(len(routes)))
	for _, r := range routes {
		hashStr(h, strings.TrimPrefix(r.Color, "#"))
		writeU64LE(h, uint64(len(r.Coords)))
		for _, c := range r.Coords {
			writeF64LE(h, c[0])
			writeF64LE(h, c[1])
		}
	}
	writeU64LE(h, uint64(len(pins)))
	for _, p := range pins {
		writeF64LE(h, p.Coord[0])
		writeF64LE(h, p.Coord[1])
		if p.IsClosure {
			h.Write([]byte{1})
		} else {
			h.Write([]byte{0})
		}
	}
	return hex.EncodeToString(h.Sum(nil))
}

func hashStr(h io.Writer, s string) {
	writeU64LE(h, uint64(len(s)))
	_, _ = h.Write([]byte(s))
}

func writeU32LE(h io.Writer, v uint32) {
	var b [4]byte
	binary.LittleEndian.PutUint32(b[:], v)
	_, _ = h.Write(b[:])
}

func writeU64LE(h io.Writer, v uint64) {
	var b [8]byte
	binary.LittleEndian.PutUint64(b[:], v)
	_, _ = h.Write(b[:])
}

func writeF64LE(h io.Writer, v float64) {
	var b [8]byte
	binary.LittleEndian.PutUint64(b[:], math.Float64bits(v))
	_, _ = h.Write(b[:])
}

func fp12(b []byte) string {
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:6])
}

func formatFloatRust(v float64) string {
	return strconv.FormatFloat(v, 'f', -1, 64)
}

func isBadCoord(lon, lat float64) bool {
	return math.IsNaN(lon) || math.IsNaN(lat) || math.IsInf(lon, 0) || math.IsInf(lat, 0) ||
		math.Abs(lon) > 180 || math.Abs(lat) > 85
}

func toCoordPairs(coords []catalog.Coordinate) [][2]float64 {
	out := make([][2]float64, len(coords))
	for i, c := range coords {
		out[i] = [2]float64{c[0], c[1]}
	}
	return out
}

func parseHexColor(s string, fallback color.NRGBA) color.NRGBA {
	hexStr := strings.TrimPrefix(strings.TrimSpace(s), "#")
	if len(hexStr) != 6 {
		return fallback
	}
	r, err1 := strconv.ParseUint(hexStr[0:2], 16, 8)
	g, err2 := strconv.ParseUint(hexStr[2:4], 16, 8)
	b, err3 := strconv.ParseUint(hexStr[4:6], 16, 8)
	if err1 != nil || err2 != nil || err3 != nil {
		return fallback
	}
	return color.NRGBA{R: uint8(r), G: uint8(g), B: uint8(b), A: 255}
}

func writeFileAtomic(dst string, data []byte) error {
	tmp := dst + ".tmp"
	if err := os.WriteFile(tmp, data, 0o644); err != nil {
		return err
	}
	return os.Rename(tmp, dst)
}
