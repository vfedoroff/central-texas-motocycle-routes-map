# Infrastructure as Code (OpenTofu)

OpenTofu configuration in `infra/` provisions the Google Cloud foundation for the Ride Atlas Cloud Run API in a reproducible, fork-friendly way without storing private project IDs, billing IDs, or static service-account keys in Git.

## What Gets Provisioned

- **Required GCP APIs**: Cloud Run, Artifact Registry, IAM, IAM Credentials, STS, Cloud Resource Manager (plus Cloud Billing Budgets when `billing_account_id` is set).
- **Artifact Registry Docker Repository**: Stores container images with an automated cleanup policy keeping the 2 most recent versions and deleting older tags after 24 hours.
- **Zero-Privilege Runtime Service Account**: `<service_name>-runtime` attached to the Cloud Run service with no project-level IAM roles.
- **Least-Privilege Deployer Service Account**: `<service_name>-deployer` granted `roles/run.admin`, `roles/artifactregistry.writer`, and `roles/iam.serviceAccountUser` scoped strictly to `<service_name>-runtime`.
- **Keyless GitHub Actions OIDC (Workload Identity Federation)**: Exchanges short-lived GitHub OIDC tokens only for your configured `github_repository` and `github_branch` (`refs/heads/main` by default). Zero static JSON keys.
- **Optional Monthly Budget Alert**: Alerts at 50%, 80%, and 100% of `budget_amount_usd` (default `$10/month`) when `billing_account_id` is provided.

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
