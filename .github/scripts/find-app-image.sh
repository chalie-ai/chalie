#!/usr/bin/env bash
set -euo pipefail

if [[ "$#" -ne 2 ]]; then
  echo "usage: $0 <app> <tag>" >&2
  exit 2
fi

app="$1"
tag="$2"

case "$app" in
  mac)
    artifact="mac-image"
    ;;
  ios)
    artifact="ios-image"
    ;;
  *)
    echo "unknown app: $app (expected mac or ios)" >&2
    exit 2
    ;;
esac

last_change=""
while read -r commit; do
  parent="$(git rev-parse --verify --quiet "$commit^")" || continue
  changed="$(bash .github/scripts/app-changes.sh "$parent" "$commit" | grep "^$app=" | cut -d= -f2)"
  if [[ "$changed" = "true" ]]; then
    last_change="$commit"
    break
  fi
done < <(git rev-list "$tag")

if [[ -z "$last_change" ]]; then
  echo "no commit reachable from $tag changes the $app app" >&2
  exit 1
fi

while read -r commit; do
  run_ids="$(gh run list --workflow app-build.yml --commit "$commit" --status success --json databaseId --jq '.[].databaseId')"
  [[ -n "$run_ids" ]] || continue
  while read -r run_id; do
    if gh run view "$run_id" --json artifacts --jq '.artifacts[].name' | grep -qx "$artifact"; then
      echo "$run_id"
      exit 0
    fi
  done <<< "$run_ids"
done < <(git rev-list --reverse "$last_change^..$tag")

sha="$(git rev-parse "$tag^{commit}")"
echo "no successful app-build.yml run with artifact $artifact found between $last_change and $tag; run app-build.yml (workflow_dispatch) on $sha" >&2
exit 1