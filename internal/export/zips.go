package export

import (
	"archive/zip"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"time"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

const (
	// CensusZCTAYear is the Census Gazetteer ZCTA vintage used for offline ZIP lookup.
	CensusZCTAYear    = "2023"
	censusZCTAURL     = "https://www2.census.gov/geo/docs/maps-data/data/gazetteer/2023_Gazetteer/2023_Gaz_zcta_national.zip"
	censusZIPFile     = "2023_Gaz_zcta_national.zip"
	txZipsJSONFile    = "tx-zips-2023.json"
	txZipsMetaFile    = "tx-zips-2023.meta.json"
	allZipsJSONPrefix = "zips-"
)

// ZipsMetadata records provenance for the ZIP centroid table in build-info.json.
type ZipsMetadata struct {
	DatasetYear string `json:"dataset_year"`
	FetchedOn   string `json:"fetched_on"`
	SourceURL   string `json:"source_url,omitempty"`
}

type zipPrefixRule struct {
	isRange bool
	exact   string
	lo      int
	hi      int
	width   int
}

func parseZipPrefixRules(activeStates []model.StateConfig) []zipPrefixRule {
	var rules []zipPrefixRule
	for _, st := range activeStates {
		for _, raw := range st.ZipPrefixes {
			p := strings.TrimSpace(raw)
			if p == "" {
				continue
			}
			if loStr, hiStr, ok := strings.Cut(p, "-"); ok {
				lo, err1 := strconv.Atoi(strings.TrimSpace(loStr))
				hi, err2 := strconv.Atoi(strings.TrimSpace(hiStr))
				if err1 == nil && err2 == nil && lo <= hi {
					rules = append(rules, zipPrefixRule{
						isRange: true,
						lo:      lo,
						hi:      hi,
						width:   len(strings.TrimSpace(loStr)),
					})
				}
				continue
			}
			rules = append(rules, zipPrefixRule{exact: p})
		}
	}
	if len(rules) == 0 {
		// Default Texas prefixes.
		return []zipPrefixRule{
			{exact: "733"},
			{isRange: true, lo: 750, hi: 799, width: 3},
			{exact: "885"},
		}
	}
	return rules
}

// MatchesZipPrefixes reports whether a 5-digit ZIP code matches any active state prefix rule.
func MatchesZipPrefixes(zipCode string, activeStates []model.StateConfig) bool {
	if len(zipCode) != 5 || !isAllDigits(zipCode) {
		return false
	}
	rules := parseZipPrefixRules(activeStates)
	for _, r := range rules {
		if !r.isRange {
			if strings.HasPrefix(zipCode, r.exact) {
				return true
			}
			continue
		}
		if r.width > 0 && r.width <= 5 {
			prefixVal, err := strconv.Atoi(zipCode[:r.width])
			if err == nil && prefixVal >= r.lo && prefixVal <= r.hi {
				return true
			}
		}
	}
	return false
}

func isTexasOnly(activeStates []model.StateConfig) bool {
	if len(activeStates) == 0 {
		return true
	}
	return len(activeStates) == 1 && strings.EqualFold(activeStates[0].Code, "tx")
}

// EnsureZipsCache returns cached ZIP centroid JSON bytes filtered to active states' zip_prefixes.
// Reuses .cache/census-zips/tx-zips-2023.json offline-first when Texas is the only active state.
func EnsureZipsCache(ctx context.Context, cacheDir string, activeStates []model.StateConfig) ([]byte, ZipsMetadata, error) {
	if err := os.MkdirAll(cacheDir, 0o755); err != nil {
		return nil, ZipsMetadata{}, fmt.Errorf("create zips cache dir: %w", err)
	}

	txOnly := isTexasOnly(activeStates)
	jsonName := txZipsJSONFile
	metaName := txZipsMetaFile
	if !txOnly {
		codes := make([]string, 0, len(activeStates))
		for _, s := range activeStates {
			codes = append(codes, strings.ToLower(s.Code))
		}
		slices.Sort(codes)
		jsonName = allZipsJSONPrefix + strings.Join(codes, "-") + "-" + CensusZCTAYear + ".json"
		metaName = strings.TrimSuffix(jsonName, ".json") + ".meta.json"
	}

	jsonPath := filepath.Join(cacheDir, jsonName)
	metaPath := filepath.Join(cacheDir, metaName)

	if data, err := os.ReadFile(jsonPath); err == nil && len(data) > 2 {
		meta := readOrInferZipsMeta(metaPath, jsonPath)
		return data, meta, nil
	}

	zipPath := filepath.Join(cacheDir, censusZIPFile)
	if _, err := os.Stat(zipPath); err != nil {
		if err := downloadFileAtomic(ctx, censusZCTAURL, zipPath); err != nil {
			return nil, ZipsMetadata{}, fmt.Errorf("download census ZCTA zip: %w", err)
		}
	}

	tsvData, err := extractFirstTXTFromZip(zipPath)
	if err != nil {
		return nil, ZipsMetadata{}, fmt.Errorf("extract census ZCTA tsv: %w", err)
	}

	table, err := parseZCTATable(tsvData, activeStates)
	if err != nil {
		return nil, ZipsMetadata{}, err
	}
	encoded, err := json.Marshal(table)
	if err != nil {
		return nil, ZipsMetadata{}, err
	}
	if err := writeFileAtomic(jsonPath, encoded); err != nil {
		return nil, ZipsMetadata{}, err
	}

	meta := ZipsMetadata{
		DatasetYear: CensusZCTAYear,
		FetchedOn:   time.Now().UTC().Format(time.DateOnly),
		SourceURL:   censusZCTAURL,
	}
	if metaBytes, err := json.MarshalIndent(meta, "", "  "); err == nil {
		_ = writeFileAtomic(metaPath, metaBytes)
	}
	return encoded, meta, nil
}

func readOrInferZipsMeta(metaPath, jsonPath string) ZipsMetadata {
	if raw, err := os.ReadFile(metaPath); err == nil {
		var meta ZipsMetadata
		if err := json.Unmarshal(raw, &meta); err == nil && meta.DatasetYear != "" {
			return meta
		}
	}
	fetched := time.Now().UTC().Format(time.DateOnly)
	if info, err := os.Stat(jsonPath); err == nil {
		fetched = info.ModTime().UTC().Format(time.DateOnly)
	}
	return ZipsMetadata{
		DatasetYear: CensusZCTAYear,
		FetchedOn:   fetched,
		SourceURL:   censusZCTAURL,
	}
}

func extractFirstTXTFromZip(zipPath string) ([]byte, error) {
	zr, err := zip.OpenReader(zipPath)
	if err != nil {
		return nil, err
	}
	defer func() { _ = zr.Close() }()
	for _, f := range zr.File {
		if strings.HasSuffix(strings.ToLower(f.Name), ".txt") {
			rc, err := f.Open()
			if err != nil {
				return nil, err
			}
			data, readErr := io.ReadAll(rc)
			_ = rc.Close()
			return data, readErr
		}
	}
	return nil, fmt.Errorf("no .txt file found inside %s", zipPath)
}

func parseZCTATable(tsv []byte, activeStates []model.StateConfig) (map[string][2]float64, error) {
	lines := bytes.Split(tsv, []byte("\n"))
	if len(lines) < 2 {
		return nil, fmt.Errorf("census ZCTA TSV is empty")
	}
	headers := strings.Split(strings.TrimSpace(string(lines[0])), "\t")
	geoidIdx, latIdx, lonIdx := -1, -1, -1
	for i, h := range headers {
		switch strings.TrimSpace(h) {
		case "GEOID":
			geoidIdx = i
		case "INTPTLAT":
			latIdx = i
		case "INTPTLONG":
			lonIdx = i
		}
	}
	if geoidIdx < 0 || latIdx < 0 || lonIdx < 0 {
		return nil, fmt.Errorf("census ZCTA TSV missing required columns")
	}

	out := make(map[string][2]float64)
	for _, line := range lines[1:] {
		if len(bytes.TrimSpace(line)) == 0 {
			continue
		}
		cols := strings.Split(string(line), "\t")
		if len(cols) <= max(geoidIdx, latIdx, lonIdx) {
			continue
		}
		zipCode := strings.TrimSpace(cols[geoidIdx])
		if !MatchesZipPrefixes(zipCode, activeStates) {
			continue
		}
		lat, err1 := strconv.ParseFloat(strings.TrimSpace(cols[latIdx]), 64)
		lon, err2 := strconv.ParseFloat(strings.TrimSpace(cols[lonIdx]), 64)
		if err1 != nil || err2 != nil {
			continue
		}
		out[zipCode] = [2]float64{round4(lon), round4(lat)}
	}
	return out, nil
}

func downloadFileAtomic(ctx context.Context, rawURL, dstPath string) error {
	client := &http.Client{Timeout: 60 * time.Second}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, rawURL, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "RideAtlas/0.1 (+https://ride.v79tx.com)")
	resp, err := client.Do(req)
	if err != nil {
		return err
	}
	defer func() { _ = resp.Body.Close() }()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("HTTP %d from %s", resp.StatusCode, rawURL)
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, 64<<20))
	if err != nil {
		return err
	}
	return writeFileAtomic(dstPath, data)
}

func writeFileAtomic(dstPath string, data []byte) error {
	tmpPath := dstPath + ".tmp"
	if err := os.WriteFile(tmpPath, data, 0o644); err != nil {
		return err
	}
	return os.Rename(tmpPath, dstPath)
}

func round4(v float64) float64 {
	return math.Round(v*10000.0) / 10000.0
}
