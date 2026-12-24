terraform {
  required_version = ">= 1.8, < 2.0"

  required_providers {
    hcloud = {
      source  = "hetznercloud/hcloud"
      version = "1.72.0"
    }
  }
}

resource "hcloud_ssh_key" "operator" {
  name       = "Hetzner / Hal9000"
  public_key = trimspace(file("${path.module}/operator.pub"))

  lifecycle {
    prevent_destroy = true
  }
}

resource "hcloud_server" "collector" {
  name        = "csp-tracking"
  server_type = "cx23"
  location    = "fsn1"
  image       = "ubuntu-24.04"
  ssh_keys    = [hcloud_ssh_key.operator.id]
  backups     = false

  lifecycle {
    prevent_destroy = true
    # The image and injected key only bootstrap SSH. NixOS manages both after installation.
    ignore_changes = [image, ssh_keys]
  }
}

output "ipv4" {
  value = hcloud_server.collector.ipv4_address
}
