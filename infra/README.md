# Infrastructure as Code (OpenTofu)

OpenTofu configuration in `infra/` provisions the Google Cloud foundation for the Ride Atlas Cloud Run API in a reproducible, fork-friendly way without storing private project IDs, billing IDs, or static service-account keys in Git.

## What Gets Provisioned

- **Required GCP APIs**: Cloud Run, Artifact Registry, IAM, IAM Credentials, STS, Cloud Resource Manager (plus Cloud Billing Budgets when `billing_account_id` is set, and Firestore + Identity Toolkit when `enable_firestore` is true).
- **Cloud Firestore (Native mode)**: When `enable_firestore = true` (default), provisions the `(default)` database in `firestore_location_id` (default `us-central1`, `deletion_policy = "ABANDON"`). Direct client SDK access is blocked by `firestore.rules` (`allow read, write: if false;`).
- **Artifact Registry Docker Repository**: Stores container images with an automated cleanup policy keeping the 2 most recent versions and deleting older tags after 24 hours.
- **Minimal-Privilege Runtime Service Account**: `<service_name>-runtime` attached to the Cloud Run service with no project-level IAM roles except `roles/datastore.user` when `enable_firestore = true`.
- **Least-Privilege Deployer Service Account**: `<service_name>-deployer` granted `roles/run.admin`, `roles/artifactregistry.writer`, and `roles/iam.serviceAccountUser` scoped strictly to `<service_name>-runtime`.
- **Keyless GitHub Actions OIDC (Workload Identity Federation)**: Exchanges short-lived GitHub OIDC tokens only for your configured `github_repository` and `github_branch` (`refs/heads/main` by default). Zero static JSON keys.
- **Optional Monthly Budget Alert & Two-Stage Kill-Switch**: When `billing_account_id` is set, provisions a monthly budget alert (50%, 80%, 100% of `budget_amount_usd`, default `$10/month`) connected via Pub/Sub (`RETRY_POLICY_DO_NOT_RETRY`) to an internal-only Cloud Function Gen 2 safeguard (`billing-kill-switch`):
  - **Stage 1 (`kill_switch_soft_ratio`, default `0.8` = 80%)**: Removes `allUsers` / `allAuthenticatedUsers` from `roles/run.invoker` on the Cloud Run API service so external paid traffic stops immediately while the static site stays online and falls back to direct TxDOT feeds.
  - **Stage 2 (`kill_switch_hard_ratio`, default `1.0` = 100% when `kill_switch_unlink_billing = true`)**: Unlinks billing from the GCP project (`billingAccountName = ""`) to halt all billable project APIs.
  - **Note on GCP billing latency**: Cloud Billing budget notifications are delivered asynchronously with platform delay (minutes to hours), so the kill-switch complements—rather than replaces—the synchronous Cloud Run `--max-instances 1`, `--concurrency 80`, `--timeout 15`, and `MAX_DAILY_EGRESS_MB=250` limits.
  - **Recovery after trigger**: Audit usage in Cloud Billing Console, re-link billing if unlinked (`gcloud billing projects link <YOUR_GCP_PROJECT_ID> --billing-account=<YOUR_BILLING_ACCOUNT_ID>`), and re-run **Deploy API to Cloud Run** (or re-grant public invoker access).

## Quickstart for Maintainers and Forks

1. **Install pinned tools (`gcloud` and `opentofu`)**:

   ```bash
   mise install
   ```

2. **Authenticate to Google Cloud and GitHub**:

   ```bash
   gcloud auth login
   gh auth login
   ```

3. **Create a local gitignored `terraform.tfvars` file**:

   ```bash
   cp infra/terraform.tfvars.example infra/terraform.tfvars
   ```

   Edit `infra/terraform.tfvars` with your GCP project ID (`<YOUR_GCP_PROJECT_ID>`), GitHub repository (`<YOUR_GITHUB_ORG_OR_USER>/<YOUR_REPO>`), desired region (default `us-central1`), and optional `billing_account_id`.

4. **Initialize and apply with short-lived gcloud credentials**:

   ```bash
   GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token)" mise run infra:init
   GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token)" mise run infra:plan
   GOOGLE_OAUTH_ACCESS_TOKEN="$(gcloud auth print-access-token)" mise run infra:apply
   ```

   > **Note:** OpenTofu uses local state (`terraform.tfstate`, gitignored) by default so forks can bootstrap without pre-creating a state bucket. For multi-maintainer state sharing, configure a private GCS bucket in [`versions.tf`](versions.tf).

5. **Configure GitHub Actions secrets cleanly from OpenTofu outputs**:

   ```bash
   tofu -chdir=infra output -raw gcp_project_id   | gh secret set GCP_PROJECT_ID
   tofu -chdir=infra output -raw gcp_region       | gh secret set GCP_REGION
   tofu -chdir=infra output -raw gcp_wif_provider | gh secret set GCP_WIF_PROVIDER
   tofu -chdir=infra output -raw gcp_deployer_sa  | gh secret set GCP_DEPLOYER_SA
   tofu -chdir=infra output -raw gcp_runtime_sa   | gh secret set GCP_RUNTIME_SA
   ```

6. **Optional repository variables** (defaults fall back to `config/site.json` `production_url`):
   - `SITE_URL`: override `SITE_URL` injected into Cloud Run.
   - `CORS_ALLOWED_ORIGINS`: override comma-separated allowed CORS origins.

7. **Deploy the API**: push to `main` or run **Actions -> Deploy API to Cloud Run -> Run workflow**.

## Firebase Hosting Retention

Firebase Hosting keeps historical release versions by default, which can quietly consume the 10 GB free storage quota over time. Configure release history retention to **3 versions** in **Firebase Console → Hosting → Release history**, or via the Hosting REST API (site config + `live` channel):

```bash
ACCESS_TOKEN="$(gcloud auth print-access-token)"

curl -X PATCH \
  -H "Authorization: Bearer ${ACCESS_TOKEN}" \
  -H "X-Goog-User-Project: <YOUR_GCP_PROJECT_ID>" \
  -H "Content-Type: application/json" \
  -d '{"maxVersions": "3"}' \
  "https://firebasehosting.googleapis.com/v1beta1/sites/<SITE_ID>/config?updateMask=maxVersions"

curl -X PATCH \
  -H "Authorization: Bearer ${ACCESS_TOKEN}" \
  -H "X-Goog-User-Project: <YOUR_GCP_PROJECT_ID>" \
  -H "Content-Type: application/json" \
  -d '{"retainedReleaseCount": 3}' \
  "https://firebasehosting.googleapis.com/v1beta1/projects/<YOUR_GCP_PROJECT_ID>/sites/<SITE_ID>/channels/live?updateMask=retainedReleaseCount"
```
