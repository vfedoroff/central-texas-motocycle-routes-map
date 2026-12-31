# Ride Atlas API (`ride-atlas-api`)

Lightweight Rust (`axum`) microservice for Cloud Run powering:

- `GET /api/v1/health` — liveness, route-index count, and cache state
- `GET /api/v1/bootstrap` — versioned catalog/blog manifest, feature flags, and optional Firebase Auth web config for web & future iOS clients
- `GET /api/v1/conditions` — cached TxDOT DriveTexas alerts normalized and spatially matched to Ride Atlas routes (`route_ids`)
- `GET /api/v1/engagement` — cached public likes & check-in counts (`s-maxage=60`)
- `GET /api/v1/me/engagement`, `PUT /api/v1/engagement/{kind}/{id}`, `POST /api/v1/me/sync-local`, `PUT /api/v1/me/profile`, `DELETE /api/v1/me` — authenticated (Firebase JWT) likes, "I rode this" / "Been here" check-ins, profile edits, and account deletion
- `POST /api/v1/reports` — authenticated in-app issue reporting proxied to GitHub Issues API (no GitHub account required for riders)

See [`openapi-v1.yaml`](./openapi-v1.yaml) for the full OpenAPI 3.1 contract and [`SECURITY.md`](./SECURITY.md) for the security & billing-protection architecture.

## Run locally

For local browser development (`http://127.0.0.1:8000`), allow the local origin explicitly (`DEFAULT_CORS_ALLOWED_ORIGINS` strictly permits `https://ride.v79tx.com`):

```bash
CORS_ALLOWED_ORIGINS="http://127.0.0.1:8000,http://localhost:8000" cargo run -p ride-atlas-api
```

Then inspect:

```bash
curl -s http://127.0.0.1:8080/api/v1/health | jq
curl -s http://127.0.0.1:8080/api/v1/bootstrap | jq
curl -s "http://127.0.0.1:8080/api/v1/conditions?filter=all" | jq
```

## Environment variables

| Variable | Default | Description |
| --- | --- | --- |
| `PORT` | `8080` | TCP listen port |
| `CONTENT_ROOT` | `.` | Directory containing `content/` and `config/` |
| `SITE_URL` | `https://ride.v79tx.com` | Public static-site base URL for bootstrap links |
| `CONDITIONS_CACHE_TTL_SECS` | `600` | Server cache TTL before refreshing TxDOT |
| `MATCH_THRESHOLD_M` | `150.0` | Segment-to-route spatial matching threshold in meters |
| `CORS_ALLOWED_ORIGINS` | `https://ride.v79tx.com` | Comma-separated allowed origins or `*` |
| `TRUSTED_PROXY_HOPS` | `1` | Right-most `X-Forwarded-For` proxy hops (`2` when behind Firebase Hosting + Cloud Run) |
| `RATE_LIMIT_PER_MIN` | `60` | Sustained token refill rate per client IP |
| `RATE_LIMIT_BURST` | `20` | Burst allowance per client IP before `429` |
| `RATE_LIMIT_MAX_BUCKETS` | `10000` | Max IP buckets in memory (idle/oldest eviction prevents OOM) |
| `GLOBAL_RATE_LIMIT_PER_MIN` | `300` | Sustained global API requests/min across all IPs |
| `GLOBAL_RATE_LIMIT_BURST` | `100` | Global burst allowance before `429 global_rate_limited` |
| `MAX_IN_FLIGHT_REQUESTS` | `64` | Concurrent non-health requests before `503 server_busy` shedding |
| `REQUEST_TIMEOUT_SECS` | `15` | Per-request execution timeout (`504`) |
| `UPSTREAM_FAILURE_COOLDOWN_SECS` | `30` | Negative cache cooldown before retrying a failing TxDOT fetch |
| `MAX_DAILY_EGRESS_MB` | `250` | Daily API egress circuit breaker (`503 budget_guard_active`) |
| `FIREBASE_PROJECT_ID` | unset | Enables Firestore persistence and Firebase JWT verification |
| `FIREBASE_WEB_API_KEY` | unset | Public Firebase Web API key returned via `/api/v1/bootstrap` (never committed to Git) |
| `FIREBASE_AUTH_DOMAIN` | unset | Firebase Auth domain returned via `/api/v1/bootstrap` |
| `ENGAGEMENT_BACKEND` | `auto` | `auto` (`firestore` when `FIREBASE_PROJECT_ID` is set), `memory` (local dev), or `disabled` |
| `ENGAGEMENT_CACHE_TTL_SECS` | `30` | In-memory cache TTL for `GET /api/v1/engagement` |
| `MAX_DAILY_FIRESTORE_WRITES` | `5000` | Daily Firestore write circuit breaker (`503 write_budget_guard_active`) |
| `USER_WRITE_RATE_LIMIT_PER_MIN` | `30` | Per-`uid` write refill rate for likes/check-ins/profile updates |
| `USER_WRITE_RATE_LIMIT_BURST` | `10` | Per-`uid` write burst allowance |
| `GITHUB_ISSUES_TOKEN` | unset | Fine-grained GitHub token (`Issues: Read and write`) powering `POST /api/v1/reports` |
| `GITHUB_REPOSITORY` | `vfedoroff/central-texas-motocycle-routes-map` | Target `owner/repo` for submitted rider reports |
| `MAX_DAILY_REPORTS` | `50` | Daily report circuit breaker (`503 report_budget_guard_active`) |
| `USER_REPORT_RATE_LIMIT_PER_HOUR` | `5` | Per-`uid` report refill rate per hour |
| `USER_REPORT_RATE_LIMIT_BURST` | `3` | Per-`uid` report burst allowance |
| `RUST_LOG` | `ride_atlas_api=info,tower_http=warn` | Structured JSON logging filter |

