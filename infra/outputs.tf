output "gcp_project_id" {
  description = "Target Google Cloud project ID for GCP_PROJECT_ID secret."
  value       = var.project_id
}

output "gcp_region" {
  description = "Deployment region for GCP_REGION secret."
  value       = var.region
}

output "gcp_wif_provider" {
  description = "Workload Identity Provider resource name for GCP_WIF_PROVIDER secret."
  value       = google_iam_workload_identity_pool_provider.github.name
}

output "gcp_deployer_sa" {
  description = "Deployer service account email for GCP_DEPLOYER_SA secret."
  value       = google_service_account.api_deployer.email
}

output "gcp_runtime_sa" {
  description = "Runtime service account email for GCP_RUNTIME_SA secret."
  value       = google_service_account.api_runtime.email
}

output "artifact_registry_repository" {
  description = "Artifact Registry Docker repository URI."
  value       = "${var.region}-docker.pkg.dev/${var.project_id}/${google_artifact_registry_repository.api.repository_id}"
}
