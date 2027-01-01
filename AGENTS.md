# Ride Atlas Agent Guide

## Architecture

Authored catalog records and geometry live in `content/`; site configuration lives in `config/`. The Go module (`go.mod`) uses an idiomatic OSS layout: `cmd/atlas/` (CLI for validate/secrets/enrich/scaffold/build), `cmd/ride-atlas-api/` (Cloud Run HTTP API), `internal/` (`catalog`, `site`, `render`, `export`, `media`, `enrich`, `scaffold`, `secrets`, `cli`, `httpapi`, `conditions`, `engagement`, `auth`, `matcher`, `reports`), and `api/` (OpenAPI spec and API docs). The Preact + TypeScript + Vite map SPA lives in `web/map/` and uses MapLibre GL JS. Browser tests live in `tests/browser/`.

## Generated output

Never manually edit or commit `dist/`, `.build/`, or `node_modules/`. Build through `mise run build` / `go run ./cmd/atlas build`.

## Development

Use the pinned toolchain in `mise.toml` (Go `1.27.5`, `golangci-lint` `2.16.0`, Node `24.21.0`). Run `mise install`, `mise run setup`, and `npm ci` for setup.

- `mise run check`: `gofmt`, `golangci-lint`, `go test -race ./...`, and `atlas secrets`.
- `mise run validate` (`go run ./cmd/atlas validate`): catalog schema, references, and geometry validation.
- `mise run enrich` (`go run ./cmd/atlas enrich`): refresh `content/states/{code}/route-metrics.json` (USGS NED 10m elevation, OSM fuel/surface/low-water crossings, FCC BDC cellular dead zones); supports `--route <id>`, `--force`, and `--only elevation|osm|coverage|all`.
- `mise run build`: production static site build (`web/map` + `go run ./cmd/atlas build`).
- `mise run build:dev`: local development build with analytics disabled.
- `npm run preview`: local server at http://127.0.0.1:8000.
- `npm run test:browser`: desktop and mobile tests.

## Content

Use stable kebab-case IDs. Each state lives under `content/states/{code}/` (currently `tx`). A route has metadata in `content/states/{code}/routes/` and GeoJSON in `content/states/{code}/geometry/routes/`. Coordinates use `[longitude, latitude]`; closed loops use identical first and last coordinates. Maintain references when editing or deleting objects. Cite factual sources and do not invent riding claims. Place records belong in `content/states/{code}/places/`. Keep generated downloads out of Git.

### Route descriptions and ride notes

- `summary`: one short sentence identifying the route for the catalog card. Keep detailed opinions in ride notes.
- `body_markdown`: useful route context, main roads, and stops. Do not repeat the itinerary, distance, or ride notes just to fill this field; leave it empty when there is nothing to add.
- `author_note.text`: the rider’s experience of traffic, pavement, pace, scenery, and stop preferences. Preserve their meaning and voice. Do not invent visits, recommendations, or riding experiences.
- `stops[].note`: practical information specific to that stop on this ride.
- Review these sections together when editing a route. Move personal observations into ride notes and remove duplicated passages from the description without losing details.
- **Description style — Atlas Obscura pattern.** Short factual lead: what the road is and the one specific detail that makes it worth the trip. Facts over narrative; no marketing superlatives, no filler. End with a **Know Before You Go** block when there is anything practical to know: surface as actually evidenced (not as listed), water crossings and after-rain behaviour, gates or access reports, fuel/services gaps, and that the land beside a public county road is private.
- **No invented grades or labels.** Do not coin category words for roads (e.g. "practice"). State the facts — surface confirmed or disputed, ford count, rider reputation or its absence — and let them speak.
- **Inline links.** When the text references a checkable source or entity (a forum thread, an official dataset, a named trail listing, another catalog entry), link it. Only URLs verified in the research record; never a guessed or reconstructed address. A reference without a verified URL stays unlinked.
- **Quotes always carry their source link.** Any quoted rider/report wording gets a link to where it comes from, at the quote. A quote whose source has no verified URL is paraphrased or dropped — never left standing unlinked.
- **Photos are linked, never copied.** Do not download or commit image files. Link to the photo's page and credit author and license on the same line (`Photo: <link> — © <author>, <license>`). Acceptable licenses: CC BY, CC BY-SA, public domain (Mapillary is CC BY-SA). Skip NC/ND. A photo qualifies only if it is verifiably of that road: Mapillary geotag within ~50 m of the route line, or the Commons file's own coordinates/description placing it on the road or its named landmark. No verified photo — no photo entry.

### Route colors

Choose colors to distinguish individual routes, independently of their categories. A different hex value alone is not enough: nearby shades can still look identical on the map.

- Inspect the colors in `content/states/{code}/routes/` and the new route’s geometry. Prioritize routes that share roads, cross, or appear together at the same map zoom.
- Use a qualitative palette with distinct hues, such as a ColorBrewer palette with the colorblind-safe filter enabled. Do not use a sequential gradient for route identities or automatically reuse the category color.
- Prefer a hue absent from nearby routes. If those routes are green, choose a clearly different hue rather than another green or teal. Also compare lightness and saturation; avoid relying only on red versus green.
- Use an unused color when practical. Reuse a color only for geographically separated routes that are unlikely to appear together at riding zoom levels. Do not recolor unrelated routes without a reason.
- Check the candidate against the actual basemap at overview and riding zoom levels, with neighboring routes visible. It must stand out from terrain, water, roads, and nearby route lines. Avoid pale yellow or other low-contrast strokes on the light basemap.
- Review common color-vision deficiencies with a simulator when available. A palette’s accessibility label does not guarantee that every combination works on this map. Keep route names and selection feedback usable because color alone cannot identify coincident lines.
- Validate the catalog and rebuild the development site after changing a color. Report the chosen hex value and which nearby colors it was selected to contrast with.

