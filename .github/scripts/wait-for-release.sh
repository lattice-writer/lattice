#!/usr/bin/env bash
# Usage: wait-for-release.sh <tag>
#
# Waits until the Release workflow has published <tag>'s release page, so the
# Linux and Windows builds, which start at tag time beside the Mac release,
# attach only to a public release. Needs GH_TOKEN and GH_REPO.
#
# It gives up early when the tag's Release run has finished without success
# (nothing will ever be published) and after the deadline otherwise. Either way
# it fails only the caller's attach job: the Mac release never waits on this.
set -euo pipefail

tag="$1"
deadline=$((SECONDS + ${WAIT_SECONDS:-7200}))

while true; do
  # A draft is the Release workflow's own state before its publish job; the
  # release page is absent until its draft job creates it.
  draft="$(gh release view "$tag" --json isDraft --jq .isDraft 2>/dev/null || echo missing)"
  if [[ "$draft" == "false" ]]; then
    echo "$tag is published."
    exit 0
  fi

  run="$(gh run list --workflow Release --branch "$tag" --event push --limit 1 \
    --json status,conclusion --jq '.[0] | "\(.status) \(.conclusion)"' 2>/dev/null || true)"
  case "$run" in
    "completed success" | "") ;;
    completed*)
      echo "::error::The Release run for $tag finished without publishing it ($run)."
      exit 1
      ;;
  esac

  if ((SECONDS >= deadline)); then
    echo "::error::$tag was still not published after waiting."
    exit 1
  fi
  echo "$tag is $draft; waiting for the Release workflow to publish it."
  sleep 60
done
