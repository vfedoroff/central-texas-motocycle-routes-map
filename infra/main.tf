locals {
  enable_kill_switch = var.billing_account_id != "" && var.enable_billing_kill_switch

  required_services = toset([
    "run.googleapis.com",
    "artifactregistry.googleapis.com",
    "iam.googleapis.com",
    "iamcredentials.googleapis.com",
    "sts.googleapis.com",
    "cloudresourcemanager.googleapis.com",
  ])

  engagement_services = var.enable_firestore ? toset([
    "firestore.googleapis.com",
    "identitytoolkit.googleapis.com",
  ]) : toset([])
}

resource "google_project_service" "engagement" {
  for_each = local.engagement_services

  project                    = var.project_id
  service                    = each.value
  disable_on_destroy         = false
  disable_dependent_services = false
}

resource "google_firestore_database" "default" {
  count = var.enable_firestore ? 1 : 0

  project         = var.project_id
  name            = "(default)"
  location_id     = var.firestore_location_id
  type            = "FIRESTORE_NATIVE"
  deletion_policy = "ABANDON"

  depends_on = [google_project_service.engagement["firestore.googleapis.com"]]
}

resource "google_project_service" "required" {
  for_each = local.required_services

  project                    = var.project_id
  service                    = each.value
  disable_on_destroy         = false
  disable_dependent_services = false
}

resource "google_project_service" "billing_budgets" {
  count = var.billing_account_id != "" ? 1 : 0

  project                    = var.project_id
  service                    = "billingbudgets.googleapis.com"
  disable_on_destroy         = false
  disable_dependent_services = false
}

data "google_project" "current" {
  project_id = var.project_id

  depends_on = [google_project_service.required["cloudresourcemanager.googleapis.com"]]
}

resource "google_artifact_registry_repository" "api" {
  location               = var.region
  repository_id          = var.artifact_registry_repository_id
  description            = "Ride Atlas API container images"
  format                 = "DOCKER"
  cleanup_policy_dry_run = false

  cleanup_policies {
    id     = "keep-latest-2"
    action = "KEEP"

    most_recent_versions {
      keep_count = 2
    }
  }

  cleanup_policies {
    id     = "delete-older"
    action = "DELETE"

    condition {
      older_than = "86400s"
    }
  }

  depends_on = [google_project_service.required["artifactregistry.googleapis.com"]]
}

# Dedicated runtime identity with minimal IAM access (Firestore only when enabled).
resource "google_service_account" "api_runtime" {
  account_id   = "${var.service_name}-runtime"
  display_name = "Ride Atlas API Cloud Run runtime"
  description  = "Dedicated unprivileged identity attached to the Cloud Run API service."

  depends_on = [google_project_service.required["iam.googleapis.com"]]
}

resource "google_project_iam_member" "runtime_firestore_user" {
  count = var.enable_firestore ? 1 : 0

  project = var.project_id
  role    = "roles/datastore.user"
  member  = "serviceAccount:${google_service_account.api_runtime.email}"

  depends_on = [google_firestore_database.default]
}

# Dedicated CI/CD deployer identity impersonated only via branch-locked GitHub OIDC.
resource "google_service_account" "api_deployer" {
  account_id   = "${var.service_name}-deployer"
  display_name = "Ride Atlas API GitHub Actions deployer"
  description  = "Least-privilege identity for GitHub Actions Cloud Run deploys via OIDC."

  depends_on = [google_project_service.required["iam.googleapis.com"]]
}

resource "google_project_iam_member" "deployer_run_admin" {
  project = var.project_id
  role    = "roles/run.admin"
  member  = "serviceAccount:${google_service_account.api_deployer.email}"
}

resource "google_project_iam_member" "deployer_ar_writer" {
  project = var.project_id
  role    = "roles/artifactregistry.writer"
  member  = "serviceAccount:${google_service_account.api_deployer.email}"
}

resource "google_service_account_iam_member" "deployer_impersonate_runtime" {
  service_account_id = google_service_account.api_runtime.name
  role               = "roles/iam.serviceAccountUser"
  member             = "serviceAccount:${google_service_account.api_deployer.email}"
}

resource "google_iam_workload_identity_pool" "github" {
  workload_identity_pool_id = "github-actions-pool"
  display_name              = "GitHub Actions"
  description               = "Workload Identity Pool for keyless GitHub Actions deployments."

  depends_on = [
    google_project_service.required["iam.googleapis.com"],
    google_project_service.required["iamcredentials.googleapis.com"],
    google_project_service.required["sts.googleapis.com"],
  ]
}

resource "google_iam_workload_identity_pool_provider" "github" {
  workload_identity_pool_id          = google_iam_workload_identity_pool.github.workload_identity_pool_id
  workload_identity_pool_provider_id = "github-oidc"
  display_name                       = "GitHub OIDC"

  oidc {
    issuer_uri = "https://token.actions.githubusercontent.com"
  }

  attribute_mapping = {
    "google.subject"       = "assertion.sub"
    "attribute.actor"      = "assertion.actor"
    "attribute.repository" = "assertion.repository"
    "attribute.ref"        = "assertion.ref"
  }

  # Restrict token exchange strictly to the configured repo and protected release branch.
  attribute_condition = "assertion.repository == '${var.github_repository}' && assertion.ref == 'refs/heads/${var.github_branch}'"
}

resource "google_service_account_iam_member" "github_wif_user" {
  service_account_id = google_service_account.api_deployer.name
  role               = "roles/iam.workloadIdentityUser"
  member             = "principalSet://iam.googleapis.com/${google_iam_workload_identity_pool.github.name}/attribute.repository/${var.github_repository}"
}

resource "google_billing_budget" "monthly" {
  count = var.billing_account_id != "" ? 1 : 0

  billing_account = var.billing_account_id
  display_name    = format("%s monthly budget ($%d)", var.service_name, var.budget_amount_usd)

  budget_filter {
    projects = ["projects/${data.google_project.current.number}"]
  }

  amount {
    specified_amount {
      currency_code = "USD"
      units         = tostring(var.budget_amount_usd)
    }
  }

  threshold_rules {
    threshold_percent = 0.5
    spend_basis       = "CURRENT_SPEND"
  }

  threshold_rules {
    threshold_percent = 0.8
    spend_basis       = "CURRENT_SPEND"
  }

  threshold_rules {
    threshold_percent = 1.0
    spend_basis       = "CURRENT_SPEND"
  }

  dynamic "all_updates_rule" {
    for_each = local.enable_kill_switch ? [1] : []
    content {
      pubsub_topic   = google_pubsub_topic.billing_alerts[0].id
      schema_version = "1.0"
    }
  }

  depends_on = [google_project_service.billing_budgets]
}
