terraform {
  required_version = ">= 1.8, < 2.0"
}

locals {
  settings = {
    has_issues        = false
    has_wiki          = false
    has_pull_requests = false
  }
}

variable "repository" {
  type = string
}

variable "current" {
  type = object({
    has_issues        = bool
    has_wiki          = bool
    has_pull_requests = bool
  })
}

# GitHub's provider does not expose has_pull_requests. Update only these three fields.
resource "terraform_data" "settings" {
  count = var.current == local.settings ? 0 : 1
  input = {
    repository = var.repository
    before     = var.current
    after      = local.settings
  }

  provisioner "local-exec" {
    environment = {
      REPOSITORY = var.repository
      SETTINGS   = jsonencode(local.settings)
    }
    interpreter = ["bash", "-eo", "pipefail", "-c"]
    command     = <<-SH
      printf '%s' "$SETTINGS" | gh api --method PATCH --input - \
        -H 'X-GitHub-Api-Version: 2026-03-10' "repos/$REPOSITORY" |
        jq -e --argjson settings "$SETTINGS" 'contains($settings)'
    SH
  }
}
