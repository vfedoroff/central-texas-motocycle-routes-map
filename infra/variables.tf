variable "project_id" {
  type        = string
  description = "Target Google Cloud project ID."

  validation {
    condition     = length(trimspace(var.project_id)) > 0
    error_message = "project_id must be a non-empty Google Cloud project ID."
  }
}

variable "region" {
  type        = string
  description = "Google Cloud region for Cloud Run and Artifact Registry (must support Firebase Hosting rewrites if using Firebase Hosting)."
  default     = "us-central1"
}

variable "github_repository" {
  type        = string
  description = "GitHub repository in owner/repo format authorized to deploy via Workload Identity Federation."

  validation {
    condition     = can(regex("^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$", var.github_repository))
    error_message = "github_repository must be formatted as owner/repo."
  }
}

variable "github_branch" {
  type        = string
  description = "GitHub branch allowed to exchange OIDC tokens for Cloud Run deployments."
  default     = "main"
}

variable "service_name" {
  type        = string
  description = "Cloud Run service name and prefix for least-privilege service accounts."
  default     = "ride-atlas-api"
}

variable "artifact_registry_repository_id" {
  type        = string
  description = "Artifact Registry Docker repository ID."
  default     = "ride-atlas"
}

variable "billing_account_id" {
  type        = string
  description = "Optional Google Cloud billing account ID (XXXXXX-XXXXXX-XXXXXX) for a monthly budget alert; leave empty to skip budget creation."
  default     = ""
}

variable "budget_amount_usd" {
  type        = number
  description = "Monthly budget threshold in USD when billing_account_id is configured."
  default     = 10

  validation {
    condition     = var.budget_amount_usd > 0
    error_message = "budget_amount_usd must be greater than zero."
  }
}

variable "enable_billing_kill_switch" {
  type        = bool
  description = "Enable the Pub/Sub Cloud Functions kill-switch when billing_account_id is set."
  default     = true
}

variable "kill_switch_soft_ratio" {
  type        = number
  description = "Budget spend ratio (e.g. 0.8 = 80%) that triggers Stage 1 soft-stop (removes public Cloud Run invoker access)."
  default     = 0.8

  validation {
    condition     = var.kill_switch_soft_ratio > 0 && var.kill_switch_soft_ratio <= 1
    error_message = "kill_switch_soft_ratio must be > 0 and <= 1."
  }
}

variable "kill_switch_hard_ratio" {
  type        = number
  description = "Budget spend ratio (e.g. 1.0 = 100%) that triggers Stage 2 hard-stop (unlinks project billing)."
  default     = 1.0

  validation {
    condition     = var.kill_switch_hard_ratio > 0 && var.kill_switch_hard_ratio <= 1
    error_message = "kill_switch_hard_ratio must be > 0 and <= 1."
  }
}

variable "kill_switch_unlink_billing" {
  type        = bool
  description = "Whether Stage 2 may unlink billing from the project when kill_switch_hard_ratio is reached."
  default     = true
}

variable "enable_firestore" {
  type        = bool
  description = "Enable Firestore (Native mode) and Identity Toolkit APIs for optional user sign-in, likes, and check-ins."
  default     = true
}

variable "firestore_location_id" {
  type        = string
  description = "Firestore database location ID (should match Cloud Run region / Firebase project location)."
  default     = "us-central1"
}
