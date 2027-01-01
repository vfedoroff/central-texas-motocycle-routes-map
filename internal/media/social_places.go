package media

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/fogleman/gg"
	"golang.org/x/image/font"
	"golang.org/x/image/font/opentype"
)

const (
	gnisServiceURL = "https://carto.nationalmap.gov/arcgis/rest/services/geonames/MapServer/3/query"
	maxTownLabels  = 14
)

// Town is a cached GNIS populated place label.
type Town struct {
	Name        string     `json:"name"`
	Coordinates [2]float64 `json:"coordinates"`
}

func loadTowns(ctx context.Context, viewport MapViewport, mapCacheDir string) ([]Town, error) {
	pngPath, _, err := viewport.cachePathsSized(mapCacheDir, exportWidth, exportHeight)
	if err != nil {
		return nil, err
	}
	gnisPath := strings.TrimSuffix(pngPath, filepath.Ext(pngPath)) + ".gnis-v1.json"
	if data, err := os.ReadFile(gnisPath); err == nil {
		var towns []Town
		if err := json.Unmarshal(data, &towns); err == nil {
			return towns, nil
		}
	}

	reqURL := gnisServiceURL + "?" +
		"geometry=" + url.QueryEscape(fmt.Sprintf("%s,%s,%s,%s",
		formatFloatRust(viewport.XMin),
		formatFloatRust(viewport.YMin),
		formatFloatRust(viewport.XMax),
		formatFloatRust(viewport.YMax),
	)) +
		"&geometryType=esriGeometryEnvelope" +
		"&inSR=3857" +
		"&outSR=4326" +
		"&outFields=gaz_name" +
		"&where=" + url.QueryEscape("gaz_name NOT LIKE '%(historical)%'") +
		"&spatialRel=esriSpatialRelIntersects" +
		"&f=json"

	client := &http.Client{Timeout: 45 * time.Second}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, reqURL, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", "RideAtlas/1.0 (static route previews)")
	resp, err := client.Do(req)
	if err != nil {
		return nil, err
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("GNIS query HTTP %d", resp.StatusCode)
	}
	body, err := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
	if err != nil {
		return nil, err
	}

	var parsed struct {
		ExceededTransferLimit bool `json:"exceededTransferLimit"`
		Features              []struct {
			Attributes struct {
				GazName string `json:"gaz_name"`
			} `json:"attributes"`
			Geometry struct {
				X *float64 `json:"x"`
				Y *float64 `json:"y"`
			} `json:"geometry"`
		} `json:"features"`
	}
	if err := json.Unmarshal(body, &parsed); err != nil {
		return nil, err
	}
	if parsed.ExceededTransferLimit {
		return nil, fmt.Errorf("GNIS query exceeded transfer limit")
	}

	seen := make(map[string]struct{})
	towns := make([]Town, 0, len(parsed.Features))
	for _, f := range parsed.Features {
		name := strings.TrimSpace(f.Attributes.GazName)
		if name == "" || len(name) > 480 || f.Geometry.X == nil || f.Geometry.Y == nil {
			continue
		}
		lon, lat := *f.Geometry.X, *f.Geometry.Y
		if math.Abs(lon) > 180 || math.Abs(lat) > 85 || math.IsNaN(lon) || math.IsNaN(lat) {
			continue
		}
		key := strings.ToLower(name) + ":" + strconv.FormatFloat(lon, 'f', 3, 64) + ":" + strconv.FormatFloat(lat, 'f', 3, 64)
		if _, dup := seen[key]; dup {
			continue
		}
		seen[key] = struct{}{}
		towns = append(towns, Town{Name: name, Coordinates: [2]float64{lon, lat}})
	}
	slices.SortFunc(towns, func(a, b Town) int {
		return strings.Compare(a.Name, b.Name)
	})
	if encoded, err := json.Marshal(towns); err == nil {
		_ = writeFileAtomic(gnisPath, encoded)
	}
	return towns, nil
}

