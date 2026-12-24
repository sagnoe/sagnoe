#!/usr/bin/env bash
set -euo pipefail

case ${1:-plan} in
  plan)  action=(plan) ;;
  apply) action=(apply -auto-approve) ;;
  *) echo 'Usage: bash infra/github/settings.sh [plan|apply]' >&2; exit 2 ;;
esac

# Read GitHub on every run. Only the temporary patch has OpenTofu state.
TF_VAR_repository=${GITHUB_REPOSITORY:-$(gh repo view --json nameWithOwner --jq .nameWithOwner)}
TF_VAR_current=$(gh api -H 'X-GitHub-Api-Version: 2026-03-10' "repos/$TF_VAR_repository" \
  --jq '{has_issues, has_wiki, has_pull_requests}')
export TF_VAR_repository TF_VAR_current

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$(dirname "$0")/main.tf" "$dir/"
tofu -chdir="$dir" init -input=false >/dev/null
tofu -chdir="$dir" "${action[@]}" -input=false
