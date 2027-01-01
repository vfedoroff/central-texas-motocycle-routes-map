package render

import (
	"bytes"
	"encoding/json"
	"fmt"
	"html"
	"net/url"
	"strings"
	"unicode"

	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/ast"
	ghtml "github.com/yuin/goldmark/renderer/html"
	"github.com/yuin/goldmark/text"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/catalog"
)

// IsSafeLink allows credential-free http/https URLs and root-relative paths (excluding //).
func IsSafeLink(raw string) bool {
	trimmed := strings.TrimSpace(raw)
	low := strings.ToLower(trimmed)
	if strings.HasPrefix(low, "javascript:") || strings.HasPrefix(low, "data:") || strings.HasPrefix(low, "vbscript:") {
		return false
	}
	if strings.HasPrefix(trimmed, "//") {
		return false
	}
	if strings.HasPrefix(trimmed, "/") {
		return true
	}
	parsed, err := url.Parse(trimmed)
	if err != nil {
		return false
	}
	if parsed.Scheme != "http" && parsed.Scheme != "https" {
		return false
	}
	if parsed.User != nil {
		return false
	}
	return true
}

var safeMarkdown = goldmark.New(
	goldmark.WithRendererOptions(
		ghtml.WithHardWraps(),
	),
)

// Markdown converts Markdown to safe HTML:
// drops raw HTML blocks/inlines, drops images, and sanitizes unsafe link destinations to "#".
func Markdown(input string) string {
	src := []byte(input)
	doc := safeMarkdown.Parser().Parse(text.NewReader(src))

	// Walk AST to drop raw HTML, images, and rewrite unsafe link destinations.
	var toRemove []ast.Node
	_ = ast.Walk(doc, func(n ast.Node, entering bool) (ast.WalkStatus, error) {
		if !entering {
			return ast.WalkContinue, nil
		}
		switch node := n.(type) {
		case *ast.RawHTML, *ast.HTMLBlock, *ast.Image:
			toRemove = append(toRemove, node)
			return ast.WalkSkipChildren, nil
		case *ast.Link:
			if !IsSafeLink(string(node.Destination)) {
				node.Destination = []byte("#")
			}
		case *ast.AutoLink:
			if !IsSafeLink(string(node.URL(src))) {
				toRemove = append(toRemove, node)
			}
		}
		return ast.WalkContinue, nil
	})
	for _, n := range toRemove {
		if p := n.Parent(); p != nil {
			p.RemoveChild(p, n)
		}
	}

	var buf bytes.Buffer
	r := safeMarkdown.Renderer()
	if err := r.Render(&buf, src, doc); err != nil {
		return html.EscapeString(input)
	}
	return buf.String()
}

// StripMarkdownInline strips emphasis markers (* and **) and collapses whitespace.
func StripMarkdownInline(input string) string {
	if input == "" {
		return ""
	}
	noStars := strings.ReplaceAll(input, "*", "")
	return strings.Join(strings.Fields(noStars), " ")
}

// FormatRideTime formats minutes into "~1 hr 15 min".
func FormatRideTime(minutes *uint32) string {
	if minutes == nil {
		return ""
	}
	m := *minutes
	hrs, rem := m/60, m%60
	switch {
	case hrs == 0:
		return fmt.Sprintf("~%d min", rem)
	case rem == 0:
		return fmt.Sprintf("~%d hr", hrs)
	default:
		return fmt.Sprintf("~%d hr %d min", hrs, rem)
	}
}

// FormatHumanDate formats YYYY-MM-DD as "December 23, 2026".
func FormatHumanDate(iso string) string {
	parts := strings.Split(strings.TrimSpace(iso), "-")
	if len(parts) != 3 {
		return iso
	}
	months := [...]string{
		"January", "February", "March", "April", "May", "June",
		"July", "August", "September", "October", "November", "December",
	}
	var m, d int
	if _, err := fmt.Sscanf(parts[1], "%d", &m); err != nil || m < 1 || m > 12 {
		return iso
	}
	if _, err := fmt.Sscanf(parts[2], "%d", &d); err != nil || d < 1 || d > 31 {
		return iso
	}
	return fmt.Sprintf("%s %d, %s", months[m-1], d, parts[0])
}

