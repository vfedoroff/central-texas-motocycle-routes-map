package enrich

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"slices"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

const (
	elevationSource       = "USGS NED 10m (OpenTopoData)"
	openTopoDataURL       = "https://api.opentopodata.org/v1/ned10m"
	maxSamplePoints       = 200
	minSampleStepM        = 250.0
	openTopoDataBatchSize = 100
	openTopoDataDelay     = 1150 * time.Millisecond
	feetPerMeter          = 3.28084
	elevationHysteresisFt = 15.0
	gradeWindowM          = 250.0
	profileTargetPoints   = 80
	earthRadiusM          = 6371008.8
)

// TrackSample is a sampled distance (in miles) and coordinate along a route polyline.
type TrackSample struct {
	DistanceMi float64
	Coord      catalog.Coordinate
}

// GeometrySHA256 returns the deterministic SHA-256 hex digest of a route polyline.
func GeometrySHA256(coords []catalog.Coordinate) string {
	h := sha256.New()
	for _, c := range coords {
		_, _ = fmt.Fprintf(h, "%.6f,%.6f;", c[0], c[1])
	}
	return hex.EncodeToString(h.Sum(nil))
}

// HaversineM computes the great-circle distance in meters between two [lon, lat] coordinates.
func HaversineM(a, b catalog.Coordinate) float64 {
	lat1 := a[1] * math.Pi / 180.0
	lat2 := b[1] * math.Pi / 180.0
	dLat := (b[1] - a[1]) * math.Pi / 180.0
	dLon := (b[0] - a[0]) * math.Pi / 180.0
	sLat := math.Sin(dLat / 2.0)
	sLon := math.Sin(dLon / 2.0)
	h := sLat*sLat + math.Cos(lat1)*math.Cos(lat2)*sLon*sLon
	return 2.0 * earthRadiusM * math.Asin(math.Min(1.0, math.Sqrt(h)))
}

// SampleAlongTrack returns evenly spaced samples along coords, always including start and end vertices.
func SampleAlongTrack(coords []catalog.Coordinate, maxPts int, minStepM float64) []TrackSample {
	if len(coords) == 0 {
		return nil
	}
	if len(coords) == 1 {
		return []TrackSample{{DistanceMi: 0, Coord: coords[0]}}
	}
	if maxPts < 2 {
		maxPts = 2
	}

	cum := make([]float64, len(coords))
	for i := 1; i < len(coords); i++ {
		cum[i] = cum[i-1] + HaversineM(coords[i-1], coords[i])
	}
	totalM := cum[len(cum)-1]
	if totalM <= 0 {
		return []TrackSample{{DistanceMi: 0, Coord: coords[0]}}
	}

	stepM := math.Max(totalM/float64(maxPts-1), minStepM)
	samples := make([]TrackSample, 0, min(maxPts, int(totalM/stepM)+2))
	seg := 0
	for d := 0.0; d < totalM; d += stepM {
		for seg+1 < len(cum) && cum[seg+1] < d {
			seg++
		}
		if seg+1 >= len(cum) {
			break
		}
		span := cum[seg+1] - cum[seg]
		t := 0.0
		if span > 1e-9 {
			t = (d - cum[seg]) / span
		}
		lon := coords[seg][0] + t*(coords[seg+1][0]-coords[seg][0])
		lat := coords[seg][1] + t*(coords[seg+1][1]-coords[seg][1])
		samples = append(samples, TrackSample{
			DistanceMi: d / metersPerMile,
			Coord:      catalog.Coordinate{lon, lat},
		})
	}
	endMi := totalM / metersPerMile
	last := coords[len(coords)-1]
	if len(samples) == 0 || endMi-samples[len(samples)-1].DistanceMi > 1e-5 {
		samples = append(samples, TrackSample{DistanceMi: endMi, Coord: last})
	}
	return samples
}