## Deploy to Google Cloud Run

Set your private GCP project ID and target region in shell variables (do not commit them to this public repo):

```bash
export GCP_PROJECT_ID="<YOUR_GCP_PROJECT_ID>"
export GCP_REGION="<YOUR_GCP_REGION>" # e.g. us-central1

gcloud run deploy ride-atlas-api \
  --project "$GCP_PROJECT_ID" \
  --region "$GCP_REGION" \
  --source . \
  --dockerfile services/api/Dockerfile \
  --min-instances 0 \
  --max-instances 1 \
  --concurrency 80 \
  --memory 256Mi \
  --cpu 1 \
  --timeout 15 \
  --cpu-throttling \
  --set-env-vars "TRUSTED_PROXY_HOPS=2,MAX_DAILY_EGRESS_MB=250" \
  --allow-unauthenticated
```

## Automated deploy via GitHub Actions

[`.github/workflows/deploy-api.yml`](../../.github/workflows/deploy-api.yml) builds the container in GitHub Actions and deploys `ride-atlas-api` to Cloud Run with budget-safe limits (`--min-instances 0 --max-instances 1 --memory 256Mi --timeout 15 --cpu-throttling`) and keeps Artifact Registry retention capped at the 2 most recent images.

### One-time GCP & GitHub setup

Provision the GCP APIs, Artifact Registry cleanup policy, least-privilege service accounts, keyless GitHub Actions Workload Identity Federation (OIDC), and optional budget alert using the OpenTofu stack in [`infra/README.md`](../../infra/README.md).

Required GitHub Actions secrets (**Settings → Secrets and variables → Actions**):

- `GCP_PROJECT_ID` — target Google Cloud project ID
- `GCP_REGION` — Cloud Run & Artifact Registry region (e.g. `us-central1`)
- `GCP_WIF_PROVIDER` — Workload Identity Provider resource name from OpenTofu output
- `GCP_DEPLOYER_SA` — deployer service account email from OpenTofu output
- `GCP_RUNTIME_SA` — unprivileged Cloud Run runtime service account email from OpenTofu output

Optional repository variables (`SITE_URL`, `CORS_ALLOWED_ORIGINS`) default to `production_url` in `config/site.json`.

Trigger the first deployment manually from **Actions → Deploy API to Cloud Run → Run workflow**. Subsequent pushes to `main` touching `services/api/**`, `crates/catalog-model/**`, catalog content, or `Cargo.*` deploy automatically.

## Wire Firebase Hosting rewrite & frontend config

Once `ride-atlas-api` is deployed:

1. Copy [`.firebaserc.example`](../../.firebaserc.example) to `.firebaserc` locally (already gitignored) and fill in your Firebase project ID.
2. Add the Cloud Run rewrite to `firebase.json` under `"hosting"` (before deploying Hosting):

```json
"rewrites": [
  {
    "source": "/api/v1/**",
    "run": {
      "serviceId": "<YOUR_CLOUD_RUN_SERVICE_ID>",
      "region": "<YOUR_GCP_REGION>"
    }
  }
]
```

3. Set `"api_base_url": "/api/v1"` in `config/site.json` so the web map reads live conditions via `/api/v1/conditions` (falling back automatically to direct TxDOT ArcGIS if the API is unreachable or trips the daily egress circuit breaker).
