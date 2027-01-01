package sitebuild

import (
	"encoding/json"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
)

var (
	headTagRE    = regexp.MustCompile(`(?is)<head[^>]*>(.*?)</head>`)
	metaTagRE    = regexp.MustCompile(`(?is)<meta\b[^>]*>`)
	titleTagRE   = regexp.MustCompile(`(?is)<title[^>]*>.*?</title>`)
	catalogCfgRE = regexp.MustCompile(`(?is)<script[^>]*id=["']catalog-config["'][^>]*>.*?</script>`)
	attrURLRE    = regexp.MustCompile(`(?i)\b(?:src|href)\s*=\s*["']([^"']+)["']`)
	cssLinkTagRE = regexp.MustCompile(`(?i)<link\b[^>]*rel=["']stylesheet["'][^>]*href=["'](/app/[^"']+\.css)["'][^>]*>`)
	validSegRE   = regexp.MustCompile(`^[A-Za-z0-9\-_.]+$`)
)

// UIAssets describes the composed /app/ bundle extracted from web/map's build output.
type UIAssets struct {
	HeadAssets         string
	NonBlockingHead    string
	WidgetsScriptURL   string
	AnalyticsScriptURL string
	AppURLs            []string
}

// AppManifest mirrors dist/app/manifest.json.
type AppManifest struct {
	SchemaVersion uint32   `json:"schema_version"`
	CSS           []string `json:"css"`
	Scripts       []string `json:"scripts"`
	Wasm          []string `json:"wasm"`
	Assets        []string `json:"assets"`
}

// ComposeUI copies the built Vite UI bundle into staging/app/, writes app/manifest.json,
// validates all /app/ references, and discovers fingerprinted script URLs.
func ComposeUI(canonRoot, uiDir string, staging *StagingDir) (UIAssets, error) {
	resolvedUI := uiDir
	if !filepath.IsAbs(resolvedUI) {
		resolvedUI = filepath.Join(canonRoot, resolvedUI)
	}
	info, err := os.Lstat(resolvedUI)
	if err != nil {
		return UIAssets{}, fmt.Errorf("stat ui-dir %s: %w", resolvedUI, err)
	}
	if info.Mode()&os.ModeSymlink != 0 {
		return UIAssets{}, fmt.Errorf("ui-dir %s must not be a symlink", resolvedUI)
	}
	canonUI, err := filepath.EvalSymlinks(resolvedUI)
	if err != nil {
		return UIAssets{}, fmt.Errorf("canonicalize ui-dir: %w", err)
	}
	if !strings.HasPrefix(canonUI, canonRoot+string(os.PathSeparator)) && canonUI != canonRoot {
		return UIAssets{}, fmt.Errorf("ui-dir %s must reside inside repo root %s", canonUI, canonRoot)
	}

	indexBytes, err := os.ReadFile(filepath.Join(canonUI, "index.html"))
	if err != nil {
		return UIAssets{}, fmt.Errorf("read ui-dir index.html: %w", err)
	}
	headMatch := headTagRE.FindStringSubmatch(string(indexBytes))
	if len(headMatch) < 2 {
		return UIAssets{}, fmt.Errorf("ui-dir index.html missing <head> section")
	}
	head := headMatch[1]
	head = metaTagRE.ReplaceAllString(head, "")
	head = titleTagRE.ReplaceAllString(head, "")
	head = catalogCfgRE.ReplaceAllString(head, "")
	head = strings.TrimSpace(head)

	appDir := filepath.Join(staging.StagingPath, "app")
	if err := os.MkdirAll(appDir, 0o755); err != nil {
		return UIAssets{}, err
	}

	var assets []string
	var cssFiles, scriptFiles, wasmFiles []string
	var widgetsURL, analyticsURL string
	err = filepath.WalkDir(canonUI, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if p == canonUI {
			return nil
		}
		if d.Type()&os.ModeSymlink != 0 {
			return fmt.Errorf("symlink rejected inside ui-dir: %s", p)
		}
		rel, err := filepath.Rel(canonUI, p)
		if err != nil {
			return err
		}
		relSlash := filepath.ToSlash(rel)
		if relSlash == "index.html" {
			return nil
		}
		if relSlash == "manifest.json" {
			return fmt.Errorf("ui-dir must not already contain manifest.json")
		}
		dst := filepath.Join(appDir, rel)
		if d.IsDir() {
			return os.MkdirAll(dst, 0o755)
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
			return err
		}
		if err := os.WriteFile(dst, data, 0o644); err != nil {
			return err
		}
		urlPath := "/app/" + relSlash
		assets = append(assets, urlPath)
		low := strings.ToLower(relSlash)
		switch {
		case strings.HasSuffix(low, ".css"):
			cssFiles = append(cssFiles, urlPath)
		case strings.HasSuffix(low, ".js") || strings.HasSuffix(low, ".mjs"):
			scriptFiles = append(scriptFiles, urlPath)
		case strings.HasSuffix(low, ".wasm"):
			wasmFiles = append(wasmFiles, urlPath)
		}
		base := filepath.Base(relSlash)
		if strings.HasPrefix(base, "site-widgets-") && strings.HasSuffix(base, ".js") {
			widgetsURL = urlPath
			_ = os.WriteFile(filepath.Join(appDir, "site-widgets.js"), data, 0o644)
			assets = append(assets, "/app/site-widgets.js")
		}
		if strings.HasPrefix(base, "analytics-adapter-") && strings.HasSuffix(base, ".js") {
			analyticsURL = urlPath
			_ = os.WriteFile(filepath.Join(appDir, "analytics-adapter.js"), data, 0o644)
			assets = append(assets, "/app/analytics-adapter.js")
		}
		return nil
	})
	if err != nil {
		return UIAssets{}, err
	}

	// Validate referenced /app/ URLs in extracted head assets.
	var sawJS, sawCSS bool
	for _, m := range attrURLRE.FindAllStringSubmatch(head, -1) {
		u := m[1]
		if !strings.HasPrefix(u, "/app/") {
			return UIAssets{}, fmt.Errorf("unexpected non-/app/ reference in ui-dir head: %q", u)
		}
		rest := strings.TrimPrefix(u, "/app/")
		for _, seg := range strings.Split(rest, "/") {
			if seg == "" || seg == "." || seg == ".." || !validSegRE.MatchString(seg) {
				return UIAssets{}, fmt.Errorf("invalid path segment in ui-dir reference %q", u)
			}
		}
		full := filepath.Join(appDir, filepath.FromSlash(rest))
		if !fileExists(full) {
			return UIAssets{}, fmt.Errorf("missing ui-dir asset referenced by head: %s", u)
		}
		if strings.HasSuffix(strings.ToLower(u), ".js") || strings.HasSuffix(strings.ToLower(u), ".mjs") {
			sawJS = true
		}
		if strings.HasSuffix(strings.ToLower(u), ".css") {
			sawCSS = true
		}
	}
	if !sawJS || !sawCSS {
		return UIAssets{}, fmt.Errorf("ui-dir head assets must reference at least one .js and one .css file")
	}

	slices.Sort(assets)
	assets = slices.Compact(assets)
	slices.Sort(cssFiles)
	slices.Sort(scriptFiles)
	slices.Sort(wasmFiles)

	manifest := AppManifest{
		SchemaVersion: 1,
		CSS:           nonNilSlice(cssFiles),
		Scripts:       nonNilSlice(scriptFiles),
		Wasm:          nonNilSlice(wasmFiles),
		Assets:        nonNilSlice(assets),
	}
	manifestBytes, err := json.MarshalIndent(manifest, "", "  ")
	if err != nil {
		return UIAssets{}, err
	}
	if err := staging.writeFile("app/manifest.json", append(manifestBytes, '\n')); err != nil {
		return UIAssets{}, err
	}
	assets = append(assets, "/app/manifest.json")
	slices.Sort(assets)

	return UIAssets{
		HeadAssets:         head,
		NonBlockingHead:    makeStylesheetsNonBlocking(head),
		WidgetsScriptURL:   widgetsURL,
		AnalyticsScriptURL: analyticsURL,
		AppURLs:            assets,
	}, nil
}

