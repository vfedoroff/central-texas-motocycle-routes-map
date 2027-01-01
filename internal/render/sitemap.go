package render

import (
	"bytes"
	"encoding/xml"
	"fmt"
	"strings"

	"github.com/vfedoroff/central-texas-motocycle-routes-map/internal/model"
)

// SitemapEntry is a single URL record in sitemap-{code}.xml or sitemap-global.xml.
type SitemapEntry struct {
	Loc     string
	LastMod string
}

// SitemapIndexEntry points to a child sitemap XML file inside sitemap.xml.
type SitemapIndexEntry struct {
	Loc     string
	LastMod string
}

func xmlEscape(s string) string {
	var buf bytes.Buffer
	_ = xml.EscapeText(&buf, []byte(s))
	return buf.String()
}

// RenderSitemapURLSet renders a standard XML sitemap urlset.
func RenderSitemapURLSet(entries []SitemapEntry) string {
	var b strings.Builder
	b.WriteString(`<?xml version="1.0" encoding="UTF-8"?>` + "\n")
	b.WriteString(`<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">` + "\n")
	for _, e := range entries {
		b.WriteString("  <url>\n")
		b.WriteString("    <loc>" + xmlEscape(e.Loc) + "</loc>\n")
		if lm := strings.TrimSpace(e.LastMod); lm != "" {
			b.WriteString("    <lastmod>" + xmlEscape(lm) + "</lastmod>\n")
		}
		b.WriteString("  </url>\n")
	}
	b.WriteString("</urlset>\n")
	return b.String()
}

// RenderStateSitemap renders sitemap-{code}.xml for a single state.
func RenderStateSitemap(entries []SitemapEntry) string {
	return RenderSitemapURLSet(entries)
}

// RenderGlobalSitemap renders sitemap-global.xml for non-state-specific pages and blog posts.
func RenderGlobalSitemap(entries []SitemapEntry) string {
	return RenderSitemapURLSet(entries)
}

// RenderSitemapIndex renders sitemap.xml as a Sitemap Index (Phase 1).
func RenderSitemapIndex(sitemaps []SitemapIndexEntry) string {
	var b strings.Builder
	b.WriteString(`<?xml version="1.0" encoding="UTF-8"?>` + "\n")
	b.WriteString(`<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">` + "\n")
	for _, s := range sitemaps {
		b.WriteString("  <sitemap>\n")
		b.WriteString("    <loc>" + xmlEscape(s.Loc) + "</loc>\n")
		if lm := strings.TrimSpace(s.LastMod); lm != "" {
			b.WriteString("    <lastmod>" + xmlEscape(lm) + "</lastmod>\n")
		}
		b.WriteString("  </sitemap>\n")
	}
	b.WriteString("</sitemapindex>\n")
	return b.String()
}

// RenderRobotsTxt renders robots.txt for production or non-production environments.
func RenderRobotsTxt(baseURL string, isProduction bool) string {
	if !isProduction {
		return "User-agent: *\nDisallow: /\n"
	}
	trimmed := strings.TrimRight(baseURL, "/")
	return fmt.Sprintf("User-agent: *\nAllow: /\nDisallow: /map/?\nDisallow: /blog/?\nDisallow: /*?kind=\nDisallow: /index.html$\nDisallow: /*/index.html$\n\nSitemap: %s/sitemap.xml\n", trimmed)
}

// RenderBlogRSS renders blog/feed.xml as RSS 2.0 with atom:link.
func RenderBlogRSS(baseURL string, branding SiteBranding, posts []model.BlogPost) string {
	trimmed := strings.TrimRight(baseURL, "/")
	var b strings.Builder
	b.WriteString(`<?xml version="1.0" encoding="UTF-8"?>` + "\n")
	b.WriteString(`<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom">` + "\n")
	b.WriteString("  <channel>\n")
	b.WriteString("    <title>" + xmlEscape(branding.SiteTitle+" Blog") + "</title>\n")
	b.WriteString("    <link>" + xmlEscape(trimmed+"/blog/") + "</link>\n")
	b.WriteString("    <description>" + xmlEscape("Announcements, road notices, and ride stories for "+branding.RegionShort+" motorcyclists.") + "</description>\n")
	b.WriteString("    <language>en-us</language>\n")
	fmt.Fprintf(&b, `    <atom:link href="%s/blog/feed.xml" rel="self" type="application/rss+xml"/>`+"\n", xmlEscape(trimmed))
	for _, p := range posts {
		if p.Draft {
			continue
		}
		link := fmt.Sprintf("%s/blog/%s/", trimmed, p.ID)
		b.WriteString("    <item>\n")
		b.WriteString("      <title>" + xmlEscape(p.Title) + "</title>\n")
		b.WriteString("      <link>" + xmlEscape(link) + "</link>\n")
		b.WriteString(`      <guid isPermaLink="true">` + xmlEscape(link) + "</guid>\n")
		b.WriteString("      <description>" + xmlEscape(p.Summary) + "</description>\n")
		if p.PublishedOn != "" {
			b.WriteString("      <pubDate>" + xmlEscape(isoToRSSDate(p.PublishedOn)) + "</pubDate>\n")
		}
		b.WriteString("    </item>\n")
	}
	b.WriteString("  </channel>\n")
	b.WriteString("</rss>\n")
	return b.String()
}

func isoToRSSDate(iso string) string {
	parts := strings.Split(strings.TrimSpace(iso), "-")
	if len(parts) != 3 {
		return iso
	}
	months := [...]string{"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"}
	var m, d int
	if _, err := fmt.Sscanf(parts[1], "%d", &m); err != nil || m < 1 || m > 12 {
		return iso
	}
	if _, err := fmt.Sscanf(parts[2], "%d", &d); err != nil || d < 1 || d > 31 {
		return iso
	}
	return fmt.Sprintf("%02d %s %s 12:00:00 +0000", d, months[m-1], parts[0])
}
