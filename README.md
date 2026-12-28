# Ride Atlas: Central Texas Motorcycle Roads

An interactive atlas of Central Texas and Hill Country motorcycle roads, curated stops, free GPX downloads, fuel gaps, FCC cellular dead zones, validated motorcycle repair shops, and live TxDOT road alerts.

[Live site](https://ride.v79tx.com) &middot; [Interactive Map](https://ride.v79tx.com/map/) &middot; [Rides](https://ride.v79tx.com/routes/) &middot; [Stops](https://ride.v79tx.com/places/) &middot; [Road Alerts](https://ride.v79tx.com/alerts/) &middot; [Blog](https://ride.v79tx.com/blog/) ([RSS](https://ride.v79tx.com/blog/feed.xml)) &middot; [Data Sources](https://ride.v79tx.com/sources/)

## Rider features

- **Map-first browsing:** The home page opens directly with the live interactive MapLibre GL JS map (routes, stops, and road alerts on by default). Carrying the viewport, active layers, filters, and selection in the URL makes every view shareable and keeps the full `/map/` view in sync with catalog lists.
- **Unified site-wide search:** One search box in the header, on the home page, and on `/map/` indexes routes (by name and FM/RM/RR road number), stops (by name and town), road alerts, and blog posts. Entering a 5-digit Texas ZIP code hands off straight to distance filtering.
- **Shared filters & offline Texas ZIP lookup:** Filter rides and stops by current location or Texas ZIP code (10, 25, 50, or 100 mi radius via a cached offline US Census table), distance buckets, ride character, surface, category, and town, with live match counts and removable chips.
- **Free, no-login GPX downloads:** Every ride provides direct `.gpx` downloads (with an app-by-app [How to use GPX](https://ride.v79tx.com/how-to-use-gpx/) guide), secondary GeoJSON exports, Open in Google Maps, and Share ride links.
- **Fuel, cell coverage, and repair layers:** Offline-enriched telemetry shows curviness, USGS 10m elevation profiles, OSM fuel stops and longest fuel gaps, unpaved/gravel warnings, and low-water crossings. Optional map layers show area-wide FCC H3 Resolution-7 `No Cell` coverage zones (`no_service` and `weak`), rider-filtered fuel stops, and 52 validated motorcycle repair and tire shops.
- **Road alerts:** A dedicated Cloud Run API (`services/api/`) merges live TxDOT highway notices with curated county road advisories from `content/road-advisories.json`.
- **Saved rides & offline packs:** Saved rides persist in the browser. Offline packs cache route details, geometry, and GPX (**map tiles are not included**) and report when an update is available.
- **Consent-gated analytics:** Optional Google Analytics 4 loads only after explicit visitor consent on the production host and stays disabled in development builds.

## Architecture

A Rust workspace generates the static site and social preview maps, paired with a Preact + TypeScript + Vite SPA for `/map/` (and shared search/filter widgets) plus a small Rust API on Cloud Run for live road conditions.

```text
content/                     Authored routes, geometry, places, posts, advisories, repair shops, overrides, route-metrics.json & post cover media
config/                      Site configuration and JSON schemas
crates/catalog-model/        Domain models, post/advisory loaders and schema validation
crates/catalog-build/        Static HTML/RSS/sitemap/search/ZIP/FCC generators, GPX/GeoJSON exports and USGS preview renderer
crates/xtask/                Workspace checks, validation, enrichment, secret scan and build commands
web/map/                     Preact + TypeScript + Vite interactive map SPA and MapLibre GL JS adapter
services/api/                Live TxDOT + curated county road conditions API (Cloud Run)
infra/                       OpenTofu infrastructure configuration
tests/browser/               Desktop and mobile Playwright tests
dist/                        Generated site (gitignored; never edit or commit)
```

## Local development

Pinned toolchain versions live in `mise.toml` and `rust-toolchain.toml`: Rust `1.99.0`, Node `24.21.0`, `prek`, `gitleaks`, `gcloud`, `opentofu`, and `codegraph` (`1.6.7`).

```sh
mise trust
mise install
mise run setup
npm ci
mise exec -- cargo xtask build --development
mise exec -- npm run preview
```

Open http://127.0.0.1:8000. Development builds allow unverified route previews and disable analytics.

```sh
cargo xtask check              # Formatting, Clippy, workspace tests and secret scan
cargo xtask validate           # Authored catalog, post, advisory and geometry validation
cargo xtask enrich             # Refresh cached route telemetry (elevation, OSM, FCC)
npm --prefix web/map test      # Vitest unit tests for map state, filters and URL state
npm run test:browser           # Desktop and mobile Playwright browser tests
cargo xtask build              # Production static site build
codegraph status               # Local semantic code graph index status
```

## Prebuilt generator binary

Tagged releases (`v*`) publish standalone `catalog-build` binaries (`linux-x86_64`, `macos-arm64`), the prebuilt `/map/` UI bundle (`catalog-ui-bundle.tar.gz`), and `.sha256` checksum files so agents and CI can validate, scaffold, and build the site without installing Rust or Node:

```sh
# After downloading and verifying the release archives:
tar -xzf catalog-build-x86_64-unknown-linux-gnu.tar.gz
mkdir -p ui && tar -xzf catalog-ui-bundle.tar.gz -C ui

./catalog-build --version
./catalog-build info --json
./catalog-build validate --root . --json
./catalog-build build --root . --out dist --ui-dir ./ui
```

Scaffold new content files directly from the binary (use `--dry-run` to preview without writing, `--json` for structured agent output, and `--quiet` / `--no-color` for scripts):

```sh
./catalog-build new route my-loop --title "My Hill Country Loop" --dry-run --json
./catalog-build new place my-stop --title "My Scenic Stop" --lat 30.2672 --lon -97.7431
./catalog-build new post my-ride-story --title "My Ride Story" --kind story --draft
./catalog-build new advisory fm-123-closure --road "FM 123" --kind Z --valid-for-days 30
```

## Build caches and public data

To keep CI builds fast and deterministic, the generator caches downloaded public-domain datasets in three gitignored directories (restored across runs in GitHub Actions):

- `.cache/social-maps/` — [USGS The National Map](https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer) and [USGS Geographic Names](https://carto.nationalmap.gov/arcgis/rest/services/geonames/MapServer/3) backgrounds for static 1200×630 route, place, and alerts preview PNGs (keyed by geography so title/color edits reuse cached tiles).
- `.cache/census-zips/` — US Census 2023 Texas ZCTA centroids (`tx-zips-2023.json` and sidecar `tx-zips-2023.meta.json`) powering offline ZIP-code distance filtering.
- `.cache/fcc-coverage/` — FCC Broadband Data Collection (BDC) H3 Resolution-7 areal coverage zones (`.geojson` containing dissolved `no_service` and `weak` polygons plus `fetched_on` and `source_edited_on` metadata).

Build freshness and cached dataset timestamps are emitted in `/build-info.json`. Because GitHub Actions caches expire after 7 days of inactivity, a durable `build-cache` prerelease holds `build-data-cache.tar.gz` as a fallback seed (restored automatically on cache misses without overwriting newer files). Refresh or pull that release locally with:

```sh
mise run cache:push   # Upload local .cache/ public datasets to the build-cache release
mise run cache:pull   # Restore missing files from build-cache into .cache/
```

A cold build without caches requires network access to those public endpoints; failed downloads never replace the previous output. Full dataset attributions and licenses are listed on the [Data Sources](https://ride.v79tx.com/sources/) page.

## Content authoring

Edit authored files in `content/` and `config/`. Use stable kebab-case IDs and keep cross-references consistent. Routes require metadata in `content/routes/` and GeoJSON geometry in `content/geometry/routes/` (closed loops must share identical first and last coordinates). Cite factual sources and keep editorial notes accurate.

See [AGENTS.md](AGENTS.md), [CONTRIBUTING.md](CONTRIBUTING.md), and [ROAD_ADVISORIES.md](ROAD_ADVISORIES.md) for authoring workflows and validation rules. Community expectations are in the [Code of Conduct](CODE_OF_CONDUCT.md).

## Deployment

GitHub Actions builds and deploys production output from `main`:

- **Static site (`Deploy to Firebase Hosting`, `.github/workflows/deploy-firebase.yml`):** validates the catalog, builds `web/map/` and `dist/` with cached `.cache/*` datasets, and deploys to Firebase Hosting on pushes to `main`.
- **Conditions API (`Deploy API to Cloud Run`, `.github/workflows/deploy-api.yml`):** builds and deploys `services/api/` to Cloud Run when API or relevant catalog paths change.
- **Security checks:** `Secret Scan` (`.github/workflows/secret-scan.yml`) and CodeQL run on pushes and pull requests.

After deployment finishes, confirm production freshness at https://ride.v79tx.com/build-info.json (`git_sha`, `route_count`, `place_count`, `post_count`, and dataset timestamps). Generated `dist/` stays untracked.

## Google Analytics 4

Analytics is disabled by default and gated behind visitor consent.

1. Create a GA4 property and a Web data stream for the production site. Copy the `G-...` measurement ID from Admin → Data streams → your Web stream ([Google instructions](https://support.google.com/analytics/answer/12270356?hl=en)).
2. Configure `analytics` in `config/site.json`:

```json
"analytics": {
  "enabled": true,
  "measurement_id": "G-MGL3FX7522",
  "production_host": "ride.v79tx.com"
}
```

3. Keep `production_url` and `analytics.production_host` aligned if using a custom domain. Build and deploy in production mode.
4. On the production host, select Allow in Privacy & Analytics, interact with the catalog, and check events in GA4 Realtime. Decline must prevent event collection. Local and development builds do not collect analytics.

The adapter sends sanitized interaction events (route opens, filters, navigation clicks, and GPX downloads) with automatic page views disabled. Do not inject a second Google tag through hosting config or HTML, which could bypass consent gating.

## Catalog

The full catalog is generated directly from `content/` on every build so this README does not drift out of date. Browse all current rides, stops, and live counts on:

- [All rides](https://ride.v79tx.com/routes/)
- [All stops](https://ride.v79tx.com/places/)
- [Interactive map](https://ride.v79tx.com/map/)
- [Build metadata (`build-info.json`)](https://ride.v79tx.com/build-info.json)

## License

MIT — Copyright (c) 2026 Vadym Fedorov.