References: [ColorBrewer map color guidance](https://colorbrewer2.org/) and [Esri: Cartographic creations—Style thematic data](https://learn.arcgis.com/en/projects/cartographic-creations-style-thematic-data/).

### Road advisories

Curated non-TxDOT road status advisories live in `content/states/{code}/road-advisories.json` and follow `config/road-advisories.schema.json` and `ROAD_ADVISORIES.md`. Read `ROAD_ADVISORIES.md` and `config/road-advisories.schema.json` before generating or updating entries: cite a factual `source_label` (and HTTPS `source_url` when available), set `verified_on` plus either `valid_for_days` or `valid_until` (max 180 days), keep editorial/agent notes in the internal `comment` field (stripped from public outputs), and run `mise run validate`.

### Route telemetry, fuel, cell coverage, and repair shops

- **Offline enrichment (`content/states/{code}/route-metrics.json`):** Curviness and turn telemetry are computed locally from route geometry during build. Elevation (USGS NED 10m via OpenTopoData), OSM fuel/surface/low-water crossings, and FCC BDC cellular dead zones are cached offline in `content/states/{code}/route-metrics.json` so CI builds stay deterministic. Run `mise run enrich` after adding or changing route geometry.
- **Fuel stops & overrides (`content/states/{code}/route-overrides.json`):** Big-box fuel pumps (H-E-B, Costco, Walmart, etc.) are filtered out and suburban clusters are thinned automatically. Add rider-favorite stations under `favorite_fuel_stops` in `content/states/{code}/route-overrides.json` or tag a place with `"fuel"` in `content/states/{code}/places/`. Never cache third-party ratings or review text; link directly to Google Maps (`https://www.google.com/maps/search/{query}/@{lat},{lon},18z` or an authored `/maps/place/...` URL) and OpenStreetMap.
- **Motorcycle repair shops (`content/states/{code}/repair-shops.geojson`):** Manually validated repair and tire-service locations rendered on the `🔧 Repair` map layer and `Repair` sidebar tab. Every entry must have a verified street address, phone, current hours, open operating status, and independent web presence (official site, Facebook page, or active directory). Mark `tire_service` as `"confirmed"` or `"confirmed — loose wheels only"` only when explicitly stated by the shop; otherwise use `"unknown"`.
- **Data Sources page (`/sources/`):** Keep `internal/render/templates/sources.html` strictly for external public datasets, attribution, and licenses (OSM, FCC, USGS, TxDOT, basemaps/radar) — not self-authored Ride Atlas lists.

### Illustrations

Use a consistent **Vintage Texas Screenprint** style for editorial illustrations (404 page, blog covers, empty states, and guides):

- **Style:** Mid-century 1950s–60s WPA / Texas travel-poster silkscreen aesthetic with subtle matte print grain, clean flat color blocking, and crisp subtle foreground linework so motorcycle and road-sign details remain sharp at small card sizes.
- **Framing:** Full-bleed edge-to-edge (no faded white paper vignette, borders, or poster title banners) so artwork fits cleanly inside rounded cards in both light (`#f8fafc` / `#ffffff`) and dark (`#0b1120` / `#111827`) color schemes.
- **Palette:** Limited muted 6-tone Texas palette — warm limestone cream, ochre/mustard yellow, sage/olive cedar green, slate navy, burnt sienna/terracotta, and soft sky blue — harmonizing with Ride Atlas's slate UI and amber alert accents.
- **Scenery & subjects:** Ground scenes in recognizable Texas Hill Country landscapes (terraced limestone bluffs, live oaks, cedar ridges, ranch fences, prickly pear, bluebonnets, Indian paintbrush). Keep motorcycle details accurate and avoid extraneous text outside authentic road signs.
- **Delivery:** Author at 16:9 widescreen and ship optimized AVIF + JPEG fallback via `<picture>` with explicit `width`/`height` attributes and descriptive `alt` text (no `"Image of..."` prefix).

## Git and release

Shared route links must use `/routes/{id}/` so social crawlers can read the static page without JavaScript. Keep Open Graph and X card metadata specific to the ride, with absolute image URLs. Generate preview images from route geometry during the catalog build; do not edit generated images by hand. Preview images include the ride title, distance, and Ride Atlas branding. Shared pages (`/routes/{id}/` and `/alerts/`) remain full static, search-indexable pages without JavaScript redirects, displaying route/alert details, preview images, GPX downloads, and an "Open on interactive map" button. Use one Share ride action with native sharing and a clipboard fallback.

Create signed Conventional Commits when requested. Push only when authorized. Agents prepare drafts: local commits and pull requests. Vadym validates every publication and merges himself. Agents never merge, never deploy, and do not run `go run ./cmd/atlas enrich` unless Vadym asks for it in that task. Internal docs, QA records and plans remain local and ignored. GitHub Actions builds and deploys production output from `main` to Firebase Hosting (`Deploy to Firebase Hosting`) and Cloud Run (`Deploy API to Cloud Run`).