type rectBox struct {
	x0, y0, x1, y1 float64
}

func (a rectBox) intersects(b rectBox) bool {
	return a.x0 < b.x1 && a.x1 > b.x0 && a.y0 < b.y1 && a.y1 > b.y0
}

func drawTownsInPanel(dc *gg.Context, parsedFont *opentype.Font, viewport MapViewport, projected [][2]float64, towns []Town, yOffset, panelHeight float64) {
	if len(towns) == 0 {
		return
	}
	face, err := opentype.NewFace(parsedFont, &opentype.FaceOptions{
		Size:    30,
		DPI:     72,
		Hinting: font.HintingFull,
	})
	if err != nil {
		return
	}
	defer func() { _ = face.Close() }()
	dc.SetFontFace(face)

	maxDist := 900.0
	if len(projected) >= 2 {
		maxDist = 240.0
	}

	type candidate struct {
		name string
		x, y float64
		dist float64
	}
	cands := make([]candidate, 0, len(towns))
	for _, t := range towns {
		p := viewport.pixelIn(t.Coordinates, fullCanvasW, panelHeight)
		if p[0] < 30 || p[0] > 2370 || p[1] < 30 || p[1] > panelHeight-40 {
			continue
		}
		dist := pixelDistToPolyline(p, projected)
		if dist <= maxDist {
			cands = append(cands, candidate{name: t.Name, x: p[0], y: p[1], dist: dist})
		}
	}
	slices.SortFunc(cands, func(a, b candidate) int {
		if a.dist < b.dist {
			return -1
		}
		if a.dist > b.dist {
			return 1
		}
		return strings.Compare(a.name, b.name)
	})

	var placed []rectBox
	drawn := 0
	for _, c := range cands {
		if drawn >= maxTownLabels {
			break
		}
		tw, _ := dc.MeasureString(c.name)
		left := math.Min(c.x+18, 2370-tw)
		baseline := c.y + yOffset - 18
		box := rectBox{x0: left - 8, y0: baseline - 38, x1: left + tw + 8, y1: baseline + 12}
		collision := false
		for _, pb := range placed {
			if box.intersects(pb) {
				collision = true
				break
			}
		}
		if collision {
			continue
		}
		placed = append(placed, box)
		drawn++

		// Point marker.
		dc.SetRGB255(255, 255, 255)
		dc.DrawCircle(c.x, c.y+yOffset, 5.0)
		dc.Fill()
		dc.SetRGB255(0x3c, 0x42, 0x41)
		dc.DrawCircle(c.x, c.y+yOffset, 2.5)
		dc.Fill()

		// Halo + text.
		dc.SetRGB255(255, 255, 255)
		for dy := -2; dy <= 2; dy++ {
			for dx := -2; dx <= 2; dx++ {
				if dx != 0 || dy != 0 {
					dc.DrawString(c.name, left+float64(dx), baseline+float64(dy))
				}
			}
		}
		dc.SetRGB255(32, 46, 40)
		dc.DrawString(c.name, left, baseline)
	}
}

func pixelDistToPolyline(p [2]float64, line [][2]float64) float64 {
	if len(line) == 0 {
		return 0
	}
	if len(line) == 1 {
		return math.Hypot(p[0]-line[0][0], p[1]-line[0][1])
	}
	best := math.Inf(1)
	for i := 0; i < len(line)-1; i++ {
		a, b := line[i], line[i+1]
		abx, aby := b[0]-a[0], b[1]-a[1]
		lenSq := abx*abx + aby*aby
		t := 0.0
		if lenSq > 1e-9 {
			t = math.Max(0, math.Min(1, ((p[0]-a[0])*abx+(p[1]-a[1])*aby)/lenSq))
		}
		d := math.Hypot(p[0]-(a[0]+t*abx), p[1]-(a[1]+t*aby))
		if d < best {
			best = d
		}
	}
	return best
}
