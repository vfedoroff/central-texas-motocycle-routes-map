locals {
  kill_switch_services = local.enable_kill_switch ? toset([
    "pubsub.googleapis.com",
    "cloudbilling.googleapis.com",
    "cloudfunctions.googleapis.com",
    "cloudbuild.googleapis.com",
    "eventarc.googleapis.com",
    "storage.googleapis.com",
  ]) : toset([])
}

resource "google_project_service" "kill_switch" {
  for_each = local.kill_switch_services

  project                    = var.project_id
  service                    = each.value
  disable_on_destroy         = false
  disable_dependent_services = false
}

resource "google_pubsub_topic" "billing_alerts" {
  count = local.enable_kill_switch ? 1 : 0

  project = var.project_id
  name    = "${var.service_name}-billing-alerts"

  depends_on = [google_project_service.kill_switch["pubsub.googleapis.com"]]
}

resource "google_storage_bucket" "kill_switch_source" {
  count = local.enable_kill_switch ? 1 : 0

  project                     = var.project_id
  name                        = "${var.project_id}-${var.service_name}-fn-src"
  location                    = var.region
  uniform_bucket_level_access = true
  public_access_prevention    = "enforced"
  force_destroy               = true

  depends_on = [google_project_service.kill_switch["storage.googleapis.com"]]
}

data "archive_file" "kill_switch_zip" {
  count = local.enable_kill_switch ? 1 : 0

  type        = "zip"
  source_dir  = "${path.module}/kill_switch"
  excludes    = ["test_main.py", "__pycache__"]
  output_path = "${path.module}/.terraform/kill-switch.zip"
}

resource "google_storage_bucket_object" "kill_switch_zip" {
  count = local.enable_kill_switch ? 1 : 0

  name   = "kill-switch-${data.archive_file.kill_switch_zip[0].output_md5}.zip"
  bucket = google_storage_bucket.kill_switch_source[0].name
  source = data.archive_file.kill_switch_zip[0].output_path
}

resource "google_service_account" "kill_switch_runtime" {
  count = local.enable_kill_switch ? 1 : 0

  project      = var.project_id
  account_id   = "billing-kill-switch-rt"
  display_name = "Billing kill-switch function runtime"
  description  = "Runtime identity that locks public API access or unlinks billing at budget thresholds."

  depends_on = [google_project_service.required["iam.googleapis.com"]]
}

resource "google_project_iam_member" "kill_switch_run_admin" {
  count = local.enable_kill_switch ? 1 : 0

  project = var.project_id
  role    = "roles/run.admin"
  member  = "serviceAccount:${google_service_account.kill_switch_runtime[0].email}"
}

resource "google_project_iam_member" "kill_switch_billing_manager" {
  count = local.enable_kill_switch && var.kill_switch_unlink_billing ? 1 : 0

  project = var.project_id
  role    = "roles/billing.projectManager"
  member  = "serviceAccount:${google_service_account.kill_switch_runtime[0].email}"
}

resource "google_service_account" "kill_switch_builder" {
  count = local.enable_kill_switch ? 1 : 0

  project      = var.project_id
  account_id   = "billing-kill-switch-bld"
  display_name = "Billing kill-switch Cloud Build SA"
  description  = "Dedicated build identity for packaging the billing kill-switch function."

  depends_on = [google_project_service.required["iam.googleapis.com"]]
}

resource "google_project_iam_member" "kill_switch_builder_role" {
  count = local.enable_kill_switch ? 1 : 0

  project = var.project_id
  role    = "roles/cloudbuild.builds.builder"
  member  = "serviceAccount:${google_service_account.kill_switch_builder[0].email}"
}

resource "google_service_account" "kill_switch_invoker" {
  count = local.enable_kill_switch ? 1 : 0

  project      = var.project_id
  account_id   = "billing-kill-switch-inv"
  display_name = "Billing kill-switch Eventarc invoker"
  description  = "Identity used by Eventarc Pub/Sub trigger to invoke the billing kill-switch."

  depends_on = [google_project_service.required["iam.googleapis.com"]]
}

resource "google_project_iam_member" "kill_switch_eventarc_receiver" {
  count = local.enable_kill_switch ? 1 : 0

  project = var.project_id
  role    = "roles/eventarc.eventReceiver"
  member  = "serviceAccount:${google_service_account.kill_switch_invoker[0].email}"
}

resource "google_cloudfunctions2_function" "billing_kill_switch" {
  count = local.enable_kill_switch ? 1 : 0

  project     = var.project_id
  name        = "billing-kill-switch"
  location    = var.region
  description = "Two-stage billing safeguard for Ride Atlas API."

  build_config {
    runtime         = "python312"
    entry_point     = "handle_billing_alert"
    service_account = google_service_account.kill_switch_builder[0].name

    source {
      storage_source {
        bucket = google_storage_bucket.kill_switch_source[0].name
        object = google_storage_bucket_object.kill_switch_zip[0].name
      }
    }
  }

  service_config {
    min_instance_count    = 0
    max_instance_count    = 1
    available_memory      = "256M"
    timeout_seconds       = 30
    ingress_settings      = "ALLOW_INTERNAL_ONLY"
    service_account_email = google_service_account.kill_switch_runtime[0].email

    environment_variables = {
      PROJECT_ID             = var.project_id
      REGION                 = var.region
      TARGET_SERVICE_NAME    = var.service_name
      SOFT_STOP_RATIO        = tostring(var.kill_switch_soft_ratio)
      HARD_UNLINK_RATIO      = tostring(var.kill_switch_hard_ratio)
      UNLINK_BILLING_ENABLED = var.kill_switch_unlink_billing ? "true" : "false"
    }
  }

  event_trigger {
    trigger_region        = var.region
    event_type            = "google.cloud.pubsub.topic.v1.messagePublished"
    pubsub_topic          = google_pubsub_topic.billing_alerts[0].id
    retry_policy          = "RETRY_POLICY_DO_NOT_RETRY"
    service_account_email = google_service_account.kill_switch_invoker[0].email
  }

  depends_on = [
    google_project_service.kill_switch,
    google_project_service.required["run.googleapis.com"],
    google_project_service.required["artifactregistry.googleapis.com"],
    google_project_iam_member.kill_switch_builder_role,
    google_project_iam_member.kill_switch_eventarc_receiver,
  ]
}

resource "google_cloud_run_v2_service_iam_member" "kill_switch_invoker" {
  count = local.enable_kill_switch ? 1 : 0

  project  = var.project_id
  location = var.region
  name     = google_cloudfunctions2_function.billing_kill_switch[0].name
  role     = "roles/run.invoker"
  member   = "serviceAccount:${google_service_account.kill_switch_invoker[0].email}"
}
