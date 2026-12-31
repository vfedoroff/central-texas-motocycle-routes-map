# Ride Atlas API Security & Billing Protection

This repository is public and designed so abuse or traffic spikes against `ride-atlas-api` cannot trigger unexpected Google Cloud charges or knock the site offline.

## Threat & Billing Defense Matrix

| Threat / Abuse Vector | Implemented Defense | Behavior Under Attack |
| --- | --- | --- |
| **Single-IP flood / scraper** | Token-bucket `RateLimiter` (`RATE_LIMIT_BURST=20`, `RATE_LIMIT_PER_MIN=60`) | Excess requests get `429 Too Many Requests` + `Retry-After` in < 1 ms |
| **Spoofed `X-Forwarded-For`** | Right-to-left valid-IP parsing (`TRUSTED_PROXY_HOPS`, default `1`; use `2` behind Firebase Hosting + Cloud Run) | Prepending fake IPs on the left cannot bypass per-IP quotas |
| **Distributed multi-IP botnet** | Global `RateLimiter` (`GLOBAL_RATE_LIMIT_BURST=100`, `GLOBAL_RATE_LIMIT_PER_MIN=300`) + `Semaphore` concurrency cap (`MAX_IN_FLIGHT_REQUESTS=64`) | Sheds excess traffic with `429 global_rate_limited` or `503 server_busy` |
| **IP-spoof memory OOM (256 MiB container)** | Bounded IP bucket map (`RATE_LIMIT_MAX_BUCKETS=10000`) evicting idle (> 120s) then oldest entries | Container heap stays flat regardless of source IP cardinality |
| **CDN cache-busting (`?cb=random`)** | Strict allowlists on `/api/v1/bootstrap` (no query) and `/api/v1/conditions` (`route_id`, `filter`, `include_geometry`) | Unknown params immediately return `400 unknown_query_param` |
| **`/api/v1/health` flood** | Exempts only `User-Agent: GoogleHC/*`; public callers use isolated `health_limiter` | Liveness probes stay green without leaving `/health` wide open |
| **Runaway Cloud Run egress bill** | `EgressBudgetGuard` daily byte circuit breaker (`MAX_DAILY_EGRESS_MB=250`) + `ETag`/`304` + `s-maxage=600` | Once daily cap hits, returns `503 budget_guard_active`; web UI seamlessly falls back to direct TxDOT ArcGIS |
| **Upstream TxDOT hang / OOM / SSRF redirect** | `5s` connect / `10s` request timeout, `redirect::Policy::none()`, `8 MiB` streaming body limit, `30s` failure cooldown | Outage caches cleanly (`stale: true` when warm, cooldown-backed `503` when cold) |
| **Runaway Cloud Run horizontal autoscaling** | Deploy flags `--min-instances=0 --max-instances=1 --cpu-throttling --memory=256Mi --timeout=15` | Physically prevents Cloud Run from spinning up extra instances |
| **Cloud Logging bill inflation** | Default `RUST_LOG=ride_atlas_api=info,tower_http=warn` | Bot 4xx/429 floods do not emit noisy per-request info logs |
| **Oversized requests / scanners** | Method allowlist (`GET`/`HEAD`/`OPTIONS` everywhere; `POST`/`PUT`/`DELETE` only on auth-protected `/api/v1/engagement/*`, `/api/v1/me*`, `/api/v1/reports`), `512`-byte max URI (`414`), `16 KiB` body limit, `404` fallback, non-root `distroless` image, HSTS/CORS headers | Attack scanners fail fast before allocating handlers |
| **Fake likes / vote spam / 1-person flood** | Firebase JWT (Apple/Google) verified via cached Google JWKS (`401` before DB touch), per-`uid` write limiter (`30/min`), atomic Firestore transactions keyed by `users/{uid}/votes/{kind}:{id}`, `DailyWriteBudgetGuard` (`5000/day`) | 1 account = 1 vote; zero secrets in repo; stays well inside Firestore free tier |
| **Report-to-GitHub-Issues spam / `@mention` pings** | Requires verified Apple/Google JWT, per-`uid` hourly limiter (`5/hr`, burst `3`), `DailyReportBudgetGuard` (`50/day`), message length cap (`10–1500`), control-char strip, `@handle` neutralization, anonymized reporter ref (no email/raw `uid`) | Prevents anonymous spam, notification abuse, and PII leaks |

