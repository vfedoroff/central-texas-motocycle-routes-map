package render

import (
	"crypto/sha256"
	_ "embed"
	"encoding/hex"
	"strings"
	"sync"
)

//go:embed assets/site.css
var SiteCSS []byte

//go:embed assets/404-road-glide.avif
var NotFoundImageAVIF []byte

//go:embed assets/404-road-glide.jpg
var NotFoundImageJPG []byte

var (
	minifiedCSSOnce = sync.OnceValue(func() []byte {
		return []byte(minifyCSS(string(SiteCSS)))
	})
	siteCSSFileOnce = sync.OnceValue(func() string {
		sum := sha256.Sum256(minifiedCSSOnce())
		return "site." + hex.EncodeToString(sum[:6]) + ".css"
	})
)

// MinifiedSiteCSS returns the cached minified bytes of the embedded site.css.
func MinifiedSiteCSS() []byte {
	return minifiedCSSOnce()
}

// SiteCSSFilename returns the content-hashed filename for minified site.css.
func SiteCSSFilename() string {
	return siteCSSFileOnce()
}

// SiteCSSURL returns the root-relative URL for the hashed minified site stylesheet.
func SiteCSSURL() string {
	return "/static/" + SiteCSSFilename()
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
