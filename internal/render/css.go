package render

import (
	_ "embed"
	"html/template"
	"strings"
	"sync"
)

//go:embed assets/site.css
var SiteCSS []byte

//go:embed assets/404-road-glide.avif
var NotFoundImageAVIF []byte

//go:embed assets/404-road-glide.jpg
var NotFoundImageJPG []byte

var inlineCSSOnce = sync.OnceValue(func() string {
	return minifyCSS(string(SiteCSS))
})

// InlineSiteCSS returns the minified embedded site.css safe for inline <style> tags.
func InlineSiteCSS() template.CSS {
	return template.CSS(inlineCSSOnce())
}

func minifyCSS(raw string) string {
	// Strip /* ... */ comments.
	var stripped strings.Builder
	stripped.Grow(len(raw))
	for i := 0; i < len(raw); {
		if i+1 < len(raw) && raw[i] == '/' && raw[i+1] == '*' {
			end := strings.Index(raw[i+2:], "*/")
			if end < 0 {
				break
			}
			i += 2 + end + 2
			continue
		}
		stripped.WriteByte(raw[i])
		i++
	}

	var out strings.Builder
	out.Grow(stripped.Len())
	first := true
	for line := range strings.SplitSeq(stripped.String(), "\n") {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" {
			continue
		}
		collapsed := collapseHorizontalWS(trimmed)
		if !first {
			out.WriteByte('\n')
		}
		out.WriteString(collapsed)
		first = false
	}
	return out.String()
}

func collapseHorizontalWS(s string) string {
	var b strings.Builder
	b.Grow(len(s))
	inSpace := false
	for i := range len(s) {
		c := s[i]
		if c == ' ' || c == '\t' {
			if !inSpace {
				b.WriteByte(' ')
				inSpace = true
			}
			continue
		}
		inSpace = false
		b.WriteByte(c)
	}
	return b.String()
}