// ComputeRouteElevation converts elevation samples (distanceMi, elevationM) into RouteElevation.
func ComputeRouteElevation(samplesM [][2]float64, totalMi float64, updatedOn string) *catalog.RouteElevation {
	if len(samplesM) < 2 || totalMi <= 0.05 {
		return nil
	}

	rawFt := make([]float64, len(samplesM))
	for i, s := range samplesM {
		rawFt[i] = s[1] * feetPerMeter
	}

	// 3-point weighted smoothing [0.25, 0.5, 0.25] preserving endpoints.
	smoothFt := make([]float64, len(rawFt))
	smoothFt[0] = rawFt[0]
	smoothFt[len(smoothFt)-1] = rawFt[len(rawFt)-1]
	for i := 1; i < len(rawFt)-1; i++ {
		smoothFt[i] = 0.25*rawFt[i-1] + 0.5*rawFt[i] + 0.25*rawFt[i+1]
	}

	var gainFt, lossFt float64
	anchor := smoothFt[0]
	minFt := smoothFt[0]
	maxFt := smoothFt[0]
	minIdx, maxIdx := 0, 0
	for i, e := range smoothFt {
		if e < minFt {
			minFt = e
			minIdx = i
		}
		if e > maxFt {
			maxFt = e
			maxIdx = i
		}
		diff := e - anchor
		if diff >= elevationHysteresisFt {
			gainFt += diff
			anchor = e
		} else if diff <= -elevationHysteresisFt {
			lossFt += -diff
			anchor = e
		}
	}

	maxGradePct := 0.0
	for i := range samplesM {
		for j := i + 1; j < len(samplesM); j++ {
			dxM := (samplesM[j][0] - samplesM[i][0]) * metersPerMile
			if dxM < gradeWindowM {
				continue
			}
			if dxM >= gradeWindowM*0.9 {
				dzM := math.Abs(smoothFt[j]-smoothFt[i]) / feetPerMeter
				grade := (dzM / dxM) * 100.0
				if grade <= 30.0 && grade > maxGradePct {
					maxGradePct = grade
				}
			}
			break
		}
	}

	idxs := make([]int, 0, profileTargetPoints+4)
	if len(samplesM) <= profileTargetPoints {
		for i := range samplesM {
			idxs = append(idxs, i)
		}
	} else {
		for k := range profileTargetPoints {
			idx := (k * (len(samplesM) - 1)) / (profileTargetPoints - 1)
			idxs = append(idxs, idx)
		}
	}
	idxs = append(idxs, minIdx, maxIdx)
	slices.Sort(idxs)
	idxs = slices.Compact(idxs)

	profile := make([]catalog.ElevationSample, 0, len(idxs))
	for _, idx := range idxs {
		profile = append(profile, catalog.ElevationSample{
			DistanceMi:  round1(samplesM[idx][0]),
			ElevationFt: int32(math.Round(smoothFt[idx])),
		})
	}

	gainU := uint32(math.Round(gainFt))
	lossU := uint32(math.Round(lossFt))
	minI := int32(math.Round(minFt))
	maxI := int32(math.Round(maxFt))
	reliefU := uint32(0)
	if maxI > minI {
		reliefU = uint32(maxI - minI)
	}
	return &catalog.RouteElevation{
		GainFt:        gainU,
		LossFt:        lossU,
		GainPerMileFt: round1(float64(gainU) / totalMi),
		MinFt:         minI,
		MaxFt:         maxI,
		ReliefFt:      reliefU,
		MaxGradePct:   round1(maxGradePct),
		Profile:       profile,
		Source:        elevationSource,
		UpdatedOn:     updatedOn,
	}
}

type openTopoResponse struct {
	Status  string `json:"status"`
	Results []struct {
		Elevation *float64 `json:"elevation"`
	} `json:"results"`
}

// FetchRouteElevation queries OpenTopoData NED 10m in batches and computes RouteElevation.
func FetchRouteElevation(ctx context.Context, client *http.Client, endpoint string, coords []catalog.Coordinate, totalMi float64, updatedOn string) (*catalog.RouteElevation, error) {
	if endpoint == "" {
		endpoint = openTopoDataURL
	}
	if client == nil {
		client = &http.Client{Timeout: 45 * time.Second}
	}
	samples := SampleAlongTrack(coords, maxSamplePoints, minSampleStepM)
	if len(samples) < 2 {
		return nil, nil
	}

	samplesM := make([][2]float64, 0, len(samples))
	lastValid := 0.0
	for start := 0; start < len(samples); start += openTopoDataBatchSize {
		end := min(start+openTopoDataBatchSize, len(samples))
		locs := make([]string, 0, end-start)
		for _, s := range samples[start:end] {
			locs = append(locs, fmt.Sprintf("%.5f,%.5f", s.Coord[1], s.Coord[0]))
		}
		reqURL := endpoint + "?locations=" + strings.Join(locs, "|")
		body, err := fetchWithBackoff(ctx, client, reqURL, 5, 1500*time.Millisecond)
		if err != nil {
			return nil, fmt.Errorf("opentopodata batch %d-%d: %w", start, end, err)
		}
		var resp openTopoResponse
		if err := json.Unmarshal(body, &resp); err != nil {
			return nil, fmt.Errorf("decode opentopodata response: %w", err)
		}
		if resp.Status != "OK" {
			return nil, fmt.Errorf("opentopodata status %q", resp.Status)
		}
		for i, s := range samples[start:end] {
			elev := lastValid
			if i < len(resp.Results) && resp.Results[i].Elevation != nil && !math.IsNaN(*resp.Results[i].Elevation) {
				elev = *resp.Results[i].Elevation
				lastValid = elev
			}
			samplesM = append(samplesM, [2]float64{s.DistanceMi, elev})
		}
		if end < len(samples) {
			if err := sleepCtx(ctx, openTopoDataDelay); err != nil {
				return nil, err
			}
		}
	}
	return ComputeRouteElevation(samplesM, totalMi, updatedOn), nil
}

func fetchWithBackoff(ctx context.Context, client *http.Client, reqURL string, maxAttempts int, baseDelay time.Duration) ([]byte, error) {
	var lastErr error
	for attempt := range maxAttempts {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, reqURL, nil)
		if err != nil {
			return nil, err
		}
		req.Header.Set("User-Agent", "RideAtlas/1.0 (https://ride.v79tx.com)")
		resp, err := client.Do(req)
		if err == nil {
			data, readErr := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
			_ = resp.Body.Close()
			if readErr == nil && resp.StatusCode >= 200 && resp.StatusCode < 300 {
				return data, nil
			}
			if readErr != nil {
				lastErr = readErr
			} else {
				lastErr = fmt.Errorf("HTTP %d from %s", resp.StatusCode, reqURL)
				if resp.StatusCode != http.StatusTooManyRequests && resp.StatusCode < 500 {
					return nil, lastErr
				}
			}
		} else {
			lastErr = err
		}
		if attempt+1 < maxAttempts {
			if err := sleepCtx(ctx, baseDelay<<attempt); err != nil {
				return nil, err
			}
		}
	}
	return nil, lastErr
}

func sleepCtx(ctx context.Context, d time.Duration) error {
	t := time.NewTimer(d)
	defer t.Stop()
	select {
	case <-ctx.Done():
		return ctx.Err()
	case <-t.C:
		return nil
	}
}