// ComputeReadingTimeMin estimates reading time at 200 wpm (minimum 1 min).
func ComputeReadingTimeMin(markdown string) uint32 {
	words := len(strings.Fields(markdown))
	if words <= 1 {
		return 1
	}
	return uint32((words + 199) / 200)
}

// ShortenVia compacts long via road lists for route cards.
func ShortenVia(via string) string {
	trimmed := strings.TrimSpace(via)
	if trimmed == "" {
		return ""
	}
	sep := "→"
	if strings.Contains(trimmed, "->") {
		sep = "->"
	}
	rawParts := strings.Split(trimmed, sep)
	parts := make([]string, 0, len(rawParts))
	for _, p := range rawParts {
		if t := strings.TrimSpace(p); t != "" {
			parts = append(parts, t)
		}
	}
	truncated := len(parts) > 3
	if truncated {
		parts = parts[:3]
	}
	joined := strings.Join(parts, " → ")
	runes := []rune(joined)
	if len(runes) > 65 {
		cut := string(runes[:62])
		if pos := strings.LastIndex(cut, " "); pos > 25 {
			cut = cut[:pos]
		}
		return cut + "…"
	}
	if truncated {
		return joined + "…"
	}
	return joined
}

// SlugifyCategory creates a lowercase kebab-case slug from a category label.
func SlugifyCategory(label string) string {
	var b strings.Builder
	prevDash := false
	for _, r := range label {
		if (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') {
			b.WriteRune(unicode.ToLower(r))
			prevDash = false
		} else if !prevDash && b.Len() > 0 {
			b.WriteByte('-')
			prevDash = true
		}
	}
	s := b.String()
	return strings.TrimSuffix(s, "-")
}

// PlaceCategoryLabel returns the display label for a place category.
func PlaceCategoryLabel(cat catalog.PlaceCategory) string {
	switch cat {
	case catalog.PlaceCategoryViewpoint:
		return "Viewpoint"
	case catalog.PlaceCategoryFood:
		return "Food & Drink"
	case catalog.PlaceCategoryLandmark:
		return "Landmark"
	case catalog.PlaceCategoryStop:
		return "Stop"
	case catalog.PlaceCategoryNature:
		return "Nature"
	case catalog.PlaceCategoryHistory:
		return "History"
	case catalog.PlaceCategoryFilm:
		return "Film Locations"
	default:
		return "Other"
	}
}

// CategoryBadgeColor returns the pill background hex for known categories or falls back to routeColor.
func CategoryBadgeColor(category, routeColor string) string {
	switch category {
	case "Twisties & Canyons":
		return "#b91c1c"
	case "Lakes & Rivers":
		return "#1d4ed8"
	case "German Towns & Culture":
		return "#7e22ce"
	case "Plains & Ranchlands":
		return "#15803d"
	case "Dirt Roads":
		return "#9a3412"
	default:
		if strings.TrimSpace(routeColor) != "" {
			return routeColor
		}
		return "#334155"
	}
}

// SerializeJSONLD marshals v as compact JSON escaping "</" as "<\/".
func SerializeJSONLD(v any) string {
	data, err := json.Marshal(v)
	if err != nil {
		return "{}"
	}
	return strings.ReplaceAll(string(data), "</", `<\/`)
}

// SerializeInlineJSON marshals v safely for embedding in <script type="application/json">.
func SerializeInlineJSON(v any) string {
	return SerializeJSONLD(v)
}

// OGImageMIME infers og:image:type from URL extension (defaulting to image/jpeg per Phase 0.1).
func OGImageMIME(rawURL string) string {
	if strings.HasSuffix(strings.ToLower(strings.TrimSpace(rawURL)), ".png") {
		return "image/png"
	}
	return "image/jpeg"
}