func makeStylesheetsNonBlocking(head string) string {
	return cssLinkTagRE.ReplaceAllStringFunc(head, func(tag string) string {
		m := cssLinkTagRE.FindStringSubmatch(tag)
		if len(m) < 2 {
			return tag
		}
		href := m[1]
		return fmt.Sprintf(`<link rel="stylesheet" href="%s" media="print" onload="this.media='all'"><noscript><link rel="stylesheet" href="%s"></noscript>`, href, href)
	})
}

// RewriteHTMLScriptURLs replaces unhashed /app/site-widgets.js and /app/analytics-adapter.js
// script tags with their fingerprinted filenames across all staged HTML files.
func RewriteHTMLScriptURLs(stagingRoot string, ui UIAssets) error {
	if ui.WidgetsScriptURL == "" && ui.AnalyticsScriptURL == "" {
		return nil
	}
	return filepath.WalkDir(stagingRoot, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(strings.ToLower(d.Name()), ".html") {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		s := string(data)
		changed := false
		if ui.WidgetsScriptURL != "" && strings.Contains(s, `src="/app/site-widgets.js"`) {
			s = strings.ReplaceAll(s, `src="/app/site-widgets.js"`, fmt.Sprintf(`src="%s"`, ui.WidgetsScriptURL))
			changed = true
		}
		if ui.AnalyticsScriptURL != "" && strings.Contains(s, `src="/app/analytics-adapter.js"`) {
			s = strings.ReplaceAll(s, `src="/app/analytics-adapter.js"`, fmt.Sprintf(`src="%s"`, ui.AnalyticsScriptURL))
			changed = true
		}
		if changed {
			return os.WriteFile(p, []byte(s), 0o644)
		}
		return nil
	})
}

func nonNilSlice(s []string) []string {
	if s == nil {
		return []string{}
	}
	return s
}