## Worst-Case Cost Envelope

With `--min-instances 0 --max-instances 1 --cpu-throttling --memory 256Mi --cpu 1` and `MAX_DAILY_EGRESS_MB=250`:

- **Idle cost:** `$0.00` (scales to zero when unused).
- **Pre-encoded hot path:** `/api/v1/bootstrap` and default `/api/v1/conditions` responses are pre-serialized in memory (`Bytes`) and cached at Firebase Hosting CDN (`s-maxage=600`), keeping Cloud Run CPU usage negligible.
- **Max daily egress:** capped at `250 MB/day` (~`7.5 GB/month`, safely within the `$10/mo` GCP credit budget even under continuous load).

## Operational Checklist (Private Cloud Console — Never Commit IDs)

1. **Deploy with proxy-hop & scaling ceiling:**
   - When fronted by **Firebase Hosting rewrite + Cloud Run**, set `TRUSTED_PROXY_HOPS=2`.
   - Always pass `--min-instances 0 --max-instances 1 --concurrency 80 --memory 256Mi --cpu 1 --timeout 15 --cpu-throttling`.
2. **GCP Billing Budget Alerts:**
   - In Google Cloud Billing for `$GCP_PROJECT_ID`, create a `$10` monthly budget with alerts at `50% ($5)`, `80% ($8)`, and `100% ($10)`.
3. **Optional $0 Edge WAF (Cloudflare Free):**
   - Add a custom Rate Limiting rule on `/api/v1/*` and Block bad-bot user agents at the DNS edge before traffic ever reaches GCP.
4. **Keep repository free of cloud identifiers:**
   - Local `.firebaserc` is gitignored (use [`.firebaserc.example`](../../.firebaserc.example) as a template).
   - Store Firebase/GCP values only in local `.firebaserc` / `.env*` or GitHub Actions Secrets (`FIREBASE_SERVICE_ACCOUNT`, `FIREBASE_PROJECT_ID`).

## Repository Secret Protection

Multi-layer guardrails prevent accidental commits or uploads of secrets, private keys, and cloud IDs:

1. **Strict [`.gitignore`](../../.gitignore) & [`.dockerignore`](../../.dockerignore):** blocks `.env*` (except `.env.example`), `.firebaserc`, `*service-account*.json`, `*credentials*.json`, `GoogleService-Info.plist`, `google-services.json`, private keys/certs (`*.pem`, `*.key`, `*.p12`, `*.p8`, `*.jks`), Terraform state, and `.git/` during `gcloud run deploy --source .`.
2. **Local pre-commit & pre-push hooks ([`.pre-commit-config.yaml`](../../.pre-commit-config.yaml) via `prek` + `gitleaks`):** pinned in [`mise.toml`](../../mise.toml) and installed automatically on `mise install && mise run setup` and `npm ci` / `npm install` (or manually via `mise run hooks:install`). Runs Rust builtin checks (merge conflicts, large files, JSON/TOML/YAML syntax, private keys), `gitleaks`, `cargo xtask secrets`, `cargo xtask fmt`, and `cargo xtask validate` locally.
3. **Built-in policy scanner (`cargo xtask secrets`):** enforced automatically by `cargo xtask check`; fails on forbidden filenames, private keys, GCP/GitHub/AWS/Stripe tokens, and private Cloud Run / Firebase URLs.
4. **CI Secret Scanning ([`.github/workflows/secret-scan.yml`](../../.github/workflows/secret-scan.yml) + [`.gitleaks.toml`](../../.gitleaks.toml)):** runs both Gitleaks across full Git history and `cargo xtask secrets` on every push and pull request.

