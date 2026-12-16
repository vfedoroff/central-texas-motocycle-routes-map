terraform {
  required_version = ">= 1.10.0"

  required_providers {
    google = {
      source  = "hashicorp/google"
      version = "~> 6.0"
    }
    archive = {
      source  = "hashicorp/archive"
      version = "~> 2.0"
    }
  }

  # Local state is the default so contributors and forks can bootstrap with zero prior cloud setup.
  # For shared team operations, switch to a private GCS bucket:
  # backend "gcs" {
  #   bucket = "<YOUR_TFSTATE_BUCKET>"
  #   prefix = "ride-atlas/infra"
  # }
}

provider "google" {
  project               = var.project_id
  region                = var.region
  user_project_override = true
  billing_project       = var.project_id
}
